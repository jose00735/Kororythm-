package audio

import (
	"sync/atomic"
	"time"
)

// clockOutput pulls from the engine in real time without a sound device, for tests
// and for systems without one of the supported ones: positions and the visualizer move.
type clockOutput struct{ stop atomic.Bool }

func openClock(e *Engine) Output {
	o := &clockOutput{}
	go func() {
		const tick = 20 * time.Millisecond
		buf := make([]float32, OutRate*2*int(tick/time.Millisecond)/1000)
		t := time.NewTicker(tick)
		defer t.Stop()
		for range t.C {
			if o.stop.Load() {
				return
			}
			e.Read(buf)
		}
	}()
	return o
}

func (o *clockOutput) Close() error { o.stop.Store(true); return nil }
