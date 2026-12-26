package app

import (
	"testing"

	"github.com/jose00735/kororythm/desktop/internal/winmgr"
)

type noHost struct{}

func (noHost) SetBounds(string, winmgr.Rect) {}
func (noHost) Show(string)                   {}
func (noHost) Hide(string)                   {}

func TestFollowDesktop(t *testing.T) {
	t.Setenv("KORORYTHM_SILENT", "1")
	t.Setenv("HOME", t.TempDir())
	a, err := New(t.TempDir(), noHost{})
	if err != nil {
		t.Fatal(err)
	}
	defer a.Close()
	is := func(layout, skin string) {
		t.Helper()
		if d := a.Set.Get(); d.Layout != layout || d.Skin != skin || a.Win.Layout() != layout {
			t.Fatalf("got %s %s (windows: %s), want %s %s", d.Layout, d.Skin, a.Win.Layout(), layout, skin)
		}
	}
	do := func(op, name string) {
		t.Helper()
		if err := a.Do(Command{Op: op, Name: name}); err != nil {
			t.Fatal(err)
		}
	}
	do("skin", "hifi")
	a.Desktop("win7", "Windows 7")
	is("wmp12", "pod")
	a.Desktop("cupertino-surf/dark", "Cupertino Surf")
	is("pod", "chrome")
	do("layout", "cover") // your choice for this desktop
	a.Desktop("win7", "Windows 7")
	is("wmp12", "pod")
	a.Desktop("cupertino-surf/dark", "Cupertino Surf")
	is("cover", "chrome")
	a.Desktop("original", "Plain Plasma")
	is("classic", "hifi")
	a.Follow(false)
	a.Desktop("win7", "Windows 7")
	is("classic", "hifi")
	do("skin", "neon") // not remembered for Windows 7
	a.Follow(true)
	is("wmp12", "pod")
	a.Desktop("", "") // KoroUITalgias is gone: nothing moves
	is("wmp12", "pod")
}
