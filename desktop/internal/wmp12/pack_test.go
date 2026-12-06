package wmp12

import (
	"bytes"
	"image/png"
	"os"
	"testing"
)

// Uses a real SkinLab folder when one is around (developer machines); skipped otherwise.
func TestRealPack(t *testing.T) {
	dir := os.Getenv("WMP12_PACK")
	if dir == "" || !Valid(dir) {
		t.Skip("no SkinLab folder")
	}
	p, st := Find(dir)
	if !st.Found {
		t.Fatal("not found")
	}
	for _, n := range []string{"4153", "4157", "4726", "4625", "COMMAND_BAR_BG_PNG"} {
		b, err := p.Image(n, 1)
		if err != nil {
			t.Fatalf("%s: %v", n, err)
		}
		img, err := png.Decode(bytes.NewReader(b))
		if err != nil {
			t.Fatalf("%s: %v", n, err)
		}
		t.Logf("%s %v", n, img.Bounds().Size())
	}
	// The transport map: red stop at the left, green play in the middle.
	b, _ := p.Image("4157", 1)
	img, _ := png.Decode(bytes.NewReader(b))
	r, g, _, _ := img.At(91, 25).RGBA()
	if g>>8 < 200 || r>>8 > 50 {
		t.Fatalf("centre of the map isn't green: %v", img.At(91, 25))
	}
	if _, err := p.Image("../x", 1); err == nil {
		t.Fatal("path names must be refused")
	}
}

func TestFindClimbsOutOfAPickedSubfolder(t *testing.T) {
	d := t.TempDir()
	os.MkdirAll(d+"/extracted/wmploc_DLL/257", 0o755)
	os.MkdirAll(d+"/wmp12-skin", 0o755)
	if _, st := Find(d + "/wmp12-skin"); !st.Found || st.Dir != d {
		t.Fatalf("%+v", st)
	}
}
