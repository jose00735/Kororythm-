//go:build linux

// kororythm-core is Kororythm on Linux without its windows: the player, the
// library and the pages. The program `kororythm` (desktop/linux, Rust) starts it,
// shows the pages with Servo and moves the windows. They talk in JSON lines over
// this program's input and output; when the input closes, it saves and ends.
package main

import (
	"bufio"
	"bytes"
	"crypto/rand"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"sync"
	"time"

	"github.com/jose00735/kororythm/desktop/frontend"
	"github.com/jose00735/kororythm/desktop/internal/app"
	"github.com/jose00735/kororythm/desktop/internal/look"
	"github.com/jose00735/kororythm/desktop/internal/settings"
	"github.com/jose00735/kororythm/desktop/internal/winmgr"
	"github.com/jose00735/kororythm/desktop/internal/wmp12"
)

// message is one line, in either direction.
type message map[string]any

// shell is the program with the windows.
type shell struct {
	mu   sync.Mutex
	out  *json.Encoder
	live bool // before "ready" nothing may be shown
}

func (s *shell) say(do string, m message) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if !s.live && do != "ready" {
		return
	}
	s.live = true
	if m == nil {
		m = message{}
	}
	m["do"] = do
	if s.out.Encode(m) != nil {
		os.Exit(0) // the shell is gone
	}
}

func (s *shell) SetBounds(n string, r winmgr.Rect) {
	s.say("bounds", message{"name": n, "x": r.X, "y": r.Y, "w": r.W, "h": r.H})
}
func (s *shell) Show(n string) {
	s.say("show", message{"name": n})
	if n == "wmp12" { // Aero: the desktop blurs what is behind it
		s.say("glass", message{"name": n, "on": true})
	}
}
func (s *shell) Hide(n string) { s.say("hide", message{"name": n}) }

type rect struct{ X, Y, W, H int }

func (r rect) win() winmgr.Rect { return winmgr.Rect{X: r.X, Y: r.Y, W: r.W, H: r.H} }

// request is what the shell says.
type request struct {
	Do      string  `json:"do"`
	Name    string  `json:"name"`
	What    string  `json:"what"`
	Scale   float64 `json:"scale"`
	Max     bool    `json:"max"`
	Screens []rect  `json:"screens"`
	DX      int     `json:"dx"`
	DY      int     `json:"dy"`
	rect
}

func work(rs []rect) (out []winmgr.Rect) {
	for _, r := range rs {
		out = append(out, r.win())
	}
	return out
}

// toScale converts the saved places to the screen's scale, and the default ones.
func toScale(file string, scale float64) {
	set := settings.Open(file)
	was := set.Get().Scale
	if was == 0 {
		was = 1
	}
	if was != scale {
		set.Update(func(d *settings.Data) {
			for n, w := range d.Windows {
				r := winmgr.Rect{X: w.X, Y: w.Y, W: w.W, H: w.H}.Scaled(scale / was)
				w.X, w.Y, w.W, w.H = r.X, r.Y, r.W, r.H
				d.Windows[n] = w
			}
			d.Scale = scale
		})
		if err := set.Save(); err != nil {
			log.Println("settings:", err)
		}
	}
	for n, s := range app.Windows {
		s.Rect = s.Rect.Scaled(scale)
		app.Windows[n] = s
	}
}

// mentioned tells whether a page's files contain a word: the names of the pictures
// that Media Player 12 is drawn with.
func mentioned(files ...string) func(string) bool {
	words := map[string]bool{}
	for _, f := range files {
		b, _ := frontend.FS.ReadFile(f)
		for _, w := range regexp.MustCompile(`[A-Za-z0-9_-]+`).FindAll(b, -1) {
			words[string(w)] = true
		}
	}
	return func(name string) bool { return words[name] }
}

// guard lets only the shell's own pages in: any program and any web page can
// reach a local port. The key comes with a page's address and stays in a cookie.
func guard(key, host string, next http.Handler) http.Handler {
	same := func(v string) bool { return subtle.ConstantTimeCompare([]byte(v), []byte(key)) == 1 }
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		ok := false
		if c, err := r.Cookie("key"); err == nil {
			ok = same(c.Value)
		}
		if !ok && same(r.URL.Query().Get("key")) {
			ok = true
			http.SetCookie(w, &http.Cookie{Name: "key", Value: key, Path: "/", HttpOnly: true, SameSite: http.SameSiteStrictMode})
		}
		if !ok || r.Host != host {
			http.Error(w, "this is Kororythm's own door", http.StatusForbidden)
			return
		}
		next.ServeHTTP(w, r)
	})
}

func main() {
	log.SetFlags(log.Ltime)
	data := flag.String("data", settings.Dir(), "where the settings and the library are")
	flag.Parse()
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(nil, 1<<20)

	// One Kororythm at a time: a second one only brings the first to the front.
	bus := connect()
	if bus.taken {
		return
	}
	var hello request
	if !in.Scan() || json.Unmarshal(in.Bytes(), &hello) != nil || hello.Do != "hello" {
		log.Fatal("kororythm-core is started by kororythm")
	}
	if hello.Scale <= 0 {
		hello.Scale = 1
	}
	if err := os.MkdirAll(*data, 0o755); err != nil {
		log.Fatal(err)
	}
	toScale(filepath.Join(*data, "settings.json"), hello.Scale)

	sh := &shell{out: json.NewEncoder(os.Stdout)}
	core, err := app.New(*data, sh)
	if err != nil {
		log.Fatal(err)
	}
	core.Win.SetScale(hello.Scale)
	core.Win.SetScreens(work(hello.Screens))

	quit := make(chan struct{})
	var once sync.Once
	stop := func() { once.Do(func() { close(quit) }) }
	front := func() { core.Win.ApplyAll(); sh.say("focus", nil) }

	var drag struct {
		sync.Mutex
		resize string // the window being resized, "" while one is moved
		from   winmgr.Rect
	}
	core.Hooks = app.Hooks{
		Quit:           stop,
		Minimize:       func() { sh.say("minimize", nil) },
		ToggleMaximise: func(n string) { sh.say("maximize", message{"name": n}) },
		AlwaysTop:      func(on bool) { sh.say("top", message{"on": on}) },
		PickFolder:     bus.pickFolder,
		Drag: func(n string) {
			drag.Lock()
			drag.resize = ""
			drag.Unlock()
			sh.say("drag", message{"name": n})
		},
		DragResize: func(n string) {
			r, _ := core.Win.Bounds(n)
			drag.Lock()
			drag.resize, drag.from = n, r
			drag.Unlock()
			sh.say("drag", message{"name": n})
		},
		SystemMove: func(n string) { sh.say("systemMove", message{"name": n}) },
	}
	app.ShowFile = bus.showFile

	// The pages, on a port of this computer only
	port, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		log.Fatal(err)
	}
	secret := make([]byte, 24)
	_, _ = rand.Read(secret)
	key := hex.EncodeToString(secret)
	host := port.Addr().String()
	server := &http.Server{Handler: guard(key, host, core.Handler(frontend.FS)), ReadHeaderTimeout: 10 * time.Second}
	go func() { log.Println(server.Serve(port)) }()

	wmp12.Enlarged = mentioned("js/win-wmp12.js", "css/wmp12.css")
	app.SetGlass(true)
	sh.say("ready", message{"url": fmt.Sprintf("http://%s/index.html?shell=linux&key=%s", host, key)})
	sh.say("top", message{"on": core.Set.Get().AlwaysTop})

	// The desktop's look first, so the windows do not change right after they show
	core.DesktopGlass(look.Glass)
	if l, ok := look.Now(); ok {
		core.Desktop(l.Key(), l.Name)
	}
	core.Win.ApplyAll()
	ended := make(chan struct{})
	go look.Watch(ended, func(l look.Look) { core.Desktop(l.Key(), l.Name) })

	if core.FirstRunOfVersion() {
		core.Win.SetOpen("help", true)
	}
	if core.Sync != nil && len(core.Sync.Devices()) > 0 {
		if err := core.StartSync(); err != nil {
			log.Println("sync:", err)
		}
	}
	bus.serve(core, front, stop)
	go tray(core, sh, ended)

	go func() {
		defer stop()
		for in.Scan() {
			var m request
			if err := json.Unmarshal(in.Bytes(), &m); err != nil {
				log.Println("the shell said:", err)
				continue
			}
			switch m.Do {
			case "dragTo":
				drag.Lock()
				n, r := drag.resize, drag.from
				drag.Unlock()
				if n != "" {
					core.Win.Resize(n, r.W+m.DX, r.H+m.DY)
				} else {
					core.Win.DragMove(m.DX, m.DY)
				}
			case "dragEnd":
				core.Win.DragEnd()
			case "moved":
				if m.Name == "wmp12" {
					core.Maximised(m.Max)
				}
				if core.Win.Moved(m.Name, m.win()) {
					core.Win.Persist()
				}
			case "scale":
				core.Win.Rescale(m.Scale, work(m.Screens))
				core.Set.Update(func(d *settings.Data) { d.Scale = m.Scale })
			case "close":
				if m.Name == winmgr.Main[core.Win.Layout()] {
					stop()
				} else {
					core.Win.SetOpen(m.Name, false)
				}
			case "tray":
				switch m.What {
				case "show":
					front()
				case "layout":
					_ = core.Do(app.Command{Op: "layout", Name: m.Name})
				case "follow":
					core.Follow(core.Set.Get().IgnoreDesktop)
				case "open":
					core.Win.SetOpen(m.Name, true)
				case "cmd":
					_ = core.Do(app.Command{Op: m.Name})
				case "quit":
					stop()
				}
			}
		}
	}()

	<-quit
	close(ended)
	core.Close()
	sh.say("quit", nil)
}

// tray keeps the tray menu and Plasma's media controls up to date.
func tray(core *app.App, sh *shell, ended chan struct{}) {
	sub := core.Hub.Subscribe()
	defer core.Hub.Unsubscribe(sub)
	was := ""
	show := func() {
		st := core.Player.State()
		title := ""
		if st.Track != nil {
			title = st.Track.Title
			if st.Track.Artist != "" {
				title = st.Track.Artist + " – " + title
			}
		}
		follow := !core.Set.Get().IgnoreDesktop
		if now := fmt.Sprint(st.Layout, title, st.Playing, follow); now != was {
			was = now
			sh.say("tray", message{"layout": st.Layout, "title": title, "playing": st.Playing, "follow": follow})
		}
	}
	show()
	for {
		select {
		case <-ended:
			return
		case b := <-sub:
			// {"d":…,"t":"state"}: the kind is at the end
			if bytes.HasSuffix(b, []byte(`"t":"state"}`)) || bytes.HasSuffix(b, []byte(`"t":"look"}`)) {
				show()
			}
		}
	}
}
