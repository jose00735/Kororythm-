package app

import (
	"encoding/json"
	"net/http"
	"strconv"
	"sync"
	"sync/atomic"

	"github.com/jose00735/kororythm/desktop/internal/settings"
	"github.com/jose00735/kororythm/desktop/internal/wmp12"
)

// glass reports whether Windows blurs behind the Media Player 12 window (set by
// the Windows shell when it turns the blur on).
var glass atomic.Bool

// SetGlass records whether the live blur behind the window is on.
func SetGlass(on bool) { glass.Store(on) }

// The Media Player 12 layout's images come from the user's own SkinLab folder.
var (
	wmpMu   sync.Mutex
	wmpPack *wmp12.Pack
)

func (a *App) wmp() (*wmp12.Pack, wmp12.Status) {
	wmpMu.Lock()
	defer wmpMu.Unlock()
	custom := a.Set.Get().WmpPack
	if wmpPack != nil && (custom == "" || wmpPack.Dir == custom) && wmp12.Valid(wmpPack.Dir) {
		return wmpPack, wmp12.Status{Found: true, Dir: wmpPack.Dir, Aero: wmp12.HasAero(wmpPack.Dir)}
	}
	p, st := wmp12.Find(custom)
	wmpPack = p
	return p, st
}

func (a *App) wmpRoutes(mux *http.ServeMux) {
	mux.HandleFunc("GET /api/wmp12", func(w http.ResponseWriter, r *http.Request) {
		_, st := a.wmp()
		writeJSON(w, struct {
			wmp12.Status
			Glass bool `json:"glass"`
		}{st, glass.Load()})
	})
	mux.HandleFunc("GET /api/wmp12/aero", func(w http.ResponseWriter, r *http.Request) {
		p, _ := a.wmp()
		var b []byte
		var err error
		if p != nil {
			b, err = p.AeroJSON()
		}
		if p == nil || err != nil {
			http.Error(w, "no Windows 7 frame in the SkinLab folder", http.StatusNotFound)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write(b)
	})
	mux.HandleFunc("GET /api/wmp12/img/{name}", func(w http.ResponseWriter, r *http.Request) {
		p, _ := a.wmp()
		if p == nil {
			http.Error(w, "no SkinLab folder", http.StatusNotFound)
			return
		}
		var b []byte
		var err error
		if d, e := strconv.ParseFloat(r.URL.Query().Get("d"), 64); e == nil && d > 0 {
			b, err = p.Sized(r.PathValue("name"), d) // exactly the screen's pixel size
		} else {
			s, _ := strconv.Atoi(r.URL.Query().Get("s"))
			b, err = p.Image(r.PathValue("name"), s)
		}
		if err != nil {
			http.Error(w, err.Error(), http.StatusNotFound)
			return
		}
		w.Header().Set("Content-Type", "image/png")
		w.Header().Set("Cache-Control", "max-age=86400")
		_, _ = w.Write(b)
	})
	// Pick (or type) the SkinLab folder when it isn't in Documents.
	mux.HandleFunc("POST /api/wmp12/folder", func(w http.ResponseWriter, r *http.Request) {
		var body struct {
			Dir  string `json:"dir"`
			Pick bool   `json:"pick"`
		}
		_ = json.NewDecoder(r.Body).Decode(&body)
		dir := wmp12.Clean(body.Dir)
		if body.Pick {
			if a.Hooks.PickFolder == nil {
				http.Error(w, "folder picker not available", http.StatusNotImplemented)
				return
			}
			p, err := a.Hooks.PickFolder()
			if err != nil || p == "" {
				_, st := a.wmp()
				writeJSON(w, st)
				return
			}
			dir = p
		}
		if _, st := wmp12.Find(dir); st.Found {
			dir = st.Dir
		}
		a.Set.Update(func(d *settings.Data) { d.WmpPack = dir })
		_, st := a.wmp()
		writeJSON(w, st)
	})
}
