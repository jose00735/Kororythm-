package wmp12

import (
	"bytes"
	"image"
	"image/color"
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

func TestResizeKeepsEdgesClean(t *testing.T) {
	src := image.NewNRGBA(image.Rect(0, 0, 8, 8))
	for y := 2; y < 6; y++ {
		for x := 2; x < 6; x++ {
			src.SetNRGBA(x, y, color.NRGBA{255, 255, 255, 255})
		}
	}
	out := Resize(src, 10, 10)
	if out.Bounds().Dx() != 10 {
		t.Fatal(out.Bounds())
	}
	// semi-transparent edge pixels stay white, not grey (premultiplied filtering)
	for _, p := range [][2]int{{2, 5}, {7, 5}} {
		c := out.NRGBAAt(p[0], p[1])
		if c.A > 20 && c.R < 230 {
			t.Fatalf("edge pixel %v went dark: %v", p, c)
		}
	}
}
