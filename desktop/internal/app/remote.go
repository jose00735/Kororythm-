package app

import (
	"encoding/json"
	"errors"
	"strings"
	"time"

	"github.com/jose00735/kororythm/desktop/internal/library"
)

// RemoteTrack is a song as the phone remote shows it.
type RemoteTrack struct {
	ID         string `json:"id"`
	Title      string `json:"title"`
	Artist     string `json:"artist,omitempty"`
	Album      string `json:"album,omitempty"`
	DurationMs int64  `json:"durationMs,omitempty"`
	HasArt     bool   `json:"hasArt,omitempty"`
	Queued     bool   `json:"queued,omitempty"`
}

// RemoteState is the PC's player for the phone.
type RemoteState struct {
	PC         string        `json:"pc"`
	Track      *RemoteTrack  `json:"track,omitempty"`
	Playing    bool          `json:"playing"`
	PositionMs int64         `json:"positionMs"`
	DurationMs int64         `json:"durationMs"`
	At         int64         `json:"at"`
	Volume     float64       `json:"volume"`
	Shuffle    bool          `json:"shuffle"`
	Repeat     string        `json:"repeat"`
	Cur        int           `json:"cur"`
	Queue      []RemoteTrack `json:"queue"`
	Source     string        `json:"source,omitempty"`
	BPM        float64       `json:"bpm,omitempty"`
}

func rt(t *library.Track) RemoteTrack {
	return RemoteTrack{ID: t.ID, Title: t.Title, Artist: t.Artist, Album: t.Album, DurationMs: t.DurationMs, HasArt: t.HasArt}
}

// RemoteState is the snapshot sent to a phone remote.
func (a *App) RemoteState() any {
	s := a.Player.State()
	out := RemoteState{Playing: s.Playing, PositionMs: s.PositionMs, DurationMs: s.DurationMs, At: time.Now().UnixMilli(),
		Volume: s.Volume, Shuffle: s.Shuffle, Repeat: s.Repeat, Cur: s.Cur, Source: s.Source, BPM: s.BPM, Queue: []RemoteTrack{}}
	if a.Sync != nil {
		out.PC = a.Sync.Name()
	}
	if s.Track != nil {
		t := rt(s.Track)
		out.Track = &t
	}
	for _, e := range s.Queue {
		q := RemoteTrack{ID: e.ID, Title: e.Title, Artist: e.Artist, DurationMs: e.DurationMs, Queued: e.Queued}
		if t, ok := a.Lib.Get(e.ID); ok {
			q.Album, q.HasArt = t.Album, t.HasArt
		}
		out.Queue = append(out.Queue, q)
	}
	return out
}

// remoteOps are the commands a phone may send (no layout, skin or window changes).
var remoteOps = map[string]bool{
	"toggle": true, "play": true, "pause": true, "stop": true, "next": true, "prev": true, "seek": true,
	"volume": true, "shuffle": true, "repeat": true, "playAt": true, "remove": true, "move": true,
	"playTracks": true, "enqueue": true,
}

// RemoteDo runs a command from a phone; "playPlaylist" {name: playlist id} plays a playlist.
func (a *App) RemoteDo(raw json.RawMessage) error {
	var c Command
	if err := json.Unmarshal(raw, &c); err != nil {
		return err
	}
	if c.Op == "playPlaylist" {
		p, _, ok := a.Lib.Playlist(c.Name)
		if !ok || len(p.Tracks) == 0 {
			return errors.New("no such playlist")
		}
		a.Player.PlayTracks(p.Tracks, max(0, c.I), p.Name)
		return nil
	}
	if !remoteOps[c.Op] {
		return errors.New("the remote can't do " + c.Op)
	}
	return a.Do(c)
}

// RemoteSearch finds songs for the phone (everything when q is empty, capped at 300).
func (a *App) RemoteSearch(q string) any {
	songs := a.Lib.Songs(library.Filter{Query: strings.TrimSpace(q)})
	out := make([]RemoteTrack, 0, min(len(songs), 300))
	for i, t := range songs {
		if i >= 300 {
			break
		}
		out = append(out, rt(t))
	}
	return out
}

// RemotePlaylists lists the PC's playlists.
func (a *App) RemotePlaylists() any {
	type pl struct {
		ID    string `json:"id"`
		Name  string `json:"name"`
		Count int    `json:"count"`
	}
	out := []pl{}
	for _, p := range a.Lib.AllPlaylists() {
		out = append(out, pl{p.ID, p.Name, len(p.Tracks)})
	}
	return out
}

// RemoteEvents streams the player's state and ticks to a phone.
func (a *App) RemoteEvents() (<-chan []byte, func()) {
	in := a.Hub.Subscribe()
	out := make(chan []byte, 16)
	done := make(chan struct{})
	go func() {
		defer close(out)
		var last time.Time
		for {
			select {
			case <-done:
				return
			case m, ok := <-in:
				if !ok {
					return
				}
				var head struct{ T string }
				json.Unmarshal(m, &head)
				switch head.T {
				case "state":
					if time.Since(last) < 150*time.Millisecond {
						continue
					}
					last = time.Now()
					b, _ := json.Marshal(map[string]any{"t": "state", "d": a.RemoteState()})
					select {
					case out <- b:
					default:
					}
				case "tick":
					select {
					case out <- m:
					default:
					}
				}
			}
		}
	}()
	return out, func() { close(done); a.Hub.Unsubscribe(in) }
}
