package dj

import "math"

// Outro is the effect on the OUTGOING song during a transition (port of OutroFx.kt).
// Interleaved stereo; it may give out more or fewer frames than it takes in (brake slows
// down; rewind and scratch first collect HistoryMs of audio, then play it backwards).
type Outro struct {
	Mode     Transition
	rate     int
	total    int
	history  int
	produced int

	fifo       []float32
	fifoFrames int
	readPos    float64

	echoLen int
	echoBuf []float32
	echoPos int

	lp [2]biquad

	Started bool
}

const ch = 2

// NewOutro makes the outgoing effect; bpm (0 = unknown) times the echo.
func NewOutro(mode Transition, rate, durationMs int, bpm float64) *Outro {
	o := &Outro{Mode: mode, rate: rate}
	o.total = max(1, durationMs*rate/1000)
	o.history = mode.HistoryMs * rate / 1000
	beat := 0.375
	if bpm > 0 {
		beat = 60 / bpm * 0.75
	}
	o.echoLen = max(1, int(beat*float64(rate)))
	o.echoBuf = make([]float32, o.echoLen*ch)
	o.lp = [2]biquad{newBiquad(), newBiquad()}
	o.fifo = make([]float32, max(4096, (o.history+rate)*ch))
	return o
}

// Finished is true once the effect has run its length.
func (o *Outro) Finished() bool { return o.produced >= o.total }

// NeedsInput: forward-reading modes want more of the old song; history modes only their window.
func (o *Outro) NeedsInput() bool {
	if o.Mode.HistoryMs > 0 {
		return o.fifoFrames < o.history
	}
	return o.fifoFrames-int(o.readPos) < 4096
}

// Push adds frames of the outgoing song.
func (o *Outro) Push(in []float32) {
	frames := len(in) / ch
	if need := (o.fifoFrames + frames) * ch; need > len(o.fifo) {
		n := make([]float32, max(need, len(o.fifo)*2))
		copy(n, o.fifo[:o.fifoFrames*ch])
		o.fifo = n
	}
	copy(o.fifo[o.fifoFrames*ch:], in)
	o.fifoFrames += frames
}

// Pull writes up to len(out)/2 frames and returns how many.
func (o *Outro) Pull(out []float32) int {
	max := len(out) / ch
	if o.Mode.HistoryMs > 0 && !o.Started && o.fifoFrames < o.history {
		return 0
	}
	n := 0
	for n < max {
		if o.produced >= o.total {
			out[n*ch], out[n*ch+1] = 0, 0
			n++
			continue
		}
		t := float64(o.produced) / float64(o.total)
		ok := true
		switch o.Mode.ID {
		case "cut":
			out[n*ch], out[n*ch+1] = 0, 0
		case "crossfade":
			ok = o.pass(out, n, float32(math.Cos(t*math.Pi/2)))
		case "echo":
			ok = o.echo(out, n, t)
		case "filter":
			ok = o.filter(out, n, t)
		case "brake":
			ok = o.brake(out, n, t)
		case "rewind":
			o.rewind(out, n, t)
		case "scratch":
			o.scratch(out, n)
		}
		if !ok {
			break
		}
		o.produced++
		n++
	}
	if n > 0 {
		o.Started = true
	}
	o.compact()
	return n
}

func (o *Outro) pass(out []float32, n int, g float32) bool {
	i := int(o.readPos)
	if i >= o.fifoFrames {
		return false
	}
	out[n*ch], out[n*ch+1] = o.fifo[i*ch]*g, o.fifo[i*ch+1]*g
	o.readPos++
	return true
}

func (o *Outro) echo(out []float32, n int, t float64) bool {
	i := int(o.readPos)
	if i >= o.fifoFrames {
		return false
	}
	in := float32(0)
	if t < 0.25 {
		in = float32(1 - t/0.25) // the song fades fast…
	}
	og := float32(1)
	if t > 0.6 {
		og = float32(1 - (t-0.6)/0.4) // …the echo tail rings on
	}
	for c := 0; c < ch; c++ {
		x := o.fifo[i*ch+c] * in
		d := o.echoBuf[o.echoPos*ch+c]
		o.echoBuf[o.echoPos*ch+c] = x + d*0.6
		out[n*ch+c] = (x + d*0.8) * og
	}
	o.echoPos = (o.echoPos + 1) % o.echoLen
	o.readPos++
	return true
}

func (o *Outro) filter(out []float32, n int, t float64) bool {
	i := int(o.readPos)
	if i >= o.fifoFrames {
		return false
	}
	if o.produced%64 == 0 {
		cut := 18000 * math.Pow(150.0/18000.0, t) // 18 kHz → 150 Hz
		for c := range o.lp {
			o.lp[c].lowPass(float64(o.rate), math.Min(cut, float64(o.rate)*0.45), 0.9)
		}
	}
	g := 1.0
	if t > 0.7 {
		g = 1 - (t-0.7)/0.3
	}
	for c := 0; c < ch; c++ {
		out[n*ch+c] = float32(o.lp[c].process(float64(o.fifo[i*ch+c])) * g)
	}
	o.readPos++
	return true
}

// brake: turntable power-off, speed (and pitch) fall to zero.
func (o *Outro) brake(out []float32, n int, t float64) bool {
	g := float32(1)
	if t > 0.9 {
		g = float32((1 - t) / 0.1)
	}
	if !o.interp(out, n, o.readPos, g) {
		return false
	}
	o.readPos += math.Pow(1-t, 1.6)
	return true
}

// rewind spins the last seconds backwards, speeding up from 1x to 3.5x.
func (o *Outro) rewind(out []float32, n int, t float64) {
	dur := float64(o.total) / float64(o.rate)
	back := (t + 1.25*t*t) * dur * float64(o.rate)
	pos := float64(o.history-2) - back
	if pos < 0 {
		out[n*ch], out[n*ch+1] = 0, 0
		return
	}
	g := float32(1)
	if t > 0.85 {
		g = float32((1 - t) / 0.15)
	}
	o.interp(out, n, pos, g)
}

// scratch: back-and-forth record scratches over the last moment of the song.
func (o *Outro) scratch(out []float32, n int) {
	t := float64(o.produced) / float64(o.total)
	sec := float64(o.produced) / float64(o.rate)
	const period = 0.2
	amp := 0.25 * float64(o.rate)
	pos := float64(o.history-2) - amp*(1-math.Cos(2*math.Pi*sec/period))/2
	g := 1.0
	if t > 0.85 {
		g = (1 - t) / 0.15
	}
	g *= 0.6 + 0.4*math.Abs(math.Sin(math.Pi*sec/period))
	o.interp(out, n, pos, float32(g))
}

func (o *Outro) interp(out []float32, n int, pos float64, g float32) bool {
	i := int(pos)
	if i < 0 || i+1 >= o.fifoFrames {
		return false
	}
	f := float32(pos - float64(i))
	for c := 0; c < ch; c++ {
		a, b := o.fifo[i*ch+c], o.fifo[(i+1)*ch+c]
		out[n*ch+c] = (a + (b-a)*f) * g
	}
	return true
}

func (o *Outro) compact() {
	if o.Mode.HistoryMs > 0 {
		if o.fifoFrames > o.history+1 {
			o.fifoFrames = o.history + 1
		}
		return
	}
	drop := int(o.readPos)
	if drop > 8192 {
		copy(o.fifo, o.fifo[drop*ch:o.fifoFrames*ch])
		o.fifoFrames -= drop
		o.readPos -= float64(drop)
	}
}

// Intro is the INCOMING song's entry in an overlapping transition: an equal-power fade-in,
// or a high-pass that opens up (filter sweep).
type Intro struct {
	mode  Transition
	rate  int
	total int
	n     int
	hp    [2]biquad
}

// NewIntro makes the incoming song's entry.
func NewIntro(mode Transition, rate, durationMs int) *Intro {
	return &Intro{mode: mode, rate: rate, total: max(1, durationMs*rate/1000), hp: [2]biquad{newBiquad(), newBiquad()}}
}

// Finished is true once the entry is over.
func (in *Intro) Finished() bool { return in.n >= in.total }

// Process shapes buf (interleaved stereo) in place.
func (in *Intro) Process(buf []float32) {
	for i := 0; i+1 < len(buf); i += ch {
		t := math.Min(1, float64(in.n)/float64(in.total))
		switch in.mode.ID {
		case "filter":
			if in.n%64 == 0 {
				cut := 2500 * math.Pow(20.0/2500.0, t) // high-pass 2.5 kHz → 20 Hz
				for c := range in.hp {
					in.hp[c].highPass(float64(in.rate), cut, 0.8)
				}
			}
			g := math.Sin(math.Min(1, t/0.4) * math.Pi / 2)
			for c := 0; c < ch; c++ {
				buf[i+c] = float32(in.hp[c].process(float64(buf[i+c])) * g)
			}
		case "echo":
			g := float32(math.Sin(math.Min(1, t/0.5) * math.Pi / 2))
			buf[i] *= g
			buf[i+1] *= g
		default:
			g := float32(math.Sin(t * math.Pi / 2))
			buf[i] *= g
			buf[i+1] *= g
		}
		in.n++
	}
}
