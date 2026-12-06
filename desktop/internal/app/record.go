package app

import (
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"time"

	"github.com/jose00735/kororythm/desktop/internal/rec"
)

// RecState is what the RECORD button shows.
type RecState struct {
	On    bool   `json:"on"`
	Path  string `json:"path,omitempty"`
	Since int64  `json:"since,omitempty"`
}

func recState() RecState {
	st := RecState{On: rec.On(), Path: rec.Path()}
	if st.On {
		st.Since = rec.Since().UnixMilli()
	}
	return st
}

// ShowFile opens Explorer with the file selected (set by the Windows build).
var ShowFile = func(path string) error { return fmt.Errorf("not on Windows") }

// recordRoutes: GET /api/rec, POST /api/rec {"on": true|false}. Recordings go to
// Documents\Kororythm Logs; stopping shows the file in Explorer.
func (a *App) recordRoutes(mux *http.ServeMux) {
	mux.HandleFunc("GET /api/rec", func(w http.ResponseWriter, r *http.Request) { writeJSON(w, recState()) })
	mux.HandleFunc("POST /api/rec", func(w http.ResponseWriter, r *http.Request) {
		var body struct {
			On bool `json:"on"`
		}
		json.NewDecoder(r.Body).Decode(&body)
		if body.On {
			home, _ := os.UserHomeDir()
			host, _ := os.Hostname()
			if _, err := rec.Start(filepath.Join(home, "Documents", "Kororythm Logs"), a.recHeader(host)); err != nil {
				http.Error(w, err.Error(), http.StatusInternalServerError)
				return
			}
		} else if rec.On() {
			p, _ := rec.Stop()
			go ShowFile(p)
		}
		st := recState()
		a.Hub.Send("rec", st)
		writeJSON(w, st)
	})
}

func (a *App) recHeader(host string) string {
	b, _ := json.MarshalIndent(a.syncState(), "", "  ")
	return fmt.Sprintf("Kororythm %s on %s (%s), layout %s, time zone %s\nsync state at start:\n%s",
		Version, host, runtime.GOOS, a.Win.Layout(), time.Now().Format("MST -07:00"), b)
}
