package dj

import (
	"math"
	"testing"
)

const fs = 44100

func sine(freq, amp float64, secs float64) []float32 {
	n := int(secs * fs)
	out := make([]float32, n*2)
	for i := 0; i < n; i++ {
		v := float32(amp * math.Sin(2*math.Pi*freq*float64(i)/fs))
		out[2*i], out[2*i+1] = v, v
	}
	return out
}

func TestBPMOfClicks(t *testing.T) {
	a := NewAnalyzer(fs, 2)
	n := 20 * fs
	buf := make([]float32, n*2)
	beat := fs * 60 / 124
	for i := 0; i < n; i++ {
		if k := i % beat; k < 900 { // a short decaying low thump each beat
			v := float32(math.Exp(-float64(k)/200) * math.Sin(2*math.Pi*60*float64(k)/fs))
			buf[2*i], buf[2*i+1] = v, v
		}
	}
	a.Feed(buf)
	bpm, ok := a.BPM()
	if !ok || math.Abs(bpm-124) > 1.5 {
		t.Fatalf("bpm %.1f ok=%v, want 124", bpm, ok)
	}
}

func TestLoudnessTracksLevel(t *testing.T) {
	a, b := NewAnalyzer(fs, 2), NewAnalyzer(fs, 2)
	a.Feed(sine(997, 0.5, 5))
	b.Feed(sine(997, 0.25, 5))
	la, _ := a.LoudnessLUFS()
	lb, _ := b.LoudnessLUFS()
	if d := la - lb; math.Abs(d-6.02) > 0.2 {
		t.Fatalf("halving the level changed loudness by %.2f dB", d)
	}
	if g, _ := a.GainDb(); math.Abs(g-(-18-la)) > 1e-9 {
		t.Fatal("gain")
	}
}

func crossings(buf []float32) int {
	n := 0
	for i := 2; i < len(buf); i += 2 {
		if (buf[i-2] < 0) != (buf[i] < 0) {
			n++
		}
	}
	return n
}

func runTempo(speed float64, lock bool, in []float32) []float32 {
	tp := NewTempo(fs)
	tp.Set(speed, lock)
	var out []float32
	block := make([]float32, 1024*2)
	pos := 0
	for {
		if need := tp.Need(1024); need > 0 && pos < len(in) {
			end := min(len(in), pos+need*2)
			tp.Push(in[pos:end])
			pos = end
		}
		got := tp.Pull(block)
		out = append(out, block[:got*2]...)
		if got == 0 && pos >= len(in) {
			return out
		}
	}
}

func TestTempoKeyLock(t *testing.T) {
	in := sine(440, 0.5, 4)
	fast := runTempo(1.08, true, in)
	ratio := float64(len(in)) / float64(len(fast))
	if math.Abs(ratio-1.08) > 0.03 {
		t.Fatalf("key-locked length ratio %.3f, want 1.08", ratio)
	}
	// same pitch: crossings per second unchanged
	f0 := float64(crossings(in)) / (float64(len(in)/2) / fs)
	f1 := float64(crossings(fast)) / (float64(len(fast)/2) / fs)
	if math.Abs(f1/f0-1) > 0.02 {
		t.Fatalf("key lock moved the pitch: %.1f vs %.1f", f1, f0)
	}
	vari := runTempo(1.08, false, in)
	f2 := float64(crossings(vari)) / (float64(len(vari)/2) / fs)
	if math.Abs(f2/f0-1.08) > 0.02 {
		t.Fatalf("varispeed pitch ratio %.3f, want 1.08", f2/f0)
	}
}

func TestOutroModesFinish(t *testing.T) {
	src := sine(220, 0.6, 6)
	for _, tr := range Transitions {
		o := NewOutro(tr, fs, max(tr.DefaultMs, 500), 120)
		pos, total := 0, 0
		buf := make([]float32, 512*2)
		var peakEnd float32
		for i := 0; i < 2000 && !o.Finished(); i++ {
			for o.NeedsInput() && pos < len(src) {
				o.Push(src[pos : pos+512*2])
				pos += 512 * 2
			}
			n := o.Pull(buf)
			total += n
			if n > 0 && o.Finished() {
				for _, v := range buf[(n-1)*2 : n*2] {
					peakEnd = max(peakEnd, float32(math.Abs(float64(v))))
				}
			}
		}
		if !o.Finished() {
			t.Fatalf("%s never finished (%d frames)", tr.ID, total)
		}
		if peakEnd > 0.05 {
			t.Errorf("%s ends loud (%.2f): should fade out", tr.ID, peakEnd)
		}
	}
}

func TestIntroFadesIn(t *testing.T) {
	in := NewIntro(Crossfade, fs, 1000)
	buf := sine(220, 1, 1)
	in.Process(buf)
	if math.Abs(float64(buf[2])) > 0.01 || !in.Finished() {
		t.Fatal("intro should start silent and finish after its length")
	}
}

func TestLivePads(t *testing.T) {
	l := NewLive(fs)
	l.Update(LiveFx{Bitcrush: true, Gate: true, Echo: true, Flanger: true, Filter: -0.5, RepeatBeats: 0.25}, 128)
	buf := sine(440, 0.9, 2)
	l.Process(buf)
	for _, v := range buf {
		if v > 1 || v < -1 || math.IsNaN(float64(v)) {
			t.Fatal("pads must stay in range")
		}
	}
	l.Update(LiveFx{}, 128)
	if l.Active() {
		t.Fatal("all pads off")
	}
}
