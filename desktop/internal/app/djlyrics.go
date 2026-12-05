package app

import (
	"encoding/json"
	"net/http"
	"path/filepath"
	"sync"
	"time"

	"github.com/jose00735/kororythm/desktop/internal/audio"
	"github.com/jose00735/kororythm/desktop/internal/dj"
	"github.com/jose00735/kororythm/desktop/internal/lyrics"
)

// ---- DJ ----

// DJState is what the DJ window draws.
type DJState struct {
	Settings    dj.Settings     `json:"settings"`
	Fx          dj.LiveFx       `json:"fx"`
	Transitions []dj.Transition `json:"transitions"`
	BPM         float64         `json:"bpm"`
	Cues        []int64         `json:"cues"`
	TrackID     string          `json:"trackId,omitempty"`
	Analyzed    int             `json:"analyzed"`
	Total       int             `json:"total"`
	Analyzing   bool            `json:"analyzing"`
}

type analysis struct {
	mu      sync.Mutex
	running bool
}

func (a *App) djState() DJState {
	st := DJState{Settings: a.Eng.DJ(), Fx: a.Eng.LiveFx(), Transitions: dj.Transitions, Cues: []int64{-1, -1, -1, -1}}
	es := a.Eng.Status()
	st.BPM, st.TrackID = es.BPM, es.ID
	if t, ok := a.Lib.Get(es.ID); ok {
		for i, c := range t.Cues {
			if i < 4 {
				st.Cues[i] = c
			}
		}
	}
	for _, t := range a.Lib.Tracks() {
		st.Total++
		if t.Analyzed {
			st.Analyzed++
		}
	}
	a.an.mu.Lock()
	st.Analyzing = a.an.running
	a.an.mu.Unlock()
	return st
}

func (a *App) pushDJ() { a.Hub.Send("dj", a.djState()) }

// Analyze measures BPM and loudness of every song not measured yet, in the background,
// one song at a time at low priority.
func (a *App) Analyze() {
	a.an.mu.Lock()
	if a.an.running {
		a.an.mu.Unlock()
		return
	}
	a.an.running = true
	a.an.mu.Unlock()
	a.pushDJ()
	go func() {
		defer func() {
			a.an.mu.Lock()
			a.an.running = false
			a.an.mu.Unlock()
			a.pushDJ()
		}()
		last := time.Now()
		for _, t := range a.Lib.Tracks() {
			select {
			case <-a.stop:
				return
			default:
			}
			if t.Analyzed {
				continue
			}
			bpm, gain := analyzeFile(t.Path)
			a.Lib.SetAnalysis(t.ID, bpm, gain)
			if time.Since(last) > time.Second {
				last = time.Now()
				a.pushDJ()
			}
		}
	}()
}

func analyzeFile(path string) (bpm, gain float64) {
	d, err := audio.Open(path)
	if err != nil {
		return 0, 0
	}
	defer d.Close()
	an := dj.NewAnalyzer(d.SampleRate(), d.Channels())
	buf := make([]float32, 8192*d.Channels())
	for i := 0; ; i++ {
		n, err := d.Read(buf)
		an.Feed(buf[:n*d.Channels()])
		if err != nil || n == 0 {
			break
		}
		if i%16 == 0 {
			time.Sleep(time.Millisecond) // stay out of the way of playback
		}
	}
	bpm, _ = an.BPM()
	gain, _ = an.GainDb()
	return
}

func (a *App) djRoutes(mux *http.ServeMux) {
	mux.HandleFunc("GET /api/dj", func(w http.ResponseWriter, r *http.Request) { writeJSON(w, a.djState()) })
	mux.HandleFunc("POST /api/dj", func(w http.ResponseWriter, r *http.Request) {
		s := a.Eng.DJ()
		if err := json.NewDecoder(r.Body).Decode(&s); err != nil { // fields sent replace the current ones
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		a.Player.SetDJ(s)
		a.pushDJ()
		writeJSON(w, a.djState())
	})
	mux.HandleFunc("POST /api/dj/fx", func(w http.ResponseWriter, r *http.Request) {
		var fx dj.LiveFx
		if err := json.NewDecoder(r.Body).Decode(&fx); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		a.Eng.SetLiveFx(fx)
		a.pushDJ()
		writeJSON(w, a.djState())
	})
	mux.HandleFunc("POST /api/dj/cue", func(w http.ResponseWriter, r *http.Request) {
		var c struct {
			K  int    `json:"k"`
			Op string `json:"op"` // tap (save if empty, else jump), clear
		}
		json.NewDecoder(r.Body).Decode(&c)
		st := a.djState()
		if st.TrackID == "" || c.K < 0 || c.K > 3 {
			http.Error(w, "nothing playing", http.StatusBadRequest)
			return
		}
		switch {
		case c.Op == "clear":
			a.Lib.SetCue(st.TrackID, c.K, -1)
		case st.Cues[c.K] < 0:
			a.Lib.SetCue(st.TrackID, c.K, a.Eng.Status().PositionMs)
		default:
			a.Eng.SeekMs(st.Cues[c.K])
			a.Player.Touch()
		}
		a.pushDJ()
		writeJSON(w, a.djState())
	})
	mux.HandleFunc("POST /api/dj/analyze", func(w http.ResponseWriter, r *http.Request) {
		a.Analyze()
		writeJSON(w, a.djState())
	})
}

// ---- Lyrics ----

// LyricsState is what the Lyrics window shows for one song.
type LyricsState struct {
	ID       string        `json:"id"`
	Title    string        `json:"title"`
	Artist   string        `json:"artist"`
	Found    lyrics.Found  `json:"found"`
	Lines    []lyrics.Line `json:"lines"`
	InFile   bool          `json:"inFile"`
	Searched bool          `json:"searched"`
	Message  string        `json:"message,omitempty"`
}

func (a *App) lyricsOf(id string) LyricsState {
	st := LyricsState{ID: id, Lines: []lyrics.Line{}}
	t, ok := a.Lib.Get(id)
	if !ok {
		return st
	}
	st.Title, st.Artist = t.Title, t.Artist
	if f, ok := lyrics.ReadEmbedded(t.Path); ok {
		st.Found, st.InFile = f, true
	} else if f, ok := a.lyr.Get(id); ok {
		st.Found, st.Searched = f, true
	}
	if st.Found.Synced != "" {
		st.Lines = lyrics.Parse(st.Found.Synced)
	}
	return st
}

func (a *App) lyricsRoutes(mux *http.ServeMux) {
	cur := func(r *http.Request) string {
		if id := r.PathValue("id"); id != "" && id != "current" {
			return id
		}
		return a.Eng.Status().ID
	}
	mux.HandleFunc("POST /api/lyrics/show", func(w http.ResponseWriter, r *http.Request) {
		var b struct{ ID string }
		json.NewDecoder(r.Body).Decode(&b)
		a.Hub.Send("lyricsShow", map[string]string{"id": b.ID})
		writeJSON(w, map[string]bool{"ok": true})
	})
	mux.HandleFunc("GET /api/lyrics/{id}", func(w http.ResponseWriter, r *http.Request) { writeJSON(w, a.lyricsOf(cur(r))) })
	mux.HandleFunc("POST /api/lyrics/{id}/find", func(w http.ResponseWriter, r *http.Request) {
		id := cur(r)
		t, ok := a.Lib.Get(id)
		if !ok {
			http.Error(w, "no such song", http.StatusNotFound)
			return
		}
		f, found, err := a.lrc.Find(t.Title, t.Artist, t.Album, int(t.DurationMs/1000))
		st := a.lyricsOf(id)
		switch {
		case err != nil:
			st.Message = "Couldn't reach LRCLIB: " + err.Error()
		case !found:
			st.Message = "No lyrics found on LRCLIB for this song."
			a.lyr.Put(id, lyrics.Found{Source: "none"})
		default:
			a.lyr.Put(id, f)
			if !st.InFile {
				st = a.lyricsOf(id)
			}
			if f.Synced != "" {
				st.Message = "Synced lyrics found."
			} else {
				st.Message = "Lyrics found (not synced)."
			}
			st.Searched = true
		}
		writeJSON(w, st)
	})
	mux.HandleFunc("POST /api/lyrics/{id}/save", func(w http.ResponseWriter, r *http.Request) {
		id := cur(r)
		t, ok := a.Lib.Get(id)
		f, have := a.lyr.Get(id)
		if !ok || !have || (f.Synced == "" && f.Plain == "") {
			http.Error(w, "find lyrics first", http.StatusBadRequest)
			return
		}
		text := f.Synced
		if text == "" {
			text = f.Plain
		}
		if err := lyrics.WriteEmbedded(t.Path, text); err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		go a.Lib.Scan()
		st := a.lyricsOf(id)
		st.Message = "Saved into the file."
		writeJSON(w, st)
	})
}

func lyricsFile(dir string) string { return filepath.Join(dir, "lyrics.json") }

// autoAnalyze measures new songs in the background a little after they arrive.
func (a *App) autoAnalyze() {
	t := time.NewTicker(45 * time.Second)
	defer t.Stop()
	for {
		select {
		case <-a.stop:
			return
		case <-t.C:
			if a.Lib.Scanning() {
				continue
			}
			for _, tr := range a.Lib.Tracks() {
				if !tr.Analyzed {
					a.Analyze()
					break
				}
			}
		}
	}
}
