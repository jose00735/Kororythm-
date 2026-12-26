// Package wmp12 reads the images Kororythm SkinLab took out of Windows Media
// Player 12 (on the user's own Windows 7), for the Media Player 12 layout.
//
// Kororythm ships none of Microsoft's images: the layout asks for them by the
// player's own resource names (4153, COMMAND_BAR_BG_PNG…) and this package finds
// them in the SkinLab folder, preferring SkinLab's upscaled copies on big screens.
package wmp12

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"image"
	"image/color"
	_ "image/jpeg"
	"image/png"
	"math"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
)

// Pack is one SkinLab output folder.
type Pack struct {
	Dir   string
	mu    sync.Mutex
	cache map[string][]byte
}

// Status says whether the images were found, for the layout's first-run note.
type Status struct {
	Found  bool     `json:"found"`
	Aero   bool     `json:"aero"` // the Windows 7 frame (SkinLab 0.1.8+)
	Dir    string   `json:"dir"`
	Looked []string `json:"looked,omitempty"`
}

// Candidates are the folders tried when none is set: SkinLab's default output
// folder, also inside a OneDrive-redirected Documents.
func Candidates(custom string) []string {
	var out []string
	if custom != "" {
		out = append(out, custom)
	}
	if own := Own(); own != "" {
		out = append(out, own)
	}
	if home, err := os.UserHomeDir(); err == nil {
		out = append(out,
			filepath.Join(home, "Documents", "Kororythm SkinLab"),
			filepath.Join(home, "OneDrive", "Documents", "Kororythm SkinLab"),
			filepath.Join(home, "Kororythm SkinLab"))
	}
	return out
}

// Valid reports whether dir holds SkinLab's extracted player images.
func Valid(dir string) bool {
	st, err := os.Stat(filepath.Join(dir, "extracted", "wmploc_DLL", "257"))
	return err == nil && st.IsDir()
}

// Find returns the first valid folder (or the folder the user picked: a picked
// folder may be the SkinLab folder itself or anything inside it).
func Find(custom string) (*Pack, Status) {
	looked := Candidates(custom)
	for _, d := range looked {
		for p := d; p != "" && p != filepath.Dir(p); p = filepath.Dir(p) {
			if Valid(p) {
				return &Pack{Dir: p, cache: map[string][]byte{}}, Status{Found: true, Dir: p, Aero: HasAero(p)}
			}
			if p != d { // only climb out of a folder the user picked
				break
			}
		}
	}
	if lab := onDisk(); lab != "" {
		own := Own()
		if err := Adopt(lab, own); err != nil {
			own = lab // no room for a copy: use it where it is
		}
		return &Pack{Dir: own, cache: map[string][]byte{}}, Status{Found: true, Dir: own, Aero: HasAero(own)}
	}
	return nil, Status{Looked: looked}
}

var nameOK = regexp.MustCompile(`^[A-Za-z0-9_][A-Za-z0-9_-]{0,63}$`)

// ErrMissing is returned for an image the folder doesn't have.
var ErrMissing = errors.New("not in the SkinLab folder")

// Sized returns a player image as PNG at exactly ratio × its original size (the
// screen's pixels per CSS pixel, e.g. 1.25 or 1.5): made from SkinLab's 4x
// Real-ESRGAN copy with a Lanczos filter, so the browser draws it 1:1 and it stays
// as sharp as the screen allows. Ratio 1 is the untouched original.
func (p *Pack) Sized(name string, ratio float64) ([]byte, error) {
	if ratio <= 1.01 || ratio > 4 {
		return p.Image(name, 1)
	}
	key := fmt.Sprintf("%s@r%.3f", name, ratio)
	p.mu.Lock()
	if b, ok := p.cache[key]; ok {
		p.mu.Unlock()
		return b, nil
	}
	p.mu.Unlock()
	orig, err := p.Image(name, 1)
	if err != nil {
		return nil, err
	}
	o, _, err := image.Decode(bytes.NewReader(orig))
	if err != nil {
		return nil, err
	}
	big, err := p.Image(name, 4)
	if err != nil {
		return orig, nil
	}
	src, _, err := image.Decode(bytes.NewReader(big))
	if err != nil {
		return orig, nil
	}
	w := int(math.Round(float64(o.Bounds().Dx()) * ratio))
	h := int(math.Round(float64(o.Bounds().Dy()) * ratio))
	var out image.Image = src
	if src.Bounds().Dx() != w || src.Bounds().Dy() != h {
		out = Resize(src, w, h)
	}
	var buf bytes.Buffer
	if err := png.Encode(&buf, out); err != nil {
		return nil, err
	}
	b := buf.Bytes()
	p.mu.Lock()
	p.cache[key] = b
	p.mu.Unlock()
	return b, nil
}

// Image returns a player image as PNG. scale 2 or 4 prefers SkinLab's upscaled
// copy (Real-ESRGAN) and falls back to the original.
func (p *Pack) Image(name string, scale int) ([]byte, error) {
	if !nameOK.MatchString(name) {
		return nil, ErrMissing
	}
	key := name + "@" + string(rune('0'+scale))
	p.mu.Lock()
	if b, ok := p.cache[key]; ok {
		p.mu.Unlock()
		return b, nil
	}
	p.mu.Unlock()
	b, err := p.load(name, scale)
	if err == nil {
		p.mu.Lock()
		p.cache[key] = b
		p.mu.Unlock()
	}
	return b, err
}

func (p *Pack) load(name string, scale int) ([]byte, error) {
	var tries []string
	// The Windows 7 window frame (caption buttons, glass texture) from aero.msstyles.
	if strings.Contains(name, "-") {
		tries = append(tries, filepath.Join(p.Dir, "extracted", "aero", name+".png"))
	}
	for _, kind := range []string{"257", "BITMAP", "JPGTYPE"} {
		if scale == 4 || scale == 2 {
			for _, s := range []string{map[int]string{2: "2x", 4: "4x"}[scale], "4x", "2x"} {
				tries = append(tries, filepath.Join(p.Dir, "upscaled", s, "wmploc_DLL", kind, name+".png"))
			}
		}
		tries = append(tries, filepath.Join(p.Dir, "extracted", "wmploc_DLL", kind, name+".png"))
	}
	for _, f := range tries {
		if b, err := os.ReadFile(f); err == nil {
			return b, nil
		}
	}
	// Bitmaps SkinLab kept as raw DIBs (the button maps): decode them here.
	for _, kind := range []string{"BITMAP", "257"} {
		if b, err := os.ReadFile(filepath.Join(p.Dir, "extracted", "wmploc_DLL", kind, name+".dib")); err == nil {
			img, err := DecodeDIB(b)
			if err != nil {
				return nil, err
			}
			var buf bytes.Buffer
			if err := png.Encode(&buf, img); err != nil {
				return nil, err
			}
			return buf.Bytes(), nil
		}
	}
	return nil, ErrMissing
}

// DecodeDIB reads a bitmap resource (a BITMAPINFOHEADER and pixels, no file
// header): 1, 4, 8, 16, 24 and 32 bits per pixel, bottom-up or top-down.
func DecodeDIB(b []byte) (image.Image, error) {
	if len(b) < 40 {
		return nil, errors.New("bitmap too short")
	}
	le := binary.LittleEndian
	hdr := int(le.Uint32(b[0:]))
	if hdr < 40 || hdr > len(b) {
		return nil, errors.New("unknown bitmap header")
	}
	w := int(int32(le.Uint32(b[4:])))
	h := int(int32(le.Uint32(b[8:])))
	bpp := int(le.Uint16(b[14:]))
	comp := le.Uint32(b[16:])
	used := int(le.Uint32(b[32:]))
	topDown := h < 0
	if topDown {
		h = -h
	}
	if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
		return nil, errors.New("bad bitmap size")
	}
	off := hdr
	masks := [3]uint32{0xff0000, 0xff00, 0xff}
	if comp == 3 && hdr == 40 { // BI_BITFIELDS: three masks after the header
		if len(b) < off+12 {
			return nil, errors.New("bitmap too short")
		}
		masks = [3]uint32{le.Uint32(b[off:]), le.Uint32(b[off+4:]), le.Uint32(b[off+8:])}
		off += 12
	} else if comp != 0 && comp != 3 && comp != 1 && comp != 2 {
		return nil, errors.New("this bitmap compression isn't supported")
	}
	var pal []color.NRGBA
	if bpp <= 8 {
		n := used
		if n == 0 {
			n = 1 << bpp
		}
		for i := 0; i < n && off+4 <= len(b); i++ {
			pal = append(pal, color.NRGBA{b[off+2], b[off+1], b[off], 255})
			off += 4
		}
	}
	if comp == 1 || comp == 2 { // run-length encoded 8- or 4-bit
		return decodeRLE(b[off:], w, h, comp == 2, pal, topDown), nil
	}
	stride := ((w*bpp + 31) / 32) * 4
	if len(b) < off+stride*h {
		return nil, errors.New("bitmap too short")
	}
	img := image.NewNRGBA(image.Rect(0, 0, w, h))
	shift := func(m uint32) (uint, uint32) {
		if m == 0 {
			return 0, 0
		}
		s := uint(0)
		for m&1 == 0 {
			m >>= 1
			s++
		}
		return s, m
	}
	anyAlpha := false
	for y := 0; y < h; y++ {
		row := b[off+stride*y:]
		dy := h - 1 - y
		if topDown {
			dy = y
		}
		for x := 0; x < w; x++ {
			var c color.NRGBA
			switch bpp {
			case 1, 4, 8:
				bit := x * bpp
				v := int(row[bit/8]>>(8-bpp-bit%8)) & (1<<bpp - 1)
				if v < len(pal) {
					c = pal[v]
				}
			case 16:
				v := uint32(le.Uint16(row[x*2:]))
				if comp != 3 {
					masks = [3]uint32{0x7c00, 0x3e0, 0x1f}
				}
				var ch [3]uint8
				for i, m := range masks {
					s, mm := shift(m)
					if mm != 0 {
						ch[i] = uint8((v >> s & mm) * 255 / mm)
					}
				}
				c = color.NRGBA{ch[0], ch[1], ch[2], 255}
			case 24:
				c = color.NRGBA{row[x*3+2], row[x*3+1], row[x*3], 255}
			case 32:
				c = color.NRGBA{row[x*4+2], row[x*4+1], row[x*4], row[x*4+3]}
				if c.A != 0 {
					anyAlpha = true
				}
			default:
				return nil, errors.New("unsupported bitmap depth")
			}
			img.SetNRGBA(x, dy, c)
		}
	}
	if bpp == 32 && !anyAlpha { // an unused alpha byte: opaque
		for i := 3; i < len(img.Pix); i += 4 {
			img.Pix[i] = 255
		}
	}
	return img, nil
}

// Clean is a folder path from the user, without quotes.
func Clean(s string) string { return strings.Trim(strings.TrimSpace(s), `"`) }

// decodeRLE expands BI_RLE8 / BI_RLE4 pixels (how the player's button maps are stored).
func decodeRLE(d []byte, w, h int, four bool, pal []color.NRGBA, topDown bool) image.Image {
	img := image.NewNRGBA(image.Rect(0, 0, w, h))
	x, y := 0, 0
	put := func(v int) {
		if x < w && y < h && v < len(pal) {
			dy := h - 1 - y
			if topDown {
				dy = y
			}
			img.SetNRGBA(x, dy, pal[v])
		}
		x++
	}
	for i := 0; i+1 < len(d); {
		n, v := int(d[i]), int(d[i+1])
		i += 2
		if n > 0 { // a run of n pixels
			for k := 0; k < n; k++ {
				if four {
					if k%2 == 0 {
						put(v >> 4)
					} else {
						put(v & 15)
					}
				} else {
					put(v)
				}
			}
			continue
		}
		switch v {
		case 0: // end of line
			x, y = 0, y+1
		case 1: // end of bitmap
			return img
		case 2: // move
			if i+1 < len(d) {
				x += int(d[i])
				y += int(d[i+1])
				i += 2
			}
		default: // v literal pixels, padded to a word
			if four {
				for k := 0; k < v && i+k/2 < len(d); k++ {
					b := int(d[i+k/2])
					if k%2 == 0 {
						put(b >> 4)
					} else {
						put(b & 15)
					}
				}
				i += ((v+1)/2 + 1) &^ 1
			} else {
				for k := 0; k < v && i+k < len(d); k++ {
					put(int(d[i+k]))
				}
				i += (v + 1) &^ 1
			}
		}
	}
	return img
}

// HasAero reports whether SkinLab also took the Windows 7 window frame.
func HasAero(dir string) bool {
	_, err := os.Stat(filepath.Join(dir, "extracted", "aero", "aero.json"))
	return err == nil
}

// AeroJSON is SkinLab's description of the frame parts and the user's glass colour.
func (p *Pack) AeroJSON() ([]byte, error) {
	return os.ReadFile(filepath.Join(p.Dir, "extracted", "aero", "aero.json"))
}
