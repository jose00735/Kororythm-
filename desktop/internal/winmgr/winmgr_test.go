package winmgr

import "testing"

type fakeHost struct{ b map[string]Rect }

func (f *fakeHost) SetBounds(n string, r Rect) { f.b[n] = r }
func (f *fakeHost) Show(string)                {}
func (f *fakeHost) Hide(string)                {}

func stack() (*Manager, *fakeHost) {
	h := &fakeHost{b: map[string]Rect{}}
	m := New(h, map[string]State{
		"player":   {Rect: Rect{100, 100, 460, 200}, Open: true},
		"eq":       {Rect: Rect{100, 300, 460, 200}, Open: true},
		"playlist": {Rect: Rect{100, 500, 460, 320}, Open: true},
		"library":  {Rect: Rect{900, 100, 640, 600}, Open: true},
	})
	m.SetScreens([]Rect{{0, 0, 1920, 1040}})
	return m, h
}

func TestPlayerDragsDockedWindows(t *testing.T) {
	m, _ := stack()
	m.DragStart("player")
	m.DragMove(50, 30)
	m.DragEnd()
	if r, _ := m.Bounds("playlist"); r.X != 150 || r.Y != 530 {
		t.Fatalf("playlist at %v, want it moved with the player to (150,530)", r)
	}
	if r, _ := m.Bounds("library"); r.X != 900 {
		t.Fatalf("library (not docked) moved to %v", r)
	}
}

func TestWindowSnapsToNeighbour(t *testing.T) {
	m, _ := stack()
	// Drag the library so its left edge comes within 8 px of the player's right edge.
	m.DragStart("library")
	m.DragMove(560+8-900, 0)
	m.DragEnd()
	if r, _ := m.Bounds("library"); r.X != 560 {
		t.Fatalf("library left edge at %d, want snapped to 560", r.X)
	}
	// Now it is docked, so dragging the player takes it along.
	m.DragStart("player")
	m.DragMove(10, 0)
	m.DragEnd()
	if r, _ := m.Bounds("library"); r.X != 570 {
		t.Fatalf("docked library at %d after player moved, want 570", r.X)
	}
}

func TestSnapsToScreenEdge(t *testing.T) {
	m, _ := stack()
	m.DragStart("library")
	m.DragMove(1920-640-900-7, -95) // 7 px from the right edge, 5 px from the top
	m.DragEnd()
	if r, _ := m.Bounds("library"); r.X+r.W != 1920 || r.Y != 0 {
		t.Fatalf("library at %v, want flush with the top-right corner", r)
	}
}

func TestShadeLiftsWindowsBelow(t *testing.T) {
	m, _ := stack()
	if !m.Shade("eq") {
		t.Fatal("eq should be shaded")
	}
	if r, _ := m.Bounds("eq"); r.H != ShadeHeight {
		t.Fatalf("shaded eq height %d", r.H)
	}
	if r, _ := m.Bounds("playlist"); r.Y != 300+ShadeHeight {
		t.Fatalf("playlist at y=%d, want it to follow the shaded eq up", r.Y)
	}
	m.Shade("eq")
	if r, _ := m.Bounds("playlist"); r.Y != 500 {
		t.Fatalf("playlist at y=%d after un-shading, want 500", r.Y)
	}
}

func TestRestoreKeepsWindowsOnScreen(t *testing.T) {
	m, _ := stack()
	m.Restore(map[string]State{"library": {Rect: Rect{5000, 3000, 640, 600}, Open: true}})
	if r, _ := m.Bounds("library"); r.X > 1920-640 || r.Y > 1040 {
		t.Fatalf("library restored off screen at %v", r)
	}
}

func TestLayoutsShowTheirWindows(t *testing.T) {
	h := &shownHost{fakeHost: fakeHost{b: map[string]Rect{}}, shown: map[string]bool{}}
	m := New(h, map[string]State{
		"player":  {Rect: Rect{0, 0, 460, 180}, Open: true},
		"eq":      {Rect: Rect{0, 180, 460, 196}, Open: true},
		"pod":     {Rect: Rect{600, 0, 330, 560}},
		"wmp12":   {Rect: Rect{100, 100, 980, 640}},
		"library": {Rect: Rect{500, 0, 600, 600}, Open: true},
	})
	m.SetLayout("wmp12")
	if h.shown["player"] || h.shown["eq"] || !h.shown["wmp12"] || !h.shown["library"] {
		t.Fatalf("wmp12 layout shows %v", h.shown)
	}
	m.SetOpen("pod", true) // the iPod is only a layout now, never a browser over Media Player 12
	if h.shown["pod"] {
		t.Fatal("pod must not float over wmp12")
	}
	m.SetLayout("classic")
	if !h.shown["player"] || !h.shown["eq"] || h.shown["wmp12"] || h.shown["pod"] {
		t.Fatalf("classic layout shows %v", h.shown)
	}
}

type shownHost struct {
	fakeHost
	shown map[string]bool
}

func (s *shownHost) Show(n string) { s.shown[n] = true }
func (s *shownHost) Hide(n string) { s.shown[n] = false }

// realHost also reports where windows really are, like the Wails host.
type realHost struct {
	fakeHost
	real map[string]Rect
}

func (r *realHost) Bounds(n string) (Rect, bool) { b, ok := r.real[n]; return b, ok }

func TestMediaPlayerTakesDockedWindowsAlong(t *testing.T) {
	h := &fakeHost{b: map[string]Rect{}}
	m := New(h, map[string]State{
		"wmp12":   {Rect: Rect{100, 100, 1000, 700}},
		"library": {Rect: Rect{1100, 100, 400, 700}, Open: true}, // docked on its right
	})
	m.SetScreens([]Rect{{0, 0, 2560, 1400}})
	m.SetLayout("wmp12")
	m.DragStart("wmp12")
	m.DragMove(60, 40)
	m.DragEnd()
	if r, _ := m.Bounds("library"); r.X != 1160 || r.Y != 140 {
		t.Fatalf("library at %v, want it moved with Media Player 12 to (1160,140)", r)
	}
}

func TestMediaPlayerSnapsToScreenEdge(t *testing.T) {
	h := &fakeHost{b: map[string]Rect{}}
	m := New(h, map[string]State{"wmp12": {Rect: Rect{100, 100, 1000, 700}}})
	m.SetScreens([]Rect{{0, 0, 1920, 1040}})
	m.SetLayout("wmp12")
	m.DragStart("wmp12")
	m.DragMove(-93, 0) // to x=7: within reach of the left edge
	if r, _ := m.Bounds("wmp12"); r.X != 0 {
		t.Fatalf("wmp12 at x=%d, want it snapped to 0", r.X)
	}
}

func TestDragStartsFromRealPlace(t *testing.T) {
	h := &realHost{fakeHost: fakeHost{b: map[string]Rect{}}, real: map[string]Rect{}}
	m := New(h, map[string]State{"wmp12": {Rect: Rect{100, 100, 1000, 700}}})
	m.SetScreens([]Rect{{0, 0, 1920, 1040}})
	m.SetLayout("wmp12")
	h.real["wmp12"] = Rect{400, 300, 1000, 700} // Windows moved it (Win+arrow)
	m.DragStart("wmp12")
	m.DragMove(10, 0)
	if r, _ := m.Bounds("wmp12"); r.X != 410 || r.Y != 300 {
		t.Fatalf("wmp12 at %v, want the drag to start from its real place (410,300)", r)
	}
}

func TestSystemMoveTakesDockedWindowsAlong(t *testing.T) {
	h := &fakeHost{b: map[string]Rect{}}
	m := New(h, map[string]State{
		"wmp12":   {Rect: Rect{100, 100, 1000, 700}},
		"library": {Rect: Rect{1100, 100, 400, 700}, Open: true},
	})
	m.SetLayout("wmp12")
	if !m.Moved("wmp12", Rect{130, 120, 1000, 700}) { // dragged by Windows
		t.Fatal("move not recorded")
	}
	if r, _ := m.Bounds("library"); r.X != 1130 || r.Y != 120 {
		t.Fatalf("library at %v, want it moved along to (1130,120)", r)
	}
	m.Moved("wmp12", Rect{0, 0, 960, 1040}) // snapped to the left half: size changed
	if r, _ := m.Bounds("library"); r.X != 1130 {
		t.Fatalf("library followed a snap to %v; it should stay put", r)
	}
	if r, _ := m.Bounds("wmp12"); r != (Rect{0, 0, 960, 1040}) {
		t.Fatalf("wmp12 recorded at %v", r)
	}
}
