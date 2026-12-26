//go:build linux

package wmp12

import (
	"os"
	"path/filepath"
	"testing"
)

func TestAdopt(t *testing.T) {
	root := t.TempDir()
	t.Setenv("HOME", filepath.Join(root, "home"))
	t.Setenv("XDG_DATA_HOME", filepath.Join(root, "data"))
	was := disks
	defer func() { disks = was }()
	disks = []string{filepath.Join(root, "media", "*")}
	if _, st := Find(""); st.Found {
		t.Fatal("found something in an empty home")
	}
	lab := filepath.Join(root, "media", "C", "Users", "me", "Documents", "Kororythm SkinLab")
	for _, f := range []string{"extracted/wmploc_DLL/257/4153.png", "extracted/aero/aero.json", "upscaled/4x/wmploc_DLL/257/4153.png", "visualizations/big.webm"} {
		os.MkdirAll(filepath.Dir(filepath.Join(lab, f)), 0o755)
		if err := os.WriteFile(filepath.Join(lab, f), []byte("x"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	p, st := Find("")
	if p == nil || p.Dir != Own() || !st.Aero {
		t.Fatalf("not copied: %+v", st)
	}
	os.RemoveAll(filepath.Join(root, "media")) // the disk goes, the copy stays
	if _, st := Find(""); !st.Found || st.Dir != Own() {
		t.Fatalf("the copy is not used: %+v", st)
	}
	if _, err := os.Stat(filepath.Join(Own(), "visualizations")); err == nil {
		t.Fatal("copied more than the player needs")
	}
}
