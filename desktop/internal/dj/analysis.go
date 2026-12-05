package dj

import "math"

// iir is a direct-form biquad with given coefficients (b0 b1 b2, a1 a2).
type iir struct{ b0, b1, b2, a1, a2, z1, z2 float64 }

func (q *iir) process(x float64) float64 {
	y := q.b0*x + q.z1
	q.z1 = q.b1*x - q.a1*y + q.z2
	q.z2 = q.b2*x - q.a2*y
	return y
}

// Analyzer measures a song's loudness and tempo (port of Analysis.kt).
//   - Loudness: EBU R128 integrated loudness (K-weighting, 400 ms blocks, −70 LUFS absolute and
//     −10 LU relative gates). Gain = −18 LUFS (ReplayGain 2 reference) minus the measured value.
//   - Tempo: onset-strength envelope + autocorrelation, best peak between 70 and 180 BPM.
type Analyzer struct {
	rate     int
	channels int
	pre, rlb []iir
	hop      int
	sub      []float64
	subCount int
	subPow   []float64

	envHop     int
	envAcc     float64
	envCount   int
	envelope   []float64
	low1, low2 iir
	full       float64
	envFull    []float64
}

// NewAnalyzer makes an analyzer for interleaved audio.
func NewAnalyzer(rate, channels int) *Analyzer {
	a := &Analyzer{rate: rate, channels: channels, pre: make([]iir, channels), rlb: make([]iir, channels), sub: make([]float64, channels)}
	fs := float64(rate)
	{ // K-weighting stage 1: shelving filter
		f0, g, q := 1681.974450955533, 3.999843853973347, 0.7071752369554196
		k := math.Tan(math.Pi * f0 / fs)
		vh := math.Pow(10, g/20)
		vb := math.Pow(vh, 0.4996667741545416)
		a0 := 1 + k/q + k*k
		for c := range a.pre {
			a.pre[c] = iir{b0: (vh + vb*k/q + k*k) / a0, b1: 2 * (k*k - vh) / a0, b2: (vh - vb*k/q + k*k) / a0, a1: 2 * (k*k - 1) / a0, a2: (1 - k/q + k*k) / a0}
		}
	}
	{ // stage 2: RLB high-pass
		f0, q := 38.13547087602444, 0.5003270373238773
		k := math.Tan(math.Pi * f0 / fs)
		a0 := 1 + k/q + k*k
		for c := range a.rlb {
			a.rlb[c] = iir{b0: 1, b1: -2, b2: 1, a1: 2 * (k*k - 1) / a0, a2: (1 - k/q + k*k) / a0}
		}
	}
	a.hop = int(0.1 * fs)
	a.envHop = max(1, rate/86)
	w := 2 * math.Pi * 200 / fs
	alpha, c := math.Sin(w)/(2*0.707), math.Cos(w)
	a0 := 1 + alpha
	lp := iir{b0: (1 - c) / 2 / a0, b1: (1 - c) / a0, b2: (1 - c) / 2 / a0, a1: -2 * c / a0, a2: (1 - alpha) / a0}
	a.low1, a.low2 = lp, lp
	return a
}

// Feed adds interleaved samples (−1..1).
func (a *Analyzer) Feed(buf []float32) {
	chn := a.channels
	for i := 0; i+chn <= len(buf); i += chn {
		mono := 0.0
		for c := 0; c < chn; c++ {
			x := float64(buf[i+c])
			mono += x
			y := a.rlb[c].process(a.pre[c].process(x))
			a.sub[c] += y * y
		}
		a.subCount++
		if a.subCount == a.hop {
			s := 0.0
			for c := range a.sub {
				s += a.sub[c]
				a.sub[c] = 0
			}
			a.subPow = append(a.subPow, s/float64(a.hop))
			a.subCount = 0
		}
		mono /= float64(chn)
		low := a.low2.process(a.low1.process(mono))
		a.envAcc += low * low
		a.full += mono * mono
		a.envCount++
		if a.envCount == a.envHop {
			a.envelope = append(a.envelope, math.Sqrt(a.envAcc/float64(a.envHop)))
			a.envFull = append(a.envFull, math.Sqrt(a.full/float64(a.envHop)))
			a.envAcc, a.full, a.envCount = 0, 0, 0
		}
	}
}

func lufs(p float64) float64 { return -0.691 + 10*math.Log10(p) }

// LoudnessLUFS is the integrated loudness; ok is false for (nearly) silent audio.
func (a *Analyzer) LoudnessLUFS() (float64, bool) {
	if len(a.subPow) < 4 {
		return 0, false
	}
	var abs []float64
	for k := 0; k+3 < len(a.subPow); k++ {
		b := (a.subPow[k] + a.subPow[k+1] + a.subPow[k+2] + a.subPow[k+3]) / 4
		if b > 0 && lufs(b) > -70 {
			abs = append(abs, b)
		}
	}
	if len(abs) == 0 {
		return 0, false
	}
	rel := lufs(mean(abs)) - 10
	var gated []float64
	for _, b := range abs {
		if lufs(b) > rel {
			gated = append(gated, b)
		}
	}
	return lufs(mean(gated)), true
}

// GainDb is a ReplayGain-2-style gain towards −18 LUFS.
func (a *Analyzer) GainDb() (float64, bool) {
	l, ok := a.LoudnessLUFS()
	return -18 - l, ok
}

func mean(v []float64) float64 {
	if len(v) == 0 {
		return 0
	}
	s := 0.0
	for _, x := range v {
		s += x
	}
	return s / float64(len(v))
}

// BPM estimates the tempo; ok is false when there is no clear beat.
func (a *Analyzer) BPM() (float64, bool) {
	env := a.envelope
	if mean(env) <= 1e-4 {
		env = a.envFull
	}
	if len(env) < 86*6 {
		return 0, false
	}
	rate := float64(a.rate) / float64(a.envHop)
	onset := make([]float64, len(env))
	for k := 1; k < len(env); k++ {
		onset[k] = math.Max(0, math.Log(1e-6+env[k])-math.Log(1e-6+env[k-1]))
	}
	m := mean(onset)
	for k := range onset {
		onset[k] -= m
	}
	minLag := int(rate * 60 / 180)
	maxLag := int(rate*60/70) + 1
	scores := make([]float64, maxLag+2)
	best, bestLag := -1.0, 0
	for lag := minLag; lag <= maxLag && lag < len(onset); lag++ {
		s := 0.0
		for k := lag; k < len(onset); k++ {
			s += onset[k] * onset[k-lag]
		}
		s /= float64(len(onset) - lag)
		bpm := 60 * rate / float64(lag)
		w := math.Exp(-0.5 * math.Pow(math.Log(bpm/120)/0.6, 2)) // gentle preference for ~120 BPM
		scores[lag] = s
		if v := s * (0.6 + 0.4*w); v > best {
			best, bestLag = v, lag
		}
	}
	if bestLag == 0 || best <= 0 {
		return 0, false
	}
	at := func(i int) float64 {
		if i < 0 || i >= len(scores) {
			return scores[bestLag]
		}
		return scores[i]
	}
	y0, y1, y2 := at(bestLag-1), scores[bestLag], at(bestLag+1)
	shift := 0.0
	if d := y0 - 2*y1 + y2; d != 0 {
		shift = math.Max(-0.5, math.Min(0.5, 0.5*(y0-y2)/d))
	}
	bpm := 60 * rate / (float64(bestLag) + shift)
	for bpm < 70 {
		bpm *= 2
	}
	for bpm > 180 {
		bpm /= 2
	}
	return math.Round(bpm*10) / 10, true
}
