package main

import (
	"os/exec"
	"syscall"

	"github.com/jose00735/kororythm/desktop/internal/app"
)

func init() {
	// Explorer, with the recording selected, ready to send.
	app.ShowFile = func(path string) error {
		cmd := exec.Command("explorer.exe")
		cmd.SysProcAttr = &syscall.SysProcAttr{CmdLine: `explorer.exe /select,"` + path + `"`}
		return cmd.Start()
	}
}
