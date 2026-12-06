package rec

import (
	"os"
	"strings"
	"testing"
	"time"
)

func TestRecording(t *testing.T) {
	p, err := Start(t.TempDir(), "header line")
	if err != nil {
		t.Fatal(err)
	}
	f := Open("GET /v1/files/abc", 1000)
	f.Add(400)
	Logf("SYNC", "hello %d", 7)
	time.Sleep(2100 * time.Millisecond) // one heartbeat with the open transfer
	f.Close("status 200")
	if _, err := Stop(); err != nil {
		t.Fatal(err)
	}
	Logf("SYNC", "after stop") // ignored
	b, _ := os.ReadFile(p)
	s := string(b)
	for _, want := range []string{"header line", "SYNC  hello 7", "#1 GET /v1/files/abc: 400 B of 1000 B", "end GET /v1/files/abc: status 200, 400 B", "stopped after"} {
		if !strings.Contains(s, want) {
			t.Errorf("missing %q in:\n%s", want, s)
		}
	}
	if strings.Contains(s, "after stop") {
		t.Error("wrote after stop")
	}
}
