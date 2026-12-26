package syncer

import (
	"bufio"
	"crypto/tls"
	"encoding/json"
	"net/http"
	"path/filepath"
	"strings"
	"testing"

	"github.com/jose00735/kororythm/desktop/internal/library"
)

func TestRemote(t *testing.T) {
	tmp := t.TempDir()
	lib := library.Open(filepath.Join(tmp, "lib.json"))
	t.Cleanup(func() { lib.Close() })
	fake := &FakeRemote{}
	srv, _ := New(Config{Dir: filepath.Join(tmp, "s"), Name: "TEST-PC", Library: lib, Addr: "127.0.0.1:0", Remote: fake})
	srv.Start()
	defer srv.Close()
	ph := &phone{t: t, base: "https://" + srv.Addr(), client: &http.Client{Transport: &http.Transport{TLSClientConfig: &tls.Config{InsecureSkipVerify: true}}}}
	ph.do("GET", "/v1/hello", nil, nil)
	code := srv.NewCode()
	var pr PairResponse
	ph.do("POST", "/v1/pair", PairRequest{Device: "d", Name: "P", Nonce: "00112233445566778899aabbccddeeff", Proof: Proof(code, "kororythm-pair", "00112233445566778899aabbccddeeff", ph.seenFP)}, &pr)
	if c := ph.do("GET", "/v1/remote/state", nil, nil); c != 401 {
		t.Fatal("remote without token", c)
	}
	ph.token = pr.Token

	// events stream: first message is the state, then changes
	req, _ := http.NewRequest("GET", ph.base+"/v1/remote/events", nil)
	req.Header.Set("Authorization", "Bearer "+ph.token)
	res, err := ph.client.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer res.Body.Close()
	rd := bufio.NewReader(res.Body)
	next := func() map[string]any {
		for {
			line, err := rd.ReadString('\n')
			if err != nil {
				t.Fatal(err)
			}
			if d, ok := strings.CutPrefix(strings.TrimSpace(line), "data: "); ok {
				var m map[string]any
				json.Unmarshal([]byte(d), &m)
				return m
			}
		}
	}
	if m := next(); m["t"] != "state" {
		t.Fatalf("first event %v", m)
	}
	var st map[string]any
	if c := ph.do("POST", "/v1/remote/cmd", map[string]string{"op": "toggle"}, &st); c != 200 || st["playing"] != true {
		t.Fatalf("toggle %d %v", c, st)
	}
	if m := next(); m["d"].(map[string]any)["playing"] != true {
		t.Fatalf("event after toggle %v", m)
	}
	var found []map[string]string
	ph.do("GET", "/v1/remote/search?q=x", nil, &found)
	if len(found) != 1 || found[0]["title"] != "Neon Runway x" {
		t.Fatal(found)
	}
}
