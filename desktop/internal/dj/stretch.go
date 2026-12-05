package dj

import "math"

// Tempo plays a stream faster or slower (±8 %). Without key lock it is a turntable: pitch
// moves with speed (linear-interpolation varispeed). With key lock it time-stretches with
// WSOLA (waveform-similarity overlap-add), so the key stays put.
type Tempo struct {
	rate    int
	speed   float64
	keyLock bool

	in  []float32 // input FIFO, interleaved stereo
	pos float64   // varispeed read position (frames into in)
	// WSOLA
	frame, overlap, search int
	win                    []float32
	out                    []float32 // finished output frames waiting to be read
	prevTail               []float32 // last overlap of the previous grain
	anaPos                 float64   // where the next grain is taken from (frames into in)
}

// NewTempo makes a pass-through tempo stage.
func NewTempo(rate int) *Tempo {
	t := &Tempo{rate: rate, speed: 1, keyLock: true}
	t.frame = rate * 46 / 1000 // ~46 ms grains
	t.overlap = t.frame / 2
	t.search = rate * 8 / 1000
	t.win = make([]float32, t.overlap)
	for i := range t.win {
		t.win[i] = float32(0.5 - 0.5*math.Cos(math.Pi*float64(i)/float64(t.overlap)))
	}
	return t
}

// Set changes speed and key lock; changing either restarts the stage cleanly.
func (t *Tempo) Set(speed float64, keyLock bool) {
	if speed == t.speed && keyLock == t.keyLock {
		return
	}
	t.speed, t.keyLock = speed, keyLock
	t.Reset()
}

// Active reports whether the stage changes anything.
func (t *Tempo) Active() bool { return math.Abs(t.speed-1) > 1e-4 }

// Reset drops buffered audio (after a seek or a new song).
func (t *Tempo) Reset() {
	t.in, t.out, t.prevTail = t.in[:0], t.out[:0], nil
	t.pos, t.anaPos = 0, 0
}

// Need is how many input frames to push before Pull can give n frames.
func (t *Tempo) Need(n int) int {
	have := len(t.in)/ch - int(t.pos)
	if t.keyLock {
		have = len(t.in)/ch - int(t.anaPos)
		return max(0, int(float64(n)*t.speed)+t.frame+t.search*2-have)
	}
	return max(0, int(float64(n)*t.speed)+2-have)
}

// Push adds input frames.
func (t *Tempo) Push(in []float32) { t.in = append(t.in, in...) }

// Pull writes up to len(out)/2 frames, returning how many.
func (t *Tempo) Pull(out []float32) int {
	n := len(out) / ch
	if !t.keyLock {
		got := 0
		for got < n {
			i := int(t.pos)
			if i+1 >= len(t.in)/ch {
				break
			}
			f := float32(t.pos - float64(i))
			for c := 0; c < ch; c++ {
				a, b := t.in[i*ch+c], t.in[(i+1)*ch+c]
				out[got*ch+c] = a + (b-a)*f
			}
			t.pos += t.speed
			got++
		}
		t.compactVarispeed()
		return got
	}
	for len(t.out)/ch < n && t.grain() {
	}
	got := min(n, len(t.out)/ch)
	copy(out, t.out[:got*ch])
	t.out = append(t.out[:0], t.out[got*ch:]...)
	return got
}

// grain adds one WSOLA grain to out; false when more input is needed.
func (t *Tempo) grain() bool {
	frames := len(t.in) / ch
	start := int(t.anaPos)
	if start+t.frame+t.search*2 >= frames {
		return false
	}
	best := start
	if t.prevTail != nil { // find the offset that best continues the previous grain
		bestScore := math.Inf(-1)
		for off := max(0, start-t.search); off <= start+t.search; off++ {
			s := 0.0
			for k := 0; k < t.overlap; k += 4 {
				s += float64(t.prevTail[k*ch]*t.in[(off+k)*ch] + t.prevTail[k*ch+1]*t.in[(off+k)*ch+1])
			}
			if s > bestScore {
				bestScore, best = s, off
			}
		}
	}
	g := t.in[best*ch : (best+t.frame)*ch]
	hop := t.frame - t.overlap
	if t.prevTail == nil {
		t.out = append(t.out, g[:hop*ch]...)
	} else {
		for k := 0; k < t.overlap; k++ {
			w := t.win[k]
			for c := 0; c < ch; c++ {
				t.out = append(t.out, t.prevTail[k*ch+c]*(1-w)+g[k*ch+c]*w)
			}
		}
		t.out = append(t.out, g[t.overlap*ch:hop*ch]...)
	}
	t.prevTail = append(t.prevTail[:0], g[hop*ch:]...)
	_ = hop
	t.anaPos += float64(hop) * t.speed
	// drop consumed input
	if drop := int(t.anaPos) - t.search*2; drop > 8192 {
		t.in = append(t.in[:0], t.in[drop*ch:]...)
		t.anaPos -= float64(drop)
	}
	return true
}

func (t *Tempo) compactVarispeed() {
	if drop := int(t.pos); drop > 8192 {
		t.in = append(t.in[:0], t.in[drop*ch:]...)
		t.pos -= float64(drop)
	}
}

// Buffered is how many song frames went in but have not come out yet (for the position).
func (t *Tempo) Buffered() int64 {
	if !t.Active() {
		return 0
	}
	if t.keyLock {
		return int64(float64(len(t.in)/ch)-t.anaPos) + int64(float64(len(t.out)/ch)*t.speed)
	}
	return int64(float64(len(t.in)/ch) - t.pos)
}
