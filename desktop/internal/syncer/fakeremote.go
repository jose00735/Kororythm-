package syncer

import (
	"encoding/json"
	"sync"
)

// FakeRemote is a tiny player for tests (also used by cmd/kororythm-synctest).
type FakeRemote struct {
	mu      sync.Mutex
	Playing bool
	Cmds    []string
	ev      chan []byte
}

func (f *FakeRemote) RemoteState() any {
	f.mu.Lock()
	defer f.mu.Unlock()
	return map[string]any{"pc": "TEST-PC", "playing": f.Playing, "positionMs": 1000, "durationMs": 200000, "queue": []any{},
		"track": map[string]any{"id": "t1", "title": "Neon Runway", "artist": "Grid Pilots"}}
}

func (f *FakeRemote) RemoteDo(raw json.RawMessage) error {
	var c struct{ Op string }
	json.Unmarshal(raw, &c)
	f.mu.Lock()
	f.Cmds = append(f.Cmds, c.Op)
	if c.Op == "toggle" {
		f.Playing = !f.Playing
	}
	ev := f.ev
	f.mu.Unlock()
	if ev != nil {
		b, _ := json.Marshal(map[string]any{"t": "state", "d": f.RemoteState()})
		select {
		case ev <- b:
		default:
		}
	}
	return nil
}

func (f *FakeRemote) RemoteSearch(q string) any {
	return []map[string]string{{"id": "t1", "title": "Neon Runway " + q}}
}
func (f *FakeRemote) RemotePlaylists() any {
	return []map[string]any{{"id": "p1", "name": "Road trip", "count": 2}}
}
func (f *FakeRemote) RemoteEvents() (<-chan []byte, func()) {
	f.mu.Lock()
	f.ev = make(chan []byte, 8)
	ch := f.ev
	f.mu.Unlock()
	return ch, func() {}
}
