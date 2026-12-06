// Package rec records what Kororythm does while the user reproduces a problem
// (RECORD in the Sync window): every sync request and how its bytes move, sync
// events, the app's own log lines, and every two seconds a heartbeat of the
// transfers still open and how long each has gone without a byte. Stopping
// writes nothing more; the file stays in Documents\Kororythm Logs to send on.
package rec

import (
	"fmt"
	"io"
	"log"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

var (
	mu      sync.Mutex
	file    *os.File
	path    string
	started time.Time
	stop    chan struct{}
	oldLog  io.Writer = os.Stderr
	flows             = map[int64]*Flow{}
	nextID  atomic.Int64
	on      atomic.Bool
	extra   []func() string
)

// On reports whether a recording is running.
func On() bool { return on.Load() }

// Path is the file being (or last) recorded.
func Path() string { mu.Lock(); defer mu.Unlock(); return path }

// Since is when the recording started (zero when off).
func Since() time.Time { mu.Lock(); defer mu.Unlock(); return started }

// AddHeartbeat adds a line to every heartbeat (e.g. the sync sessions).
func AddHeartbeat(f func() string) { mu.Lock(); extra = append(extra, f); mu.Unlock() }

// Start begins a new recording in dir; header goes at the top (version, OS…).
func Start(dir, header string) (string, error) {
	mu.Lock()
	defer mu.Unlock()
	if file != nil {
		return path, nil
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return "", err
	}
	now := time.Now()
	p := filepath.Join(dir, "kororythm-pc-"+now.Format("2006-01-02_15-04-05")+".txt")
	f, err := os.Create(p)
	if err != nil {
		return "", err
	}
	file, path, started, stop = f, p, now, make(chan struct{})
	fmt.Fprintf(f, "KORORYTHM RECORDING (PC)\nstarted %s\n%s\nGo %s %s/%s, %d CPUs\n\n", now.Format(time.RFC3339), header, runtime.Version(), runtime.GOOS, runtime.GOARCH, runtime.NumCPU())
	on.Store(true)
	log.SetOutput(io.MultiWriter(oldLog, logTee{}))
	go beat(stop)
	return p, nil
}

// Stop ends the recording and returns its file.
func Stop() (string, error) {
	mu.Lock()
	if file == nil {
		mu.Unlock()
		return "", fmt.Errorf("not recording")
	}
	on.Store(false)
	close(stop)
	fmt.Fprintf(file, "%s  REC   stopped after %s\n", stamp(), time.Since(started).Round(time.Second))
	err := file.Close()
	file, started = nil, time.Time{}
	p := path
	mu.Unlock()
	log.SetOutput(oldLog)
	return p, err
}

func stamp() string { return time.Now().Format("15:04:05.000") }

func write(line string) {
	mu.Lock()
	if file != nil {
		file.WriteString(line)
	}
	mu.Unlock()
}

// Logf writes one line under tag (SYNC, HTTP, APP…) when recording.
func Logf(tag, format string, args ...any) {
	if !on.Load() {
		return
	}
	msg := strings.TrimRight(fmt.Sprintf(format, args...), "\n")
	write(fmt.Sprintf("%s  %-5s %s\n", stamp(), tag, msg))
}

type logTee struct{}

func (logTee) Write(p []byte) (int, error) {
	Logf("LOG", "%s", string(p))
	return len(p), nil
}

// Flow is one transfer (a request and its body) whose bytes the heartbeat watches.
type Flow struct {
	id    int64
	what  string
	total int64
	bytes atomic.Int64
	last  atomic.Int64 // unix nanos of the last byte
	start time.Time
}

// Open starts watching a transfer; total may be -1 when unknown. Nil when off.
func Open(what string, total int64) *Flow {
	if !on.Load() {
		return nil
	}
	f := &Flow{id: nextID.Add(1), what: what, total: total, start: time.Now()}
	f.last.Store(time.Now().UnixNano())
	mu.Lock()
	flows[f.id] = f
	mu.Unlock()
	return f
}

// Add counts n bytes moved.
func (f *Flow) Add(n int) {
	if f == nil || n <= 0 {
		return
	}
	f.bytes.Add(int64(n))
	f.last.Store(time.Now().UnixNano())
}

// Close stops watching; how it ended is written.
func (f *Flow) Close(how string) {
	if f == nil {
		return
	}
	mu.Lock()
	delete(flows, f.id)
	mu.Unlock()
	d := time.Since(f.start)
	b := f.bytes.Load()
	Logf("FLOW", "#%d end %s: %s, %s in %s (%s/s)", f.id, f.what, how, size(b), d.Round(time.Millisecond), size(int64(float64(b)/max(d.Seconds(), 0.001))))
}

func size(b int64) string {
	switch {
	case b >= 1<<20:
		return fmt.Sprintf("%.1f MB", float64(b)/(1<<20))
	case b >= 1<<10:
		return fmt.Sprintf("%.0f KB", float64(b)/(1<<10))
	}
	return fmt.Sprintf("%d B", b)
}

func beat(stop chan struct{}) {
	t := time.NewTicker(2 * time.Second)
	defer t.Stop()
	for {
		select {
		case <-stop:
			return
		case <-t.C:
		}
		var ms runtime.MemStats
		runtime.ReadMemStats(&ms)
		mu.Lock()
		open := make([]*Flow, 0, len(flows))
		for _, f := range flows {
			open = append(open, f)
		}
		ex := append([]func() string(nil), extra...)
		mu.Unlock()
		sort.Slice(open, func(i, j int) bool { return open[i].id < open[j].id })
		var b strings.Builder
		fmt.Fprintf(&b, "%d transfers open, %d goroutines, %d MB heap", len(open), runtime.NumGoroutine(), ms.HeapAlloc>>20)
		for _, f := range open {
			idle := time.Since(time.Unix(0, f.last.Load())).Round(100 * time.Millisecond)
			tot := "?"
			if f.total >= 0 {
				tot = size(f.total)
			}
			warn := ""
			if idle > 10*time.Second {
				warn = "  <-- STALLED"
			}
			fmt.Fprintf(&b, "\n               #%d %s: %s of %s, open %s, last byte %s ago%s", f.id, f.what, size(f.bytes.Load()), tot, time.Since(f.start).Round(time.Second), idle, warn)
		}
		for _, f := range ex {
			if s := f(); s != "" {
				b.WriteString("\n               " + s)
			}
		}
		Logf("BEAT", "%s", b.String())
	}
}
