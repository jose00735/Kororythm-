package app

import (
	"bytes"
	"container/list"
	"fmt"
	"image"
	"image/jpeg"
	_ "image/png" // covers can be PNG
	"sync"

	"github.com/jose00735/kororythm/desktop/internal/wmp12"
)

// Covers embedded in songs are often 1500–3000 px. Drawn at full size in the album
// grid, each one cost the window up to 36 MB once decoded, and a few hundred of
// them filled gigabytes. Lists and grids ask for a small copy instead (?s=...),
// made once and kept in a small, bounded cache.

// thumbSizes are the sizes made; a request is rounded up to the next one so the
// cache holds few variants of each cover.
var thumbSizes = []int{96, 192, 384, 768}

const thumbCacheMax = 48 << 20 // bytes of JPEG kept in memory

func thumbSize(want int) int {
	for _, s := range thumbSizes {
		if want <= s {
			return s
		}
	}
	return thumbSizes[len(thumbSizes)-1]
}

type thumbEntry struct {
	key string
	b   []byte
}

// thumbCache is a least-recently-used cache of resized covers, bounded in bytes.
// Making a thumbnail needs the full picture decoded, so at most two are made at a
// time: a grid of hundreds of covers then never decodes hundreds at once.
type thumbCache struct {
	mu    sync.Mutex
	ll    *list.List
	m     map[string]*list.Element
	bytes int
	work  chan struct{}
}

func newThumbCache() *thumbCache {
	return &thumbCache{ll: list.New(), m: map[string]*list.Element{}, work: make(chan struct{}, 2)}
}

func (c *thumbCache) get(key string) ([]byte, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if e, ok := c.m[key]; ok {
		c.ll.MoveToFront(e)
		return e.Value.(*thumbEntry).b, true
	}
	return nil, false
}

func (c *thumbCache) put(key string, b []byte) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if e, ok := c.m[key]; ok {
		c.bytes -= len(e.Value.(*thumbEntry).b)
		e.Value.(*thumbEntry).b = b
		c.bytes += len(b)
		c.ll.MoveToFront(e)
	} else {
		c.m[key] = c.ll.PushFront(&thumbEntry{key, b})
		c.bytes += len(b)
	}
	for c.bytes > thumbCacheMax && c.ll.Len() > 1 {
		e := c.ll.Back()
		t := e.Value.(*thumbEntry)
		c.ll.Remove(e)
		delete(c.m, t.key)
		c.bytes -= len(t.b)
	}
}

// Thumb returns the cover of song id at most size px on its longer side, as JPEG.
// A cover already that small is returned as it is.
func (c *thumbCache) Thumb(id string, size int, art func(string) ([]byte, string, bool)) ([]byte, string, bool) {
	size = thumbSize(size)
	key := fmt.Sprintf("%s@%d", id, size)
	if b, ok := c.get(key); ok {
		return b, "image/jpeg", true
	}
	c.work <- struct{}{}
	defer func() { <-c.work }()
	if b, ok := c.get(key); ok { // made while we waited
		return b, "image/jpeg", true
	}
	orig, mime, ok := art(id)
	if !ok {
		return nil, "", false
	}
	cfg, _, err := image.DecodeConfig(bytes.NewReader(orig))
	if err != nil || (cfg.Width <= size && cfg.Height <= size) {
		return orig, mime, true
	}
	src, _, err := image.Decode(bytes.NewReader(orig))
	if err != nil {
		return orig, mime, true
	}
	w, h := size, size
	if cfg.Width > cfg.Height {
		h = max(1, cfg.Height*size/cfg.Width)
	} else if cfg.Height > cfg.Width {
		w = max(1, cfg.Width*size/cfg.Height)
	}
	var buf bytes.Buffer
	if err := jpeg.Encode(&buf, wmp12.Resize(src, w, h), &jpeg.Options{Quality: 88}); err != nil {
		return orig, mime, true
	}
	b := buf.Bytes()
	c.put(key, b)
	return b, "image/jpeg", true
}
