package player

import (
	"fmt"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/jose00735/kororythm/desktop/internal/audio"
	"github.com/jose00735/kororythm/desktop/internal/library"
	"github.com/jose00735/kororythm/desktop/internal/settings"
)

// playing makes a player with six short songs in the queue, the first one playing.
func playing(t *testing.T) (*Player, *audio.Engine) {
	dir := t.TempDir()
	song, err := os.ReadFile("../audio/testdata/head.flac")
	if err != nil {
		t.Fatal(err)
	}
	music := filepath.Join(dir, "music")
	_ = os.MkdirAll(music, 0o755)
	for i := range 6 {
		if err := os.WriteFile(filepath.Join(music, fmt.Sprintf("%d.flac", i)), song, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	lib := library.Open(filepath.Join(dir, "library.json"))
	t.Cleanup(func() { _ = lib.Close() })
	lib.SetFolders([]string{music})
	lib.Scan()
	for i := 0; i < 200 && (lib.Count() < 6 || lib.Scanning()); i++ {
		time.Sleep(10 * time.Millisecond)
	}
	var ids []string
	for _, s := range lib.Songs(library.Filter{}) {
		ids = append(ids, s.ID)
	}
	if len(ids) != 6 {
		t.Fatalf("%d songs", len(ids))
	}
	eng := audio.NewEngine()
	p := New(lib, eng, settings.Open(filepath.Join(dir, "settings.json")))
	p.CycleRepeat() // all: it never ends
	p.PlayTracks(ids, 0, "test")
	return p, eng
}

// same waits for the queue and the engine to agree: the song on the screen is the one you hear.
func same(p *Player, eng *audio.Engine) bool {
	for range 100 {
		if st := p.State(); st.Track != nil && st.Track.ID == eng.Status().ID {
			return true
		}
		time.Sleep(2 * time.Millisecond)
	}
	return false
}

// Every Next moves the queue by one, however soon after the last one it comes.
func TestEveryNextCounts(t *testing.T) {
	p, eng := playing(t)
	for i := 1; i <= 120; i++ {
		p.Next()
		if got := p.State().Cur; got != i%6 {
			t.Fatalf("after Next number %d the queue is at %d, not %d", i, got, i%6)
		}
		time.Sleep(time.Duration(i%7) * time.Millisecond)
		if !same(p, eng) {
			t.Fatalf("after Next number %d the screen shows another song than the one playing", i)
		}
	}
}

// Songs that follow by themselves come in order, and the queue goes along.
func TestQueueFollowsTheEngine(t *testing.T) {
	p, eng := playing(t)
	out := make([]float32, 4096)
	was, moves := 0, 0
	for end := time.Now().Add(20 * time.Second); moves < 25; {
		if time.Now().After(end) {
			t.Fatalf("only %d songs in 20 s", moves)
		}
		eng.Read(out)
		time.Sleep(200 * time.Microsecond) // as a sound card would, leave time to prepare the next song
		if !same(p, eng) {
			t.Fatal("the screen shows another song than the one playing")
		}
		if cur := p.State().Cur; cur != was {
			if cur != (was+1)%6 {
				t.Fatalf("song %d came after %d", cur, was)
			}
			was = cur
			moves++
		}
	}
}
