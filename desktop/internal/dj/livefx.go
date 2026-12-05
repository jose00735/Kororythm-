package dj

import "math"

// Live runs the effect pads on the playing audio (port of LiveFxEngine.kt): beat-synced echo,
// flanger, bitcrush, trance gate, a one-knob low/high-pass filter and beat repeat.
type Live struct {
	rate float64
	bpm  float64
	fx   LiveFx

	echoBuf []float32
	echoLen int
	echoPos int

	flLen   int
	flBuf   []float32
	flPos   int
	flPhase float64

	gatePhase float64
	gateGain  float32

	filt          [2]biquad
	filterApplied float64
	filterSet     bool

	repBuf    []float32
	repLen    int
	repFill   int
	repPos    int
	repActive float64

	hold      [2]float32
	holdCount int
}

// NewLive makes the pads (all off).
func NewLive(rate int) *Live {
	l := &Live{rate: float64(rate), bpm: 120, gateGain: 1}
	l.flLen = int(l.rate*0.012) + 2
	l.flBuf = make([]float32, l.flLen*ch)
	l.filt = [2]biquad{newBiquad(), newBiquad()}
	return l
}

// Update sets the pads and the song's tempo (0 = unknown, 120 is used).
func (l *Live) Update(fx LiveFx, bpm float64) {
	b := 120.0
	if bpm >= 40 && bpm <= 250 {
		b = bpm
	}
	if b != l.bpm || l.echoBuf == nil {
		l.bpm = b
		l.echoLen = max(1, int(60/l.bpm*0.75*l.rate))
		l.echoBuf = make([]float32, l.echoLen*ch)
		l.echoPos = 0
	}
	if !l.filterSet || fx.Filter != l.filterApplied {
		l.filterSet, l.filterApplied = true, fx.Filter
		k := math.Abs(fx.Filter)
		for c := range l.filt {
			if fx.Filter < 0 {
				l.filt[c].lowPass(l.rate, 20000*math.Pow(180.0/20000.0, k), 1)
			} else if fx.Filter > 0 {
				l.filt[c].highPass(l.rate, 20*math.Pow(4000.0/20.0, k), 1)
			}
		}
	}
	if fx.RepeatBeats != l.repActive {
		l.repActive = fx.RepeatBeats
		if l.repActive > 0 {
			l.repLen = max(64, int(60/l.bpm*l.repActive*l.rate))
			l.repBuf = make([]float32, l.repLen*ch)
			l.repFill, l.repPos = 0, 0
		}
	}
	if !fx.Echo && l.fx.Echo {
		clear(l.echoBuf)
	}
	l.fx = fx
}

// Active reports whether any pad is on.
func (l *Live) Active() bool { return l.fx.AnyOn() }

// Process runs the pads on interleaved stereo, in place.
func (l *Live) Process(buf []float32) {
	if !l.fx.AnyOn() {
		return
	}
	beat := 60 / l.bpm * l.rate
	for i := 0; i+1 < len(buf); i += ch {
		if l.repActive > 0 {
			if l.repFill < l.repLen {
				l.repBuf[l.repFill*ch], l.repBuf[l.repFill*ch+1] = buf[i], buf[i+1]
				l.repFill++
			} else {
				edge := float32(min(l.repPos, l.repLen-l.repPos, 64)) / 64 // tiny fades: no clicks at the loop point
				buf[i], buf[i+1] = l.repBuf[l.repPos*ch]*edge, l.repBuf[l.repPos*ch+1]*edge
				l.repPos = (l.repPos + 1) % l.repLen
			}
		}
		if l.fx.Filter != 0 {
			for c := 0; c < ch; c++ {
				buf[i+c] = float32(l.filt[c].process(float64(buf[i+c])))
			}
		}
		if l.fx.Flanger {
			l.flPhase += 0.25 / l.rate
			d := (0.001 + 0.0025*(1+math.Sin(2*math.Pi*l.flPhase))) * l.rate
			for c := 0; c < ch; c++ {
				rp := math.Mod(float64(l.flPos)-d+float64(l.flLen), float64(l.flLen))
				k := int(rp)
				fr := float32(rp - float64(k))
				a, b := l.flBuf[k*ch+c], l.flBuf[((k+1)%l.flLen)*ch+c]
				delayed := a + (b-a)*fr
				x := buf[i+c]
				l.flBuf[l.flPos*ch+c] = x + delayed*0.55
				buf[i+c] = (x + delayed) * 0.6
			}
			l.flPos = (l.flPos + 1) % l.flLen
		}
		if l.fx.Echo {
			for c := 0; c < ch; c++ {
				d := l.echoBuf[l.echoPos*ch+c]
				x := buf[i+c]
				l.echoBuf[l.echoPos*ch+c] = x + d*0.45
				buf[i+c] = x + d*0.5
			}
			l.echoPos = (l.echoPos + 1) % l.echoLen
		}
		if l.fx.Gate {
			l.gatePhase = math.Mod(l.gatePhase+1/(beat/4), 1) // 1/16 notes
			target := float32(0.05)
			if l.gatePhase < 0.5 {
				target = 1
			}
			l.gateGain += (target - l.gateGain) * 0.01
			buf[i] *= l.gateGain
			buf[i+1] *= l.gateGain
		}
		if l.fx.Bitcrush {
			if l.holdCount == 0 { // ~6-bit at a quarter of the rate
				for c := 0; c < ch; c++ {
					l.hold[c] = float32(math.Round(float64(buf[i+c])*31) / 31)
				}
			}
			l.holdCount = (l.holdCount + 1) % 4
			buf[i], buf[i+1] = l.hold[0], l.hold[1]
		}
		buf[i] = min(max(buf[i], -1), 1)
		buf[i+1] = min(max(buf[i+1], -1), 1)
	}
}

// Reset clears the delay lines.
func (l *Live) Reset() {
	clear(l.echoBuf)
	clear(l.flBuf)
	for c := range l.filt {
		l.filt[c].reset()
	}
	l.repFill, l.repPos = 0, 0
}
