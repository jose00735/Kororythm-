package app

import (
	"bytes"
	"image"
	"image/color"
	"image/jpeg"
	"testing"
)

func jpegOf(w, h int) []byte {
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			img.Set(x, y, color.RGBA{uint8(x), uint8(y), 90, 255})
		}
	}
	var b bytes.Buffer
	_ = jpeg.Encode(&b, img, nil)
	return b.Bytes()
}

func TestThumbIsSmallAndCached(t *testing.T) {
	big := jpegOf(1200, 800)
	calls := 0
	art := func(id string) ([]byte, string, bool) { calls++; return big, "image/jpeg", true }
	c := newThumbCache()
	b, mime, ok := c.Thumb("x", 150, art) // rounds up to 192
	if !ok || mime != "image/jpeg" {
		t.Fatal("no thumbnail")
	}
	cfg, _, err := image.DecodeConfig(bytes.NewReader(b))
	if err != nil || cfg.Width != 192 || cfg.Height != 128 {
		t.Fatalf("thumbnail is %dx%d (%v), want 192x128", cfg.Width, cfg.Height, err)
	}
	if len(b) >= len(big) {
		t.Fatalf("thumbnail %d bytes, no smaller than the cover's %d", len(b), len(big))
	}
	c.Thumb("x", 190, art)
	if calls != 1 {
		t.Fatalf("cover read %d times, want the second ask served from the cache", calls)
	}
	small := jpegOf(80, 80)
	b, _, _ = c.Thumb("y", 150, func(string) ([]byte, string, bool) { return small, "image/jpeg", true })
	if !bytes.Equal(b, small) {
		t.Fatal("a cover already smaller than asked should come back as it is")
	}
}

func TestThumbCacheStaysBounded(t *testing.T) {
	c := newThumbCache()
	chunk := make([]byte, 1<<20)
	for i := 0; i < 100; i++ {
		c.put(string(rune('a'+i%26))+string(rune('A'+i/26)), chunk)
	}
	if c.bytes > thumbCacheMax {
		t.Fatalf("cache holds %d bytes, over its %d limit", c.bytes, thumbCacheMax)
	}
}
