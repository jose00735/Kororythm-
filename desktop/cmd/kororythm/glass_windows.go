//go:build windows

package main

import (
	"unsafe"

	"golang.org/x/sys/windows"

	"github.com/jose00735/kororythm/desktop/internal/app"
	"github.com/wailsapp/wails/v3/pkg/application"
)

var (
	procSetWCA    = user32.NewProc("SetWindowCompositionAttribute")
	dwmapi        = windows.NewLazySystemDLL("dwmapi.dll")
	procDwmSetAtt = dwmapi.NewProc("DwmSetWindowAttribute")
)

// glassWindows get Windows' own live blur behind them, like Windows 7's Aero glass.
var glassWindows = map[string]bool{"wmp12": true}

// applyGlass asks the window manager to blur what is behind the window (the page
// then tints it like Windows 7 glass), and for round corners on Windows 11.
// It uses plain blur-behind, not Acrylic: no noise or frosting, the closest to Aero.
func applyGlass(name string, w *application.WebviewWindow) {
	if !glassWindows[name] || w == nil {
		return
	}
	hwnd := uintptr(w.NativeWindow())
	if hwnd == 0 {
		return
	}
	const dwmwaWindowCornerPreference, dwmwcpRound = 33, 2
	pref := uint32(dwmwcpRound)
	procDwmSetAtt.Call(hwnd, dwmwaWindowCornerPreference, uintptr(unsafe.Pointer(&pref)), 4) // fails quietly before Windows 11

	type accentPolicy struct{ State, Flags, Colour, Animation uint32 }
	type compositionData struct {
		Attrib uint32
		Data   unsafe.Pointer
		Size   uintptr
	}
	const wcaAccentPolicy, accentEnableBlurBehind = 19, 3
	accent := accentPolicy{State: accentEnableBlurBehind}
	data := compositionData{Attrib: wcaAccentPolicy, Data: unsafe.Pointer(&accent), Size: unsafe.Sizeof(accent)}
	ok, _, _ := procSetWCA.Call(hwnd, uintptr(unsafe.Pointer(&data)))
	app.SetGlass(ok != 0)
}
