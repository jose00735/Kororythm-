//go:build linux

// Package look tells which look KoroUITalgias gave the desktop, so Kororythm can
// dress to match it.
//
// KoroUITalgias (1.3 and later) writes ~/.local/state/korouitalgias/look.json after
// every change: {"skin": "win7", "variant": "", "name": "Windows 7"}. For earlier
// versions the same is worked out from what the skins leave in ~/.local/state.
package look

import (
	"bufio"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"time"
)

// Look is a desktop skin. The zero Look means KoroUITalgias is not there.
type Look struct {
	Skin    string `json:"skin"`
	Variant string `json:"variant"`
	Name    string `json:"name"`
}

// Key names the look in the settings: "win7", "cupertino-surf/dark".
func (l Look) Key() string {
	if l.Variant == "" {
		return l.Skin
	}
	return l.Skin + "/" + l.Variant
}

func dir(env, rest string) string {
	if d := os.Getenv(env); d != "" {
		return d
	}
	home, _ := os.UserHomeDir()
	return filepath.Join(home, rest)
}

// Glass describes the window frames' glass of KoroUITalgias' Windows 7 (1.4 and later),
// for the rows of ours that carry it on; nil when the desktop does not look like that.
func Glass() json.RawMessage {
	if l, _ := Now(); l.Skin != "win7" {
		return nil
	}
	b, err := os.ReadFile(filepath.Join(dir("XDG_DATA_HOME", ".local/share"), "aurorae/themes/KoroSeven/glass.json"))
	if err != nil || !json.Valid(b) {
		return nil
	}
	return b
}

// Now reads the look. ok is false while KoroUITalgias is in the middle of a change.
func Now() (l Look, ok bool) {
	if changing() {
		return Look{}, false
	}
	state := dir("XDG_STATE_HOME", ".local/state")
	if b, err := os.ReadFile(filepath.Join(state, "korouitalgias", "look.json")); err == nil {
		if json.Unmarshal(b, &l) == nil && l.Skin != "" {
			return l, true
		}
	}
	has := func(p string) bool { _, err := os.Stat(filepath.Join(state, p)); return err == nil }
	switch {
	case has("koroui-seven/complete"):
		return Look{Skin: "win7", Name: "Windows 7"}, true
	case has("cupertino-surf/complete"):
		l = Look{Skin: "cupertino-surf", Variant: "light", Name: "Cupertino Surf"}
		if scheme() == "CupertinoSurfDark" {
			l.Variant = "dark"
		}
		return l, true
	case has("koroui-plain"), has("korouitalgias"):
		return Look{Skin: "original", Name: "Plain Plasma"}, true
	}
	return Look{}, true
}

// changing reports whether `koroui apply` is at work: skins come off and on, and
// what is there in between is nobody's look.
func changing() bool {
	b, err := os.ReadFile(filepath.Join(dir("XDG_RUNTIME_DIR", ".cache"), "korouitalgias", "job.json"))
	if err != nil {
		return false
	}
	var j struct {
		PID    int  `json:"pid"`
		Result *int `json:"result"`
	}
	return json.Unmarshal(b, &j) == nil && j.Result == nil && j.PID > 0 && syscall.Kill(j.PID, 0) == nil
}

// scheme is the color scheme in kdeglobals.
func scheme() string {
	f, err := os.Open(filepath.Join(dir("XDG_CONFIG_HOME", ".config"), "kdeglobals"))
	if err != nil {
		return ""
	}
	defer f.Close()
	group := ""
	for s := bufio.NewScanner(f); s.Scan(); {
		line := strings.TrimSpace(s.Text())
		if strings.HasPrefix(line, "[") {
			group = line
		} else if v, found := strings.CutPrefix(line, "ColorScheme="); found && group == "[General]" {
			return v
		}
	}
	return ""
}

// Watch calls f with the look now and after every change, until stop closes. It
// looks at a few small files every two seconds: the skins move whole folders
// around, which file watchers lose track of.
func Watch(stop <-chan struct{}, f func(Look)) {
	t := time.NewTicker(2 * time.Second)
	defer t.Stop()
	var last Look
	for first := true; ; {
		if l, ok := Now(); ok && (first || l != last) {
			first, last = false, l
			f(l)
		}
		select {
		case <-stop:
			return
		case <-t.C:
		}
	}
}
