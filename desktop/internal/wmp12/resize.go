package wmp12

import (
	"image"
	"image/draw"
	"math"
)

// Resize scales img to w×h with a Lanczos-3 filter, in premultiplied alpha so
// see-through edges don't turn dark. Used to give the window each picture at
// exactly the screen's pixel size: the browser then draws it 1:1, with no blur.
func Resize(src image.Image, w, h int) *image.NRGBA {
	b := src.Bounds()
	rgba := image.NewRGBA(image.Rect(0, 0, b.Dx(), b.Dy())) // premultiplied
	draw.Draw(rgba, rgba.Bounds(), src, b.Min, draw.Src)
	tmp := pass(rgba.Pix, b.Dx(), b.Dy(), w, true) // horizontal
	out := pass(tmp, w, b.Dy(), h, false)          // vertical
	dst := image.NewNRGBA(image.Rect(0, 0, w, h))
	for i := 0; i < len(out); i += 4 {
		a := out[i+3]
		if a > 0 {
			for c := 0; c < 3; c++ {
				dst.Pix[i+c] = clamp(out[i+c] * 255 / a)
			}
		}
		dst.Pix[i+3] = clamp(a)
	}
	return dst
}

func lanczos(x float64) float64 {
	const a = 3
	if x == 0 {
		return 1
	}
	if x <= -a || x >= a {
		return 0
	}
	px := math.Pi * x
	return a * math.Sin(px) * math.Sin(px/a) / (px * px)
}

// pass resamples one direction. in is premultiplied RGBA bytes (first call) or
// floats-as-bytes is avoided by keeping a float buffer between passes.
func pass(in any, sw, sh, dn int, horizontal bool) []float64 {
	get := func(i int) float64 {
		switch v := in.(type) {
		case []uint8:
			return float64(v[i])
		case []float64:
			return v[i]
		}
		return 0
	}
	sn := sw
	other := sh
	if !horizontal {
		sn, other = sh, sw
	}
	scale := float64(dn) / float64(sn)
	support := 3.0
	if scale < 1 {
		support /= scale
	}
	var out []float64
	if horizontal {
		out = make([]float64, dn*sh*4)
	} else {
		out = make([]float64, sw*dn*4)
	}
	for d := 0; d < dn; d++ {
		centre := (float64(d)+0.5)/scale - 0.5
		lo, hi := int(math.Floor(centre-support)), int(math.Ceil(centre+support))
		var ws []float64
		var idx []int
		sum := 0.0
		for s := lo; s <= hi; s++ {
			x := (float64(s) - centre)
			if scale < 1 {
				x *= scale
			}
			wgt := lanczos(x)
			if wgt == 0 {
				continue
			}
			ss := min(max(s, 0), sn-1)
			ws, idx = append(ws, wgt), append(idx, ss)
			sum += wgt
		}
		for o := 0; o < other; o++ {
			var acc [4]float64
			for k, s := range idx {
				var p int
				if horizontal {
					p = (o*sw + s) * 4
				} else {
					p = (s*sw + o) * 4
				}
				for c := 0; c < 4; c++ {
					acc[c] += get(p+c) * ws[k]
				}
			}
			var q int
			if horizontal {
				q = (o*dn + d) * 4
			} else {
				q = (d*sw + o) * 4
			}
			for c := 0; c < 4; c++ {
				out[q+c] = acc[c] / sum
			}
		}
	}
	return out
}

func clamp(v float64) uint8 {
	if v <= 0 {
		return 0
	}
	if v >= 255 {
		return 255
	}
	return uint8(v + 0.5)
}
