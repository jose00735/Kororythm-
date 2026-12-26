//go:build linux

package look

import (
	"fmt"
	"os"
	"path/filepath"
	"testing"
)

func TestNow(t *testing.T) {
	root := t.TempDir()
	state, config, run := filepath.Join(root, "state"), filepath.Join(root, "config"), filepath.Join(root, "run")
	t.Setenv("XDG_STATE_HOME", state)
	t.Setenv("XDG_CONFIG_HOME", config)
	t.Setenv("XDG_RUNTIME_DIR", run)
	put := func(p, s string) {
		os.MkdirAll(filepath.Dir(p), 0o755)
		if err := os.WriteFile(p, []byte(s), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	want := func(key string) {
		t.Helper()
		if l, ok := Now(); !ok || l.Key() != key {
			t.Fatalf("got %+v %v, want %q", l, ok, key)
		}
	}
	want("")
	// KoroUITalgias 1.2: only what the skins leave behind
	put(state+"/koroui-plain/x", "")
	want("original")
	put(state+"/cupertino-surf/complete", "")
	put(config+"/kdeglobals", "[KDE]\nColorScheme=CupertinoSurfDark\n[General]\nColorScheme=CupertinoSurf\n")
	want("cupertino-surf/light")
	put(config+"/kdeglobals", "[General]\nColorScheme=CupertinoSurfDark\n")
	want("cupertino-surf/dark")
	// 1.3 says it itself
	put(state+"/korouitalgias/look.json", `{"skin":"win7","variant":"","name":"Windows 7"}`)
	want("win7")
	// and nothing counts while a change is being made
	put(run+"/korouitalgias/job.json", fmt.Sprintf(`{"pid":%d,"result":null}`, os.Getpid()))
	if _, ok := Now(); ok {
		t.Fatal("a change is being made")
	}
	put(run+"/korouitalgias/job.json", fmt.Sprintf(`{"pid":%d,"result":0}`, os.Getpid()))
	want("win7")
}
