package app

import (
	"os"
	"testing"
)

// The tests play in silence: they start many players, and none of them may be heard.
func TestMain(m *testing.M) {
	os.Setenv("KORORYTHM_SILENT", "1")
	os.Exit(m.Run())
}
