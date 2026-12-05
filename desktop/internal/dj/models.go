// Package dj is the DJ module, ported from the Android app (app/.../dj): transitions between
// songs, live effect pads, tempo with key lock, and track analysis (BPM and loudness).
package dj

import "strings"

// Transition is how Next (or the end of a song) moves to the following one.
type Transition struct {
	ID        string `json:"id"`
	Label     string `json:"label"`
	DefaultMs int    `json:"defaultMs"`
	// Overlap: the next song starts right away and mixes in; otherwise it drops after the effect.
	Overlap bool `json:"overlap"`
	// HistoryMs: already-played audio the effect needs (rewind and scratch play it backwards).
	HistoryMs int `json:"historyMs,omitempty"`
}

var (
	Cut         = Transition{"cut", "CUT", 0, false, 0}
	Crossfade   = Transition{"crossfade", "CROSSFADE", 4000, true, 0}
	EchoOut     = Transition{"echo", "ECHO OUT", 3000, true, 0}
	FilterSweep = Transition{"filter", "FILTER SWEEP", 4000, true, 0}
	VinylBrake  = Transition{"brake", "VINYL BRAKE", 1000, false, 0}
	Rewind      = Transition{"rewind", "REWIND", 1200, false, 3400}
	Scratch     = Transition{"scratch", "SCRATCH", 800, false, 1500}
)

// Transitions lists them in the order the DJ window shows them.
var Transitions = []Transition{Cut, Crossfade, EchoOut, FilterSweep, VinylBrake, Rewind, Scratch}

// ByID finds a transition (Crossfade if unknown).
func ByID(id string) Transition {
	for _, t := range Transitions {
		if strings.EqualFold(t.ID, id) {
			return t
		}
	}
	return Crossfade
}

// Settings are the DJ deck settings.
type Settings struct {
	Transition string `json:"transition"`
	DurationMs int    `json:"durationMs"`
	// AutoMix: mix into the next song by itself near the end of each one.
	AutoMix bool `json:"autoMix"`
	// Tempo: playback speed 0.92..1.08 (±8 %, like a turntable pitch fader).
	Tempo float64 `json:"tempo"`
	// KeyLock keeps the key when the tempo changes (time-stretch).
	KeyLock bool `json:"keyLock"`
	// Leveling turns loud songs down to match quieter ones (from the loudness analysis).
	Leveling bool `json:"leveling"`
}

// DefaultSettings: crossfade off by default on Windows (gapless) until switched on.
func DefaultSettings() Settings {
	return Settings{Transition: "crossfade", DurationMs: 4000, AutoMix: false, Tempo: 1, KeyLock: true}
}

// Clamp keeps settings in range.
func (s Settings) Clamp() Settings {
	t := ByID(s.Transition)
	s.Transition = t.ID
	if s.DurationMs <= 0 {
		s.DurationMs = t.DefaultMs
	}
	s.DurationMs = min(max(s.DurationMs, 300), 10000)
	if s.Tempo == 0 {
		s.Tempo = 1
	}
	s.Tempo = min(max(s.Tempo, 0.92), 1.08)
	return s
}

// LiveFx are the effect pads on the deck.
type LiveFx struct {
	Echo     bool `json:"echo"`
	Flanger  bool `json:"flanger"`
	Bitcrush bool `json:"bitcrush"`
	Gate     bool `json:"gate"`
	// Filter: -1 low-pass fully closed .. 0 off .. +1 high-pass fully open.
	Filter float64 `json:"filter"`
	// RepeatBeats: beat repeat length in beats (0 off, 0.5 or 0.25).
	RepeatBeats float64 `json:"repeatBeats"`
}

// AnyOn reports whether any pad is on.
func (f LiveFx) AnyOn() bool {
	return f.Echo || f.Flanger || f.Bitcrush || f.Gate || f.Filter != 0 || f.RepeatBeats > 0
}
