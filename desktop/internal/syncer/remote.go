package syncer

import (
	"encoding/json"
	"io"
	"net/http"
	"time"
)

// Remote lets a paired phone drive the PC's player, like a phone remote for YouTube on a
// TV: what's playing, transport, seek, volume, the queue, search and playlists.
type Remote interface {
	RemoteState() any
	RemoteDo(cmd json.RawMessage) error
	RemoteSearch(q string) any
	RemotePlaylists() any
	// RemoteEvents streams JSON messages {"t": kind, "d": data}; call stop when done.
	RemoteEvents() (events <-chan []byte, stop func())
}

func (s *Server) remoteRoutes(mux *http.ServeMux) {
	r := func(h func(http.ResponseWriter, *http.Request, Remote)) http.HandlerFunc {
		return s.auth(func(w http.ResponseWriter, req *http.Request, d *Device) {
			if s.cfg.Remote == nil {
				fail(w, http.StatusNotImplemented, "remote control is not available")
				return
			}
			s.remoteSeen(d)
			h(w, req, s.cfg.Remote)
		})
	}
	mux.HandleFunc("GET /v1/remote/state", r(func(w http.ResponseWriter, _ *http.Request, rm Remote) { writeJSON(w, rm.RemoteState()) }))
	mux.HandleFunc("POST /v1/remote/cmd", r(func(w http.ResponseWriter, req *http.Request, rm Remote) {
		b, err := io.ReadAll(io.LimitReader(req.Body, 1<<20))
		if err != nil {
			fail(w, http.StatusBadRequest, "bad command")
			return
		}
		if err := rm.RemoteDo(b); err != nil {
			fail(w, http.StatusBadRequest, err.Error())
			return
		}
		writeJSON(w, rm.RemoteState())
	}))
	mux.HandleFunc("GET /v1/remote/search", r(func(w http.ResponseWriter, req *http.Request, rm Remote) {
		writeJSON(w, rm.RemoteSearch(req.URL.Query().Get("q")))
	}))
	mux.HandleFunc("GET /v1/remote/playlists", r(func(w http.ResponseWriter, _ *http.Request, rm Remote) { writeJSON(w, rm.RemotePlaylists()) }))
	// Server-sent events: the phone's now-playing screen follows the PC live.
	mux.HandleFunc("GET /v1/remote/events", r(func(w http.ResponseWriter, req *http.Request, rm Remote) {
		fl, ok := w.(http.Flusher)
		if !ok {
			fail(w, http.StatusInternalServerError, "no streaming")
			return
		}
		w.Header().Set("Content-Type", "text/event-stream")
		w.Header().Set("Cache-Control", "no-cache")
		ev, stop := rm.RemoteEvents()
		defer stop()
		b, _ := json.Marshal(map[string]any{"t": "state", "d": rm.RemoteState()})
		w.Write([]byte("data: " + string(b) + "\n\n"))
		fl.Flush()
		ping := time.NewTicker(15 * time.Second)
		defer ping.Stop()
		for {
			select {
			case <-req.Context().Done():
				return
			case <-ping.C:
				w.Write([]byte(": ping\n\n"))
				fl.Flush()
			case m, ok := <-ev:
				if !ok {
					return
				}
				w.Write([]byte("data: " + string(m) + "\n\n"))
				fl.Flush()
			}
		}
	}))
}

// remoteSeen tells the Sync window a phone is driving the PC (once a minute at most).
func (s *Server) remoteSeen(d *Device) {
	s.mu.Lock()
	if s.remoteAt == nil {
		s.remoteAt = map[string]time.Time{}
	}
	fresh := time.Since(s.remoteAt[d.ID]) > time.Minute
	s.remoteAt[d.ID] = time.Now()
	s.mu.Unlock()
	if fresh {
		s.note(Event{Kind: "remote", Device: d.Name, Message: d.Name + " is using this PC as a remote"})
	}
}
