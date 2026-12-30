package app

import (
	"encoding/json"
	"net/http"
	"sync"

	"github.com/jose00735/kororythm/desktop/internal/settings"
)

// desk is the desktop's own look, which Kororythm follows (KoroUITalgias, on Linux).
type desk struct {
	mu        sync.Mutex
	key, name string
	glass     func() json.RawMessage
	full      bool
}

// What goes with each desktop until you pick something else there. Plain Plasma
// and unknown skins keep what you had.
var deskLooks = map[string]settings.Look{
	"win7":                 {Layout: "wmp12", Skin: "pod"},
	"cupertino-surf/light": {Layout: "pod", Skin: "pod"},
	"cupertino-surf/dark":  {Layout: "pod", Skin: "chrome"},
}

// ownLook is where the look from before any skin is kept.
const ownLook = "original"

func (a *App) deskNow() (key, name string) {
	a.desk.mu.Lock()
	defer a.desk.mu.Unlock()
	return a.desk.key, a.desk.name
}

// DesktopGlass says where to ask what the glass of the desktop's window frames is made
// of (nothing without any). Call it before serving pages.
func (a *App) DesktopGlass(f func() json.RawMessage) { a.desk.glass = f }

// Maximised tells the window with the desktop's own frame whether it fills the screen:
// its page cannot see that by itself.
func (a *App) Maximised(full bool) {
	a.desk.mu.Lock()
	changed := a.desk.full != full
	a.desk.full = full
	a.desk.mu.Unlock()
	if changed {
		a.Hub.Send("full", full)
	}
}

// Desktop tells Kororythm the desktop's look changed (key "" when it has none).
func (a *App) Desktop(key, name string) {
	a.desk.mu.Lock()
	a.desk.key, a.desk.name = key, name
	a.desk.mu.Unlock()
	a.followDesktop()
	a.Hub.Send("look", a.lookState())
}

// followDesktop puts on what goes with the desktop's look.
func (a *App) followDesktop() {
	key, _ := a.deskNow()
	d := a.Set.Get()
	if key == "" || d.IgnoreDesktop {
		return
	}
	if _, ok := d.Looks[ownLook]; !ok {
		a.Set.Update(func(d *settings.Data) { setLook(d, ownLook, settings.Look{Layout: d.Layout, Skin: d.Skin}) })
		d = a.Set.Get()
	}
	want, ok := d.Looks[key]
	if !ok {
		want, ok = deskLooks[key]
	}
	if !ok {
		want = d.Looks[ownLook]
	}
	if want.Layout == d.Layout && want.Skin == d.Skin {
		return
	}
	a.Player.SetLook(func(d *settings.Data) { d.Layout, d.Skin = want.Layout, want.Skin })
	if want.Layout != d.Layout {
		a.Win.SetLayout(want.Layout)
	}
}

func setLook(d *settings.Data, key string, l settings.Look) {
	// A new map: copies of the settings may be in use.
	looks := map[string]settings.Look{key: l}
	for k, v := range d.Looks {
		if k != key {
			looks[k] = v
		}
	}
	d.Looks = looks
}

// rememberLook keeps what you picked for the desktop's look of now.
func (a *App) rememberLook(d *settings.Data) {
	if key, _ := a.deskNow(); key != "" && !d.IgnoreDesktop {
		setLook(d, key, settings.Look{Layout: d.Layout, Skin: d.Skin})
	}
}

// LookState is what the settings page and the tray show.
type LookState struct {
	Desktop string `json:"desktop"` // its name, "" when there is nothing to follow
	Follow  bool   `json:"follow"`
}

func (a *App) lookState() LookState {
	_, name := a.deskNow()
	return LookState{Desktop: name, Follow: !a.Set.Get().IgnoreDesktop}
}

// Follow turns following the desktop's look on or off.
func (a *App) Follow(on bool) {
	a.Set.Update(func(d *settings.Data) { d.IgnoreDesktop = !on })
	a.followDesktop()
	a.Hub.Send("look", a.lookState())
}

// lookRoutes: GET /api/look, POST /api/look {"follow": true|false}
func (a *App) lookRoutes(mux *http.ServeMux) {
	mux.HandleFunc("GET /api/look/glass", func(w http.ResponseWriter, r *http.Request) {
		var g json.RawMessage
		if a.desk.glass != nil {
			g = a.desk.glass()
		}
		a.desk.mu.Lock()
		full := a.desk.full
		a.desk.mu.Unlock()
		writeJSON(w, map[string]any{"glass": g, "full": full})
	})
	mux.HandleFunc("GET /api/look", func(w http.ResponseWriter, r *http.Request) { writeJSON(w, a.lookState()) })
	mux.HandleFunc("POST /api/look", func(w http.ResponseWriter, r *http.Request) {
		var body struct {
			Follow bool `json:"follow"`
		}
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		a.Follow(body.Follow)
		writeJSON(w, a.lookState())
	})
}
