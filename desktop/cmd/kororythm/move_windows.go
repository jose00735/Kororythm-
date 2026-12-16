//go:build windows

package main

import (
	"github.com/jose00735/kororythm/desktop/internal/winmgr"
	"github.com/wailsapp/wails/v3/pkg/application"
)

const swpNoZOrder = 0x0004

// moveOnly puts a window at r's position without touching its size. Wails'
// SetBounds always sends the size too; on a scaled screen the size can round to a
// different number of physical pixels, which resized the page by a pixel on every
// step of a drag and made the Battery visualization start over each time.
func moveOnly(w *application.WebviewWindow, r winmgr.Rect) bool {
	hwnd := uintptr(w.NativeWindow())
	if hwnd == 0 {
		return false
	}
	p := application.DipToPhysicalRect(application.Rect{X: r.X, Y: r.Y, Width: r.W, Height: r.H})
	ok, _, _ := procSetWindowPos.Call(hwnd, 0, uintptr(int32(p.X)), uintptr(int32(p.Y)), 0, 0,
		uintptr(swpNoSize|swpNoZOrder|swpNoActivate))
	return ok != 0
}
