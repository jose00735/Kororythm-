//go:build linux

package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"net/url"
	"os"
	"path/filepath"
	"time"

	"github.com/godbus/dbus/v5"
	"github.com/godbus/dbus/v5/introspect"
	"github.com/godbus/dbus/v5/prop"

	"github.com/jose00735/kororythm/desktop/internal/app"
)

const (
	busName = "org.mpris.MediaPlayer2.kororythm"
	busPath = dbus.ObjectPath("/org/mpris/MediaPlayer2")
	ifRoot  = "org.mpris.MediaPlayer2"
	ifPlay  = "org.mpris.MediaPlayer2.Player"
	// What MPRIS lacks, for remote controls on this computer such as Korokmote (protocol/SYNC.md)
	ifRemote = "com.koro.Kororythm.Remote"
)

// desktopBus is the session's D-Bus: media keys and Plasma's media controls (MPRIS),
// the folder picker and the file manager. Without a bus Kororythm still plays.
type desktopBus struct {
	c     *dbus.Conn
	taken bool // another Kororythm runs, and was brought to the front
}

func connect() *desktopBus {
	c, err := dbus.ConnectSessionBus()
	if err != nil {
		log.Println("no session bus:", err)
		return &desktopBus{}
	}
	r, err := c.RequestName(busName, dbus.NameFlagDoNotQueue)
	if err == nil && r != dbus.RequestNameReplyPrimaryOwner {
		if err := c.Object(busName, busPath).Call(ifRoot+".Raise", 0).Err; err != nil {
			log.Println("Kororythm is already running:", err)
		}
		return &desktopBus{c: c, taken: true}
	}
	return &desktopBus{c: c}
}

type mprisRoot struct{ front, quit func() }

func (m mprisRoot) Raise() *dbus.Error { go m.front(); return nil }
func (m mprisRoot) Quit() *dbus.Error  { m.quit(); return nil }

type mprisPlayer struct{ core *app.App }

func (m mprisPlayer) do(op string) *dbus.Error {
	if err := m.core.Do(app.Command{Op: op}); err != nil {
		return dbus.MakeFailedError(err)
	}
	return nil
}
func (m mprisPlayer) Next() *dbus.Error      { return m.do("next") }
func (m mprisPlayer) Previous() *dbus.Error  { return m.do("prev") }
func (m mprisPlayer) Pause() *dbus.Error     { return m.do("pause") }
func (m mprisPlayer) Play() *dbus.Error      { return m.do("play") }
func (m mprisPlayer) PlayPause() *dbus.Error { return m.do("toggle") }
func (m mprisPlayer) Stop() *dbus.Error      { return m.do("stop") }
func (m mprisPlayer) SeekBy(us int64) *dbus.Error {
	m.core.Player.SeekMs(max(0, m.core.Player.State().PositionMs+us/1000))
	return nil
}
func (m mprisPlayer) SetPosition(_ dbus.ObjectPath, us int64) *dbus.Error {
	m.core.Player.SeekMs(us / 1000)
	return nil
}
func (m mprisPlayer) OpenUri(string) *dbus.Error {
	return dbus.MakeFailedError(errors.New("add the song's folder to the library"))
}

// busRemote offers the phone remote's queue, search and playlists on the bus, as the same JSON.
type busRemote struct{ core *app.App }

func asJSON(v any) (string, *dbus.Error) {
	b, err := json.Marshal(v)
	if err != nil {
		return "", dbus.MakeFailedError(err)
	}
	return string(b), nil
}
func (r busRemote) State() (string, *dbus.Error)          { return asJSON(r.core.RemoteState()) }
func (r busRemote) Playlists() (string, *dbus.Error)      { return asJSON(r.core.RemotePlaylists()) }
func (r busRemote) Search(q string) (string, *dbus.Error) { return asJSON(r.core.RemoteSearch(q)) }
func (r busRemote) Do(command string) *dbus.Error {
	if err := r.core.RemoteDo(json.RawMessage(command)); err != nil {
		return dbus.MakeFailedError(err)
	}
	return nil
}

// serve answers media keys and tells the desktop what plays.
func (b *desktopBus) serve(core *app.App, front, quit func()) {
	if b.c == nil {
		return
	}
	root, player := mprisRoot{front, quit}, mprisPlayer{core}
	_ = b.c.Export(root, busPath, ifRoot)
	remote := busRemote{core}
	_ = b.c.Export(remote, busPath, ifRemote)
	_ = b.c.ExportWithMap(player, map[string]string{"SeekBy": "Seek"}, busPath, ifPlay)

	fixed := func(v any) *prop.Prop { return &prop.Prop{Value: v, Emit: prop.EmitConst} }
	live := func(v any) *prop.Prop { return &prop.Prop{Value: v, Emit: prop.EmitTrue} }
	set := func(v any, f func(any)) *prop.Prop {
		return &prop.Prop{Value: v, Emit: prop.EmitTrue, Writable: true, Callback: func(c *prop.Change) *dbus.Error {
			go f(c.Value) // it changes these properties again
			return nil
		}}
	}
	props, err := prop.Export(b.c, busPath, prop.Map{
		ifRoot: {
			"CanQuit": fixed(true), "CanRaise": fixed(true), "HasTrackList": fixed(false), "Identity": fixed("Kororythm"),
			"DesktopEntry": fixed("kororythm"), "SupportedUriSchemes": fixed([]string{}), "SupportedMimeTypes": fixed([]string{}),
		},
		ifRemote: {"Version": fixed(uint32(1))},
		ifPlay: {
			"PlaybackStatus": live("Stopped"), "Metadata": live(map[string]dbus.Variant{}), "Rate": fixed(1.0), "MinimumRate": fixed(1.0), "MaximumRate": fixed(1.0),
			"Position":  {Value: int64(0), Emit: prop.EmitFalse},
			"CanGoNext": live(true), "CanGoPrevious": live(true), "CanPlay": live(true), "CanPause": live(true), "CanSeek": live(true), "CanControl": fixed(true),
			"Volume": set(0.0, func(v any) {
				if f, ok := v.(float64); ok {
					core.Player.SetVolume(min(1, max(0, f)))
				}
			}),
			"Shuffle": set(false, func(v any) {
				if on, ok := v.(bool); ok {
					core.Player.SetShuffle(on)
				}
			}),
			"LoopStatus": set("None", func(v any) {
				for i := 0; i < 3 && loop(core.Player.State().Repeat) != v; i++ {
					core.Player.CycleRepeat()
				}
			}),
		},
	})
	if err != nil {
		log.Println("media controls:", err)
		return
	}
	_ = b.c.Export(introspect.NewIntrospectable(&introspect.Node{Name: string(busPath), Interfaces: []introspect.Interface{
		introspect.IntrospectData, prop.IntrospectData,
		{Name: ifRoot, Methods: introspect.Methods(root), Properties: props.Introspection(ifRoot)},
		{Name: ifRemote, Methods: introspect.Methods(remote), Properties: props.Introspection(ifRemote)},
		{Name: ifPlay, Properties: props.Introspection(ifPlay), Signals: []introspect.Signal{{Name: "Seeked", Args: []introspect.Arg{{Name: "Position", Type: "x"}}}},
			Methods: []introspect.Method{{Name: "Next"}, {Name: "Previous"}, {Name: "Pause"}, {Name: "PlayPause"}, {Name: "Stop"}, {Name: "Play"},
				{Name: "Seek", Args: []introspect.Arg{{Name: "Offset", Type: "x", Direction: "in"}}},
				{Name: "SetPosition", Args: []introspect.Arg{{Name: "TrackId", Type: "o", Direction: "in"}, {Name: "Position", Type: "x", Direction: "in"}}},
				{Name: "OpenUri", Args: []introspect.Arg{{Name: "Uri", Type: "s", Direction: "in"}}}}},
	}}), busPath, "org.freedesktop.DBus.Introspectable")

	cover := filepath.Join(dirRun(), "kororythm-cover")
	go func() {
		track, was, at := "", int64(0), time.Now()
		put := func(name string, v any) {
			if old := props.GetMust(ifPlay, name); fmt.Sprint(old) != fmt.Sprint(v) {
				props.SetMust(ifPlay, name, v)
			}
		}
		for range time.Tick(250 * time.Millisecond) {
			st := core.Player.State()
			status := "Paused"
			switch {
			case st.Track == nil:
				status = "Stopped"
			case st.Playing:
				status = "Playing"
			}
			id := ""
			if st.Track != nil {
				id = st.Track.ID
			}
			if id != track {
				track = id
				meta := map[string]dbus.Variant{"mpris:trackid": dbus.MakeVariant(dbus.ObjectPath("/org/mpris/MediaPlayer2/TrackList/NoTrack"))}
				if t := st.Track; t != nil {
					meta["mpris:trackid"] = dbus.MakeVariant(dbus.ObjectPath(fmt.Sprintf("/com/koro/kororythm/track/%x", t.ID)))
					meta["mpris:length"] = dbus.MakeVariant(t.DurationMs * 1000)
					meta["xesam:title"] = dbus.MakeVariant(t.Title)
					meta["xesam:artist"] = dbus.MakeVariant([]string{t.Artist})
					meta["xesam:album"] = dbus.MakeVariant(t.Album)
					meta["xesam:url"] = dbus.MakeVariant((&url.URL{Scheme: "file", Path: t.Path}).String())
					if art, _, ok := core.Lib.Art(t.ID); ok {
						// Another name each time, or the desktop keeps showing the last one.
						file := fmt.Sprintf("%s-%x", cover, t.ID)
						old, _ := filepath.Glob(cover + "-*")
						if os.WriteFile(file, art, 0o600) == nil {
							meta["mpris:artUrl"] = dbus.MakeVariant((&url.URL{Scheme: "file", Path: file}).String())
						}
						for _, o := range old {
							if o != file {
								_ = os.Remove(o)
							}
						}
					}
				}
				props.SetMust(ifPlay, "Metadata", meta)
				was, at = st.PositionMs, time.Now()
			}
			put("PlaybackStatus", status)
			put("Volume", st.Volume)
			put("Shuffle", st.Shuffle)
			put("LoopStatus", loop(st.Repeat))
			props.SetMust(ifPlay, "Position", st.PositionMs*1000)
			// Say so when it jumped: the desktop counts on by itself.
			expect := was
			if st.Playing {
				expect += time.Since(at).Milliseconds()
			}
			if d := st.PositionMs - expect; d > 1000 || d < -1000 {
				_ = b.c.Emit(busPath, ifPlay+".Seeked", st.PositionMs*1000)
			}
			was, at = st.PositionMs, time.Now()
		}
	}()
}

func dirRun() string {
	if d := os.Getenv("XDG_RUNTIME_DIR"); d != "" {
		return d
	}
	return os.TempDir()
}

func loop(repeat string) string {
	switch repeat {
	case "all":
		return "Playlist"
	case "one":
		return "Track"
	}
	return "None"
}

// pickFolder asks for a folder with the desktop's own dialog.
func (b *desktopBus) pickFolder() (string, error) {
	if b.c == nil {
		return "", errors.New("no session bus")
	}
	answers := make(chan *dbus.Signal, 8)
	b.c.Signal(answers)
	defer b.c.RemoveSignal(answers)
	match := []dbus.MatchOption{dbus.WithMatchInterface("org.freedesktop.portal.Request"), dbus.WithMatchMember("Response")}
	if err := b.c.AddMatchSignal(match...); err != nil {
		return "", err
	}
	defer b.c.RemoveMatchSignal(match...)
	var request dbus.ObjectPath
	err := b.c.Object("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop").Call("org.freedesktop.portal.FileChooser.OpenFile", 0,
		"", "Choose a folder", map[string]dbus.Variant{"directory": dbus.MakeVariant(true)}).Store(&request)
	if err != nil {
		return "", err
	}
	for {
		select {
		case s, ok := <-answers:
			if !ok {
				return "", errors.New("the session bus closed")
			}
			if s.Path != request || len(s.Body) != 2 {
				continue
			}
			results, _ := s.Body[1].(map[string]dbus.Variant)
			uris, _ := results["uris"].Value().([]string)
			if len(uris) == 0 {
				return "", nil // cancelled
			}
			u, err := url.Parse(uris[0])
			if err != nil {
				return "", err
			}
			return u.Path, nil
		case <-time.After(15 * time.Minute):
			return "", errors.New("no folder was chosen")
		}
	}
}

// showFile opens the file manager with the file selected.
func (b *desktopBus) showFile(path string) error {
	if b.c == nil {
		return errors.New("no session bus")
	}
	return b.c.Object("org.freedesktop.FileManager1", "/org/freedesktop/FileManager1").
		Call("org.freedesktop.FileManager1.ShowItems", 0, []string{(&url.URL{Scheme: "file", Path: path}).String()}, "").Err
}
