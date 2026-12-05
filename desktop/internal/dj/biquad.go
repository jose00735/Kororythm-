package dj

import "math"

// biquad is a plain RBJ low-/high-pass on doubles, one channel.
type biquad struct{ b0, b1, b2, a1, a2, z1, z2 float64 }

func newBiquad() biquad { return biquad{b0: 1} }

func (q *biquad) lowPass(fs, f, Q float64) {
	w := 2 * math.Pi * f / fs
	alpha, c := math.Sin(w)/(2*Q), math.Cos(w)
	a0 := 1 + alpha
	q.b0 = (1 - c) / 2 / a0
	q.b1 = (1 - c) / a0
	q.b2 = q.b0
	q.a1 = -2 * c / a0
	q.a2 = (1 - alpha) / a0
}

func (q *biquad) highPass(fs, f, Q float64) {
	w := 2 * math.Pi * f / fs
	alpha, c := math.Sin(w)/(2*Q), math.Cos(w)
	a0 := 1 + alpha
	q.b0 = (1 + c) / 2 / a0
	q.b1 = -(1 + c) / a0
	q.b2 = q.b0
	q.a1 = -2 * c / a0
	q.a2 = (1 - alpha) / a0
}

func (q *biquad) process(x float64) float64 {
	y := q.b0*x + q.z1
	q.z1 = q.b1*x - q.a1*y + q.z2
	q.z2 = q.b2*x - q.a2*y
	return y
}

func (q *biquad) reset() { q.z1, q.z2 = 0, 0 }
