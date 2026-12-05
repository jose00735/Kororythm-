//go:build windows

package main

import "github.com/wailsapp/wails/v3/pkg/application"

var procSetWindowPos = user32.NewProc("SetWindowPos")

// classicGroup is the Winamp set: clicking any of them brings all of them up together,
// docked or not, the way Winamp does.
var classicGroup = map[string]bool{"player": true, "eq": true, "playlist": true, "library": true}

const (
	swpNoSize        = 0x0001
	swpNoMove        = 0x0002
	swpNoActivate    = 0x0010
	swpNoOwnerZOrder = 0x0200
	hwndTop          = 0
)

// raiseGroup puts the other visible classic windows on top without taking the focus,
// then the clicked one above them.
func raiseGroup(focused string, wins map[string]*application.WebviewWindow) {
	flags := uintptr(swpNoSize | swpNoMove | swpNoActivate | swpNoOwnerZOrder)
	for n, w := range wins {
		if n == focused || !classicGroup[n] || !w.IsVisible() {
			continue
		}
		if hwnd := uintptr(w.NativeWindow()); hwnd != 0 {
			procSetWindowPos.Call(hwnd, hwndTop, 0, 0, 0, 0, flags)
		}
	}
	if w := wins[focused]; w != nil {
		if hwnd := uintptr(w.NativeWindow()); hwnd != 0 {
			procSetWindowPos.Call(hwnd, hwndTop, 0, 0, 0, 0, flags)
		}
	}
}
