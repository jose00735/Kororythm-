package syncer

import (
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"

	"github.com/jose00735/kororythm/desktop/internal/rec"
)

// recorded writes every request to the recording (see package rec) and watches
// its bytes, so a transfer that stops moving shows up in the heartbeat.
func recorded(h http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if !rec.On() {
			h.ServeHTTP(w, r)
			return
		}
		what := fmt.Sprintf("%s %s from %s", r.Method, r.URL.Path, r.RemoteAddr)
		if rg := r.Header.Get("Range"); rg != "" {
			what += " (" + rg + ")"
		}
		if off := r.URL.Query().Get("offset"); off != "" {
			what += " (offset " + off + ")"
		}
		f := rec.Open(what, r.ContentLength)
		rec.Logf("HTTP", "start %s", what)
		rw := &recWriter{ResponseWriter: w, f: f, code: 200}
		if r.Body != nil {
			r.Body = &recBody{ReadCloser: r.Body, f: f}
		}
		start := time.Now()
		h.ServeHTTP(rw, r)
		how := fmt.Sprintf("status %d after %s", rw.code, time.Since(start).Round(time.Millisecond))
		if err := r.Context().Err(); err != nil {
			how += ", phone went away (" + err.Error() + ")"
		}
		if rw.err != nil {
			how += ", write error: " + rw.err.Error()
		}
		if rb, ok := r.Body.(*recBody); ok && rb.err != nil && rb.err != io.EOF {
			how += ", read error: " + rb.err.Error()
		}
		f.Close(how)
	})
}

type recWriter struct {
	http.ResponseWriter
	f    *rec.Flow
	code int
	err  error
}

func (w *recWriter) WriteHeader(c int) { w.code = c; w.ResponseWriter.WriteHeader(c) }
func (w *recWriter) Write(p []byte) (int, error) {
	n, err := w.ResponseWriter.Write(p)
	w.f.Add(n)
	if err != nil && w.err == nil {
		w.err = err
	}
	return n, err
}
func (w *recWriter) Flush() {
	if f, ok := w.ResponseWriter.(http.Flusher); ok {
		f.Flush()
	}
}
func (w *recWriter) Unwrap() http.ResponseWriter { return w.ResponseWriter }

type recBody struct {
	io.ReadCloser
	f   *rec.Flow
	err error
}

func (b *recBody) Read(p []byte) (int, error) {
	n, err := b.ReadCloser.Read(p)
	b.f.Add(n)
	if err != nil && b.err == nil {
		b.err = err
	}
	return n, err
}

// recState is the heartbeat's line about the sync sessions.
func (s *Server) recState() string {
	s.mu.Lock()
	defer s.mu.Unlock()
	if len(s.sess) == 0 {
		return "no sync session"
	}
	var b strings.Builder
	for id, ss := range s.sess {
		fmt.Fprintf(&b, "session %s… %s via %s: %d/%d files, %d of %d bytes, started %s ago; ",
			id[:min(6, len(id))], ss.dev.Name, ss.link, len(ss.sent)+ss.received, ss.files, ss.bytes, ss.total, time.Since(ss.created).Round(time.Second))
	}
	if !s.seen.IsZero() {
		fmt.Fprintf(&b, "last byte from any phone %s ago", time.Since(s.seen).Round(100*time.Millisecond))
	}
	return b.String()
}
