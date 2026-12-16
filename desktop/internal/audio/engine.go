package audio

import (
	"errors"
	"io"
	"math"
	"sync"

	"github.com/jose00735/kororythm/desktop/internal/dj"
	"github.com/jose00735/kororythm/desktop/internal/dsp"
)

// OutRate is the rate the engine renders at. Songs at other rates are resampled.
const OutRate = 44100

// source is one open song being read at the engine's output rate, in stereo.
type source struct {
	id     string
	dec    Decoder
	rs     *resampler
	tmp    []float32
	stereo []float32
	eof    bool
	outPos int64   // output frames produced since the start of the song
	outLen int64   // song length in output frames (0 if unknown)
	gain   float32 // volume levelling (1 = untouched)
	bpm    float64
}

func newSource(id, path string) (*source, error) {
	d, err := Open(path)
	if err != nil {
		return nil, err
	}
	s := &source{id: id, dec: d, rs: newResampler(d.SampleRate(), OutRate), gain: 1}
	if fr := d.Frames(); fr > 0 {
		s.outLen = fr * OutRate / int64(d.SampleRate())
	}
	return s, nil
}

func (s *source) close() { s.dec.Close() }

// toStereo converts n frames of decoder output into stereo.
func (s *source) toStereo(n int) []float32 {
	ch := s.dec.Channels()
	if cap(s.stereo) < n*2 {
		s.stereo = make([]float32, n*2)
	}
	st := s.stereo[:n*2]
	for i := 0; i < n; i++ {
		switch ch {
		case 1:
			st[2*i], st[2*i+1] = s.tmp[i], s.tmp[i]
		default:
			st[2*i], st[2*i+1] = s.tmp[i*ch], s.tmp[i*ch+1]
		}
	}
	return st
}

// read fills dst (stereo) and returns frames written; done is true at the end.
func (s *source) read(dst []float32) (int, bool) {
	want := len(dst) / 2
	got := 0
	ch := s.dec.Channels()
	for got < want {
		if s.rs.passthrough() {
			if s.eof {
				break
			}
			need := want - got
			if cap(s.tmp) < need*ch {
				s.tmp = make([]float32, need*ch)
			}
			n, err := s.dec.Read(s.tmp[:need*ch])
			copy(dst[got*2:], s.toStereo(n))
			got += n
			if err != nil {
				s.eof = true
			}
			continue
		}
		if s.rs.available() == 0 {
			if s.eof {
				break
			}
			const chunk = 2048
			if cap(s.tmp) < chunk*ch {
				s.tmp = make([]float32, chunk*ch)
			}
			n, err := s.dec.Read(s.tmp[:chunk*ch])
			s.rs.push(s.toStereo(n))
			if err != nil {
				s.eof = true
				// Flush the kernel's tail with silence.
				s.rs.push(make([]float32, 2*s.rs.taps*2))
			}
			continue
		}
		got += s.rs.pull(dst[got*2 : want*2])
	}
	s.outPos += int64(got)
	return got, got < want
}

// Event is something the engine reports to the player.
type Event struct {
	Kind string // "start", "ended", "error"
	ID   string
	Err  error
}

// NextFunc gives the engine the song after the current one, for gapless
// playback. ok is false when the queue ends.
type NextFunc func() (id, path string, ok bool)

// Engine mixes the current song (and the next one, during a crossfade), applies
// the equalizer and volume, and feeds the output device.
type Engine struct {
	mu         sync.Mutex
	cur, next  *source
	playing    bool
	volume     float64
	eq         *dsp.Equalizer
	spec       *dsp.Spectrum
	nextFn     NextFunc
	events     chan Event
	mixBuf     []float32
	preloading bool
	gen        uint64 // bumped whenever the current song changes, so a late preload is not mistaken for the next song

	// DJ deck (see internal/dj): transitions, tempo, effect pads, levelling.
	djs               dj.Settings
	info              InfoFunc
	tempo             *dj.Tempo
	live              *dj.Live
	liveFx            dj.LiveFx
	ghost             *source   // the outgoing song during a transition
	outro             *dj.Outro // its effect
	intro             *dj.Intro // the incoming song's entry
	hold              bool      // drop transitions: the new song waits for the effect to end
	history           []float32 // the last few seconds heard (rewind and scratch play them back)
	ghostBuf, deckBuf []float32
	trans             string // transition running now ("" when none)
}

// InfoFunc gives a song's analysis: tempo (0 unknown) and levelling gain in dB (ok false = unknown).
type InfoFunc func(id string) (bpm, gainDb float64, ok bool)

const historyFrames = 4 * OutRate

// NewEngine makes an idle engine. Events arrive on Events().
func NewEngine() *Engine {
	return &Engine{
		volume: 0.8,
		eq:     dsp.NewEqualizer(OutRate, 2),
		spec:   dsp.NewSpectrum(OutRate),
		events: make(chan Event, 32),
		djs:    dj.DefaultSettings(),
		tempo:  dj.NewTempo(OutRate),
		live:   dj.NewLive(OutRate),
	}
}

// Events delivers track starts, ends and errors.
func (e *Engine) Events() <-chan Event { return e.events }

func (e *Engine) emit(ev Event) {
	select {
	case e.events <- ev:
	default:
	}
}

// SetNextFunc sets how the engine finds the following song.
func (e *Engine) SetNextFunc(f NextFunc) {
	e.mu.Lock()
	e.nextFn = f
	e.mu.Unlock()
}

// SetInfo sets where the engine finds songs' tempo and loudness.
func (e *Engine) SetInfo(f InfoFunc) { e.mu.Lock(); e.info = f; e.mu.Unlock() }

// open makes a source and applies its analysis (tempo, levelling gain).
func (e *Engine) open(id, path string) (*source, error) {
	s, err := newSource(id, path)
	if err != nil {
		return nil, err
	}
	e.mu.Lock()
	info, level := e.info, e.djs.Leveling
	e.mu.Unlock()
	if info != nil {
		if bpm, g, ok := info(id); ok || bpm > 0 {
			s.bpm = bpm
			if ok && level {
				s.gain = float32(math.Pow(10, math.Min(g, 0)/20)) // only ever turns loud songs down
			}
		}
	}
	return s, nil
}

// dropGhost ends a running transition at once. Caller holds mu.
func (e *Engine) dropGhost() {
	if e.ghost != nil {
		e.ghost.close()
	}
	e.ghost, e.outro, e.intro, e.hold, e.trans = nil, nil, nil, false, ""
}

// Play starts a song now, replacing whatever was playing.
func (e *Engine) Play(id, path string) error {
	s, err := e.open(id, path)
	if err != nil {
		e.emit(Event{Kind: "error", ID: id, Err: err})
		return err
	}
	e.mu.Lock()
	if e.cur != nil {
		e.cur.close()
	}
	if e.next != nil {
		e.next.close()
		e.next = nil
	}
	e.dropGhost()
	e.cur = s
	e.gen++
	e.playing = true
	e.eq.Reset()
	e.tempo.Reset()
	e.history = e.history[:0]
	e.mu.Unlock()
	e.emit(Event{Kind: "start", ID: id})
	e.preload()
	return nil
}

// TransitionTo moves to a song with the DJ transition (Next). With CUT, nothing playing or
// a transition already running it is a plain Play.
func (e *Engine) TransitionTo(id, path string) error {
	e.mu.Lock()
	mode := dj.ByID(e.djs.Transition)
	plain := mode.ID == "cut" || e.cur == nil || !e.playing || e.ghost != nil
	var s *source
	if !plain && e.next != nil && e.next.id == id && e.next.outPos == 0 {
		s, e.next = e.next, nil // the preloaded song is the one we want
	}
	e.mu.Unlock()
	if plain {
		return e.Play(id, path)
	}
	if s == nil {
		var err error
		if s, err = e.open(id, path); err != nil {
			e.emit(Event{Kind: "error", ID: id, Err: err})
			return err
		}
	}
	e.mu.Lock()
	e.startTransition(s, mode)
	e.mu.Unlock()
	e.emit(Event{Kind: "start", ID: id})
	e.preload()
	return nil
}

// startTransition hands the current song to the outgoing effect and makes s current.
// Caller holds mu.
func (e *Engine) startTransition(s *source, mode dj.Transition) {
	if e.next != nil && e.next != s {
		e.next.close()
		e.next = nil
	}
	dur := e.djs.DurationMs
	e.ghost = e.cur
	e.outro = dj.NewOutro(mode, OutRate, dur, e.ghost.bpm)
	if mode.HistoryMs > 0 && len(e.history) > 0 {
		e.outro.Push(e.history) // rewind and scratch work on what was just heard
	}
	e.cur = s
	e.gen++
	e.intro, e.hold = nil, !mode.Overlap
	if mode.Overlap {
		e.intro = dj.NewIntro(mode, OutRate, dur)
	}
	e.trans = mode.ID
	e.tempo.Reset()
	e.history = e.history[:0]
}

// RefreshNext drops the preloaded next song and asks again (the queue changed).
func (e *Engine) RefreshNext() {
	e.mu.Lock()
	if e.next != nil && !e.fading() {
		e.next.close()
		e.next = nil
	}
	e.gen++ // a preload under way asked the old queue
	e.mu.Unlock()
	e.preload()
}

// fading reports whether a transition is under way. Caller holds mu.
func (e *Engine) fading() bool { return e.ghost != nil }

// autoMixDue reports whether the current song is close enough to its end to mix into the
// next one (auto-mix on). Caller holds mu.
func (e *Engine) autoMixDue() bool {
	s := e.djs
	if !s.AutoMix || s.Transition == "cut" || e.ghost != nil || e.cur == nil || e.next == nil || e.cur.outLen <= 0 {
		return false
	}
	mode := dj.ByID(s.Transition)
	lead := int64(900)
	if mode.Overlap {
		lead = int64(s.DurationMs)
	}
	leadFrames := lead * OutRate / 1000
	remaining := int64(float64(e.cur.outLen-e.cur.outPos) / math.Max(0.5, s.Tempo))
	return remaining <= leadFrames && e.cur.outLen > leadFrames*3
}

func (e *Engine) preload() {
	e.mu.Lock()
	if e.preloading || e.next != nil || e.cur == nil || e.nextFn == nil {
		e.mu.Unlock()
		return
	}
	e.preloading = true
	fn := e.nextFn
	gen := e.gen
	e.mu.Unlock()
	go func() {
		id, path, ok := fn()
		var s *source
		if ok {
			var err error
			if s, err = newSource(id, path); err != nil {
				e.emit(Event{Kind: "error", ID: id, Err: err})
			}
		}
		e.mu.Lock()
		e.preloading = false
		stale := e.gen != gen // the song changed (Next, a click in the list) while this was loading
		if s != nil {
			if !stale && e.next == nil && e.cur != nil {
				e.next = s
			} else {
				s.close()
			}
		}
		e.mu.Unlock()
		if stale {
			e.preload() // ask again for what follows the song playing now
		}
	}()
}

// Pause, Resume, Toggle and Stop control playback.
func (e *Engine) Pause()  { e.mu.Lock(); e.playing = false; e.mu.Unlock() }
func (e *Engine) Resume() { e.mu.Lock(); e.playing = e.cur != nil; e.mu.Unlock() }
func (e *Engine) Toggle() { e.mu.Lock(); e.playing = !e.playing && e.cur != nil; e.mu.Unlock() }
func (e *Engine) Stop() {
	e.mu.Lock()
	if e.cur != nil {
		e.cur.close()
		e.cur = nil
	}
	if e.next != nil {
		e.next.close()
		e.next = nil
	}
	e.dropGhost()
	e.gen++
	e.playing = false
	e.mu.Unlock()
	e.spec.Silence()
}

// Seek jumps within the current song.
func (e *Engine) SeekMs(ms int64) error {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.cur == nil {
		return errors.New("nothing playing")
	}
	rate := int64(e.cur.dec.SampleRate())
	if err := e.cur.dec.SeekFrame(ms * rate / 1000); err != nil {
		return err
	}
	e.cur.rs = newResampler(int(rate), OutRate)
	e.cur.eof = false
	e.cur.outPos = ms * OutRate / 1000
	e.eq.Reset()
	e.tempo.Reset()
	e.hold = false
	return nil
}

// SetVolume sets the output level, 0..1.
func (e *Engine) SetVolume(v float64) {
	e.mu.Lock()
	e.volume = math.Max(0, math.Min(1, v))
	e.mu.Unlock()
}

// SetCrossfade is the simple setting from Settings: a crossfade of ms at the end of every
// song (0 = gapless). It is the DJ deck's CROSSFADE with auto-mix.
func (e *Engine) SetCrossfade(ms int) {
	e.mu.Lock()
	if ms <= 0 {
		e.djs.AutoMix = false
	} else {
		e.djs.Transition, e.djs.DurationMs, e.djs.AutoMix = "crossfade", ms, true
	}
	e.djs = e.djs.Clamp()
	e.mu.Unlock()
}

// SetDJ applies the DJ deck settings.
func (e *Engine) SetDJ(s dj.Settings) {
	s = s.Clamp()
	e.mu.Lock()
	if s.Leveling != e.djs.Leveling {
		for _, src := range []*source{e.cur, e.next} {
			if src != nil && e.info != nil {
				src.gain = 1
				if _, g, ok := e.info(src.id); ok && s.Leveling {
					src.gain = float32(math.Pow(10, math.Min(g, 0)/20))
				}
			}
		}
	}
	e.djs = s
	e.tempo.Set(s.Tempo, s.KeyLock)
	e.mu.Unlock()
}

// DJ returns the deck settings.
func (e *Engine) DJ() dj.Settings { e.mu.Lock(); defer e.mu.Unlock(); return e.djs }

// SetLiveFx sets the effect pads.
func (e *Engine) SetLiveFx(fx dj.LiveFx) { e.mu.Lock(); e.liveFx = fx; e.mu.Unlock() }

// LiveFx returns the pads.
func (e *Engine) LiveFx() dj.LiveFx { e.mu.Lock(); defer e.mu.Unlock(); return e.liveFx }

// SetEq applies equalizer settings.
func (e *Engine) SetEq(s dsp.EqSettings) { e.eq.Update(s) }

// Bars returns the visualizer's bar heights.
func (e *Engine) Bars(n int) []float64 { return e.spec.Bars(n) }

// Levels returns the spectrum and waveform the Battery visualization reads.
func (e *Engine) Levels() []byte { return e.spec.Levels() }

// Status reports what is playing.
type Status struct {
	ID         string
	Playing    bool
	PositionMs int64
	DurationMs int64
	Volume     float64
	BPM        float64 // the current song's tempo (0 unknown), times the deck's tempo
	Transition string  // the DJ transition running now, if any
}

// Status returns the current state.
func (e *Engine) Status() Status {
	e.mu.Lock()
	defer e.mu.Unlock()
	st := Status{Playing: e.playing, Volume: e.volume}
	if e.cur != nil {
		st.ID = e.cur.id
		st.PositionMs = max(0, e.cur.outPos-e.tempo.Buffered()) * 1000 / OutRate
		st.DurationMs = e.cur.outLen * 1000 / OutRate
		st.BPM = math.Round(e.cur.bpm*e.djs.Tempo*10) / 10
	}
	st.Transition = e.trans
	return st
}

// deckRead renders the current song through the tempo stage, levelling and intro.
// Caller holds mu.
func (e *Engine) deckRead(dst []float32) (int, bool) {
	s := e.cur
	var got int
	var fin bool
	if !e.tempo.Active() {
		got, fin = s.read(dst)
	} else {
		want := len(dst) / 2
		for got < want {
			if need := e.tempo.Need(want - got); need > 0 && !s.eof {
				if cap(e.deckBuf) < need*2 {
					e.deckBuf = make([]float32, need*2)
				}
				n, _ := s.read(e.deckBuf[:need*2])
				e.tempo.Push(e.deckBuf[:n*2])
			}
			n := e.tempo.Pull(dst[got*2 : want*2])
			got += n
			if n == 0 {
				if s.eof {
					fin = true
					break
				}
			}
		}
		fin = fin || (s.eof && got < want)
	}
	if s.gain != 1 {
		for i := range dst[:got*2] {
			dst[i] *= s.gain
		}
	}
	if e.intro != nil {
		e.intro.Process(dst[:got*2])
		if e.intro.Finished() {
			e.intro = nil
		}
	}
	// keep the last seconds heard, for rewind and scratch
	e.history = append(e.history, dst[:got*2]...)
	if over := len(e.history) - historyFrames*2; over > OutRate*2 {
		e.history = append(e.history[:0], e.history[over:]...)
	}
	return got, fin
}

// ghostMix adds the outgoing song's effect into out (n frames). Caller holds mu.
func (e *Engine) ghostMix(out []float32, n int) {
	if e.ghost == nil {
		return
	}
	if cap(e.ghostBuf) < n*2 {
		e.ghostBuf = make([]float32, n*2)
	}
	g := e.ghostBuf[:n*2]
	for e.outro.NeedsInput() && !e.ghost.eof {
		tmp := make([]float32, 2048*2)
		k, _ := e.ghost.read(tmp)
		e.outro.Push(tmp[:k*2])
		if k == 0 {
			break
		}
	}
	k := e.outro.Pull(g)
	for i := 0; i < k*2; i++ {
		out[i] += g[i] * e.ghost.gain
	}
	// The old song can run out before its effect does (Next pressed in its last
	// seconds, or auto-mix): then the effect is starved and would never finish,
	// and with a drop transition the new song stayed silent behind it for good.
	if e.outro.Finished() || (e.ghost.eof && k < n) {
		e.ghost.close()
		e.ghost, e.outro, e.hold, e.trans = nil, nil, false, ""
	}
}

// Read renders interleaved stereo float samples for the output device.
// Silence is returned while paused, so the device stays open.
func (e *Engine) Read(out []float32) {
	e.mu.Lock()
	if !e.playing || e.cur == nil {
		e.mu.Unlock()
		clear(out)
		e.spec.Write(out, 2)
		return
	}
	var started []string
	ended := false
	frames := len(out) / 2
	done := 0
	for done < frames && e.cur != nil {
		// Auto-mix: start the DJ transition into the preloaded next song near the end.
		if e.autoMixDue() {
			nx := e.next
			e.next = nil
			e.startTransition(nx, dj.ByID(e.djs.Transition))
			started = append(started, nx.id)
		}
		seg := out[done*2 : frames*2]
		n := len(seg) / 2
		if e.ghost != nil {
			n = min(n, 1024) // small steps keep the effect and the new song in time
			seg = seg[:n*2]
		}
		var got int
		var fin bool
		if e.hold { // drop transitions: silence under the effect until it ends
			clear(seg)
			got = n
		} else {
			got, fin = e.deckRead(seg)
			clear(seg[got*2:])
			if e.ghost != nil {
				got = n // the effect keeps sounding even if the new song stalls
			}
		}
		e.ghostMix(seg, n)
		done += got
		if !fin {
			if got == 0 {
				break
			}
			continue
		}
		// End of song: hand over without a gap if the next one is ready.
		e.cur.close()
		e.cur = nil
		e.tempo.Reset()
		if e.next != nil {
			e.cur, e.next = e.next, nil
			e.gen++
			started = append(started, e.cur.id)
		} else {
			ended = true
		}
	}
	clear(out[done*2:])
	if e.cur == nil {
		e.dropGhost()
		e.playing = false
	}
	vol := float32(e.volume * e.volume) // perceptual curve
	bpm := 0.0
	if e.cur != nil {
		bpm = e.cur.bpm * e.djs.Tempo
	}
	e.live.Update(e.liveFx, bpm)
	e.mu.Unlock()

	e.live.Process(out)
	e.eq.Process(out)
	for i := range out {
		out[i] *= vol
	}
	e.spec.Write(out, 2)
	for _, id := range started {
		e.emit(Event{Kind: "start", ID: id})
	}
	if len(started) > 0 {
		e.preload()
	}
	if ended {
		e.emit(Event{Kind: "ended"})
	}
}

// ErrNoDevice is returned when no output device can be opened.
var ErrNoDevice = errors.New("no audio output device")

var _ = io.EOF
