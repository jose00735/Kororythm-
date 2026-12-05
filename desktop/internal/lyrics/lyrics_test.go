package lyrics

import (
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"

	"github.com/jose00735/kororythm/desktop/internal/syncer"
)

func TestParse(t *testing.T) {
	ls := Parse("[ar:Someone]\n[offset:+500]\n[00:10.00][01:20.5] chorus\n[00:05.123] first\nno stamp")
	if len(ls) != 3 || ls[0].Text != "first" || ls[0].Ms != 4623 || ls[1].Ms != 9500 || ls[2].Ms != 80000 {
		t.Fatalf("%+v", ls)
	}
	if Current(ls, 0) != -1 || Current(ls, 9600) != 1 || Current(ls, 999999) != 2 {
		t.Fatal("current")
	}
}

func TestFindExactThenSearch(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/get":
			http.NotFound(w, r)
		case "/search":
			w.Write([]byte(`[{"duration":300,"syncedLyrics":"[00:01.00] far"},{"duration":201,"plainLyrics":"plain only"},{"duration":199,"syncedLyrics":"[00:01.00] near"}]`))
		}
	}))
	defer srv.Close()
	c := NewClient()
	c.Base = srv.URL
	f, ok, err := c.Find("Song", "Artist", "", 200)
	if err != nil || !ok || f.Synced != "[00:01.00] near" {
		t.Fatalf("%+v %v %v", f, ok, err)
	}
}

func copyFix(t *testing.T, name string) string {
	b, err := os.ReadFile(filepath.Join("..", "..", "..", "protocol", "fixtures", name))
	if err != nil {
		t.Fatal(err)
	}
	p := filepath.Join(t.TempDir(), name)
	os.WriteFile(p, b, 0o644)
	return p
}

func TestWriteAndReadBack(t *testing.T) {
	lrc := "[00:01.00] hola señor ♪\n[00:02.50] second"
	for _, name := range []string{"a.flac", "t.mp3", "t-retagged.mp3"} {
		p := copyFix(t, name)
		before, _ := syncer.Fingerprint(p)
		if err := WriteEmbedded(p, lrc); err != nil {
			t.Fatal(name, err)
		}
		f, ok := ReadEmbedded(p)
		if !ok || f.Synced != lrc || f.Source != "file" {
			t.Fatalf("%s: read back %+v", name, f)
		}
		// again (replaces, doesn't stack)
		if err := WriteEmbedded(p, "plain words"); err != nil {
			t.Fatal(err)
		}
		if f, _ := ReadEmbedded(p); f.Plain != "plain words" || f.Synced != "" {
			t.Fatalf("%s: second write %+v", name, f)
		}
		if after, _ := syncer.Fingerprint(p); after != before {
			t.Fatalf("%s: the audio changed", name)
		}
	}
}
