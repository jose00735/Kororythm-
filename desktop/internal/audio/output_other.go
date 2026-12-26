//go:build !windows && !linux

package audio

// OpenOutput starts a silent real-time clock that drives e.
func OpenOutput(e *Engine) (Output, error) { return openClock(e), nil }
