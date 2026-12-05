package audio

import (
	"math"
	"testing"

	"github.com/jose00735/kororythm/desktop/internal/dj"
)

func rms(b []float32) float64 {
	s := 0.0
	for _, v := range b {
		s += float64(v) * float64(v)
	}
	return math.Sqrt(s / float64(len(b)))
}

func drain(e *Engine) []string {
	var ids []string
	for {
		select {
		case ev := <-e.events:
			if ev.Kind == "start" {
				ids = append(ids, ev.ID)
			}
		default:
			return ids
		}
	}
}

func TestTransitionCrossfade(t *testing.T) {
	e := NewEngine()
	e.SetDJ(dj.Settings{Transition: "crossfade", DurationMs: 600, Tempo: 1})
	if err := e.Play("a", "testdata/a.flac"); err != nil {
		t.Fatal(err)
	}
	pull(e, OutRate/2)
	drain(e)
	if err := e.TransitionTo("tail", "testdata/tail.flac"); err != nil {
		t.Fatal(err)
	}
	if e.Status().Transition != "crossfade" || e.Status().ID != "tail" {
		t.Fatalf("status %+v", e.Status())
	}
	mid := pull(e, OutRate/4)
	if rms(mid) < 0.01 {
		t.Fatal("crossfade went silent")
	}
	pull(e, OutRate/2)
	if e.Status().Transition != "" {
		t.Fatal("transition should be over after its length")
	}
}

func TestTransitionRewindDrops(t *testing.T) {
	e := NewEngine()
	e.SetDJ(dj.Settings{Transition: "rewind", DurationMs: 800, Tempo: 1})
	e.Play("a", "testdata/a.flac")
	pull(e, OutRate*2) // enough history
	if err := e.TransitionTo("tail", "testdata/tail.flac"); err != nil {
		t.Fatal(err)
	}
	fx := pull(e, OutRate/4)
	if rms(fx) < 0.01 {
		t.Fatal("rewind should be audible")
	}
	if p := e.Status().PositionMs; p != 0 {
		t.Fatalf("the new song should wait for the effect, at %d ms", p)
	}
	pull(e, OutRate) // effect over, new song running
	if p := e.Status().PositionMs; p < 300 {
		t.Fatalf("new song did not start after the rewind (at %d ms)", p)
	}
}

func TestAutoMixStartsEarly(t *testing.T) {
	e := NewEngine()
	e.SetDJ(dj.Settings{Transition: "crossfade", DurationMs: 500, AutoMix: true, Tempo: 1})
	e.SetNextFunc(func() (string, string, bool) { return "tail", "testdata/tail.flac", true })
	e.Play("a", "testdata/a.flac")
	waitPreload(t, e)
	drain(e)
	pull(e, OutRate*36/10) // 3.6 s of a 4 s song
	if ids := drain(e); len(ids) != 1 || ids[0] != "tail" {
		t.Fatalf("auto-mix should have started the next song before the end, got %v", ids)
	}
}

func TestTempoMovesFaster(t *testing.T) {
	e := NewEngine()
	e.SetDJ(dj.Settings{Transition: "cut", Tempo: 1.08, KeyLock: true})
	e.Play("a", "testdata/a.flac")
	pull(e, OutRate)
	if p := e.Status().PositionMs; math.Abs(float64(p)-1080) > 60 {
		t.Fatalf("at +8%% one second of output should cover ~1080 ms of song, got %d", p)
	}
	if e.Status().BPM != 0 {
		t.Fatal("no analysis: bpm unknown")
	}
}

func TestLevelingTurnsDown(t *testing.T) {
	e := NewEngine()
	e.SetInfo(func(id string) (float64, float64, bool) { return 120, -12, true })
	e.SetDJ(dj.Settings{Transition: "cut", Tempo: 1, Leveling: true})
	e.Play("a", "testdata/a.flac")
	if e.Status().BPM != 120 {
		t.Fatal("bpm from analysis")
	}
	loud := NewEngine()
	loud.Play("a", "testdata/a.flac")
	r1, r0 := rms(pull(e, 4096)), rms(pull(loud, 4096))
	if ratio := r1 / r0; math.Abs(ratio-math.Pow(10, -12.0/20)) > 0.02 {
		t.Fatalf("levelled/unlevelled = %.3f", ratio)
	}
}
