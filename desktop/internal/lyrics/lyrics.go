// Package lyrics finds, keeps and saves song lyrics (port of the Android app's lyrics):
// time-synced LRC from LRCLIB (lrclib.net, free, no account), lyrics already inside the
// file, and writing them into the file (FLAC Vorbis comment / MP3 ID3 USLT).
package lyrics

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"
)

// Line is one timed line.
type Line struct {
	Ms   int64  `json:"ms"`
	Text string `json:"text"`
}

// Found is lyrics for one song. Synced is LRC text ("[00:27.93] line"), Plain just the words.
type Found struct {
	Synced       string `json:"synced,omitempty"`
	Plain        string `json:"plain,omitempty"`
	Instrumental bool   `json:"instrumental,omitempty"`
	Source       string `json:"source,omitempty"` // "file", "LRCLIB"
}

// Empty reports whether there is nothing to show.
func (f Found) Empty() bool { return f.Synced == "" && f.Plain == "" && !f.Instrumental }

var (
	stamp     = regexp.MustCompile(`^\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?]`)
	offsetTag = regexp.MustCompile(`(?i)^\[offset:\s*([+-]?\d+)\s*]`)
)

// Parse reads LRC text: several stamps per line, 2- or 3-digit fractions, the [offset:±ms]
// tag; metadata lines like [ar:…] are skipped.
func Parse(text string) []Line {
	var off int64
	var out []Line
	for _, raw := range strings.Split(text, "\n") {
		line := strings.TrimSpace(raw)
		if m := offsetTag.FindStringSubmatch(line); m != nil {
			off, _ = strconv.ParseInt(m[1], 10, 64)
			continue
		}
		rest := line
		var times []int64
		for {
			m := stamp.FindStringSubmatch(rest)
			if m == nil {
				break
			}
			mn, _ := strconv.ParseInt(m[1], 10, 64)
			sc, _ := strconv.ParseInt(m[2], 10, 64)
			var ms int64
			switch f := m[3]; len(f) {
			case 0:
			case 1:
				v, _ := strconv.ParseInt(f, 10, 64)
				ms = v * 100
			case 2:
				v, _ := strconv.ParseInt(f, 10, 64)
				ms = v * 10
			default:
				ms, _ = strconv.ParseInt(f[:3], 10, 64)
			}
			times = append(times, mn*60000+sc*1000+ms)
			rest = rest[len(m[0]):]
		}
		if len(times) == 0 {
			continue
		}
		for _, t := range times {
			out = append(out, Line{Ms: max(0, t-off), Text: strings.TrimSpace(rest)}) // positive offset: lyrics earlier
		}
	}
	sort.SliceStable(out, func(i, j int) bool { return out[i].Ms < out[j].Ms })
	return out
}

// Current is the index of the line being sung at ms (-1 before the first).
func Current(lines []Line, ms int64) int {
	return sort.Search(len(lines), func(i int) bool { return lines[i].Ms > ms }) - 1
}

// ToPlain drops the time stamps.
func ToPlain(lrc string) string {
	var b strings.Builder
	for i, l := range Parse(lrc) {
		if i > 0 {
			b.WriteByte('\n')
		}
		b.WriteString(l.Text)
	}
	return b.String()
}

// Looks like LRC (has time stamps)?
func IsLRC(s string) bool {
	for _, l := range strings.Split(s, "\n") {
		if stamp.MatchString(strings.TrimSpace(l)) {
			return true
		}
	}
	return false
}

// ---- LRCLIB ----

// Client searches LRCLIB.
type Client struct {
	Base string
	HTTP *http.Client
}

// NewClient talks to lrclib.net.
func NewClient() *Client {
	return &Client{Base: "https://lrclib.net/api", HTTP: &http.Client{Timeout: 15 * time.Second}}
}

type lrclibItem struct {
	Duration     *float64 `json:"duration"`
	Synced       *string  `json:"syncedLyrics"`
	Plain        *string  `json:"plainLyrics"`
	Instrumental bool     `json:"instrumental"`
}

func (it lrclibItem) found() Found {
	f := Found{Instrumental: it.Instrumental, Source: "LRCLIB"}
	if it.Synced != nil {
		f.Synced = strings.TrimSpace(*it.Synced)
	}
	if it.Plain != nil {
		f.Plain = strings.TrimSpace(*it.Plain)
	}
	return f
}

func (c *Client) get(u string, v any) error {
	req, _ := http.NewRequest("GET", u, nil)
	req.Header.Set("User-Agent", "Kororythm-Windows/2.3 (https://github.com/jose00735/Kororythm-)")
	res, err := c.HTTP.Do(req)
	if err != nil {
		return err
	}
	defer res.Body.Close()
	if res.StatusCode == 404 {
		return errNotFound
	}
	if res.StatusCode != 200 {
		return fmt.Errorf("LRCLIB answered %d", res.StatusCode)
	}
	return json.NewDecoder(io.LimitReader(res.Body, 4<<20)).Decode(v)
}

var errNotFound = errors.New("not found")

// Find looks up lyrics: exact match by title + artist (+ album, duration), then a search
// picking the closest duration that has lyrics. ok is false when nothing fits.
func (c *Client) Find(title, artist, album string, durationSec int) (Found, bool, error) {
	if artist != "" {
		q := url.Values{"track_name": {title}, "artist_name": {artist}}
		if album != "" {
			q.Set("album_name", album)
		}
		if durationSec > 0 {
			q.Set("duration", strconv.Itoa(durationSec))
		}
		var it lrclibItem
		if err := c.get(c.Base+"/get?"+q.Encode(), &it); err == nil {
			if f := it.found(); !f.Empty() {
				return f, true, nil
			}
		} else if err != errNotFound {
			return Found{}, false, err
		}
	}
	q := url.Values{"q": {title}}
	if artist != "" {
		q = url.Values{"track_name": {title}, "artist_name": {artist}}
	}
	var items []lrclibItem
	if err := c.get(c.Base+"/search?"+q.Encode(), &items); err != nil {
		if err == errNotFound {
			return Found{}, false, nil
		}
		return Found{}, false, err
	}
	f, ok := PickBest(items, durationSec)
	return f, ok, nil
}

// PickBest chooses among search results: within 10 s of the song's length, synced first.
func PickBest(items []lrclibItem, durationSec int) (Found, bool) {
	best, bestScore := -1, math.MaxFloat64
	for i, it := range items {
		f := it.found()
		if f.Synced == "" && f.Plain == "" {
			continue
		}
		d := 0.0
		if durationSec > 0 && it.Duration != nil {
			d = math.Abs(*it.Duration - float64(durationSec))
			if d > 10 {
				continue // probably another version of the song
			}
		}
		score := d + float64(i)*0.01
		if f.Synced == "" {
			score += 5
		}
		if score < bestScore {
			best, bestScore = i, score
		}
	}
	if best < 0 {
		return Found{}, false
	}
	return items[best].found(), true
}

// ---- Store: lyrics found online, kept per song ----

// Store keeps lyrics by song id in a JSON file.
type Store struct {
	mu   sync.Mutex
	file string
	m    map[string]Found
}

// OpenStore loads (or starts) the store.
func OpenStore(file string) *Store {
	s := &Store{file: file, m: map[string]Found{}}
	if b, err := os.ReadFile(file); err == nil {
		json.Unmarshal(b, &s.m)
	}
	return s
}

// Get returns stored lyrics.
func (s *Store) Get(id string) (Found, bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	f, ok := s.m[id]
	return f, ok
}

// Put stores lyrics.
func (s *Store) Put(id string, f Found) error {
	s.mu.Lock()
	s.m[id] = f
	b, _ := json.Marshal(s.m)
	s.mu.Unlock()
	os.MkdirAll(filepath.Dir(s.file), 0o755)
	tmp := s.file + ".tmp"
	if err := os.WriteFile(tmp, b, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, s.file)
}
