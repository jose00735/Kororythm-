package wmp12

import (
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
)

// SkinLab runs on Windows. On Linux its folder is looked for on the Windows disks
// that are mounted, and the part the player needs is copied, so that the layout
// also works without the disk.

// needed are the folders that load reads.
var needed = []string{
	"extracted/wmploc_DLL/257", "extracted/wmploc_DLL/BITMAP", "extracted/wmploc_DLL/JPGTYPE", "extracted/aero",
	"upscaled/4x/wmploc_DLL/257", "upscaled/4x/wmploc_DLL/BITMAP", "upscaled/4x/wmploc_DLL/JPGTYPE",
}

// Own is where the copy lives ("" on Windows, which needs none).
func Own() string {
	if runtime.GOOS != "linux" {
		return ""
	}
	base := os.Getenv("XDG_DATA_HOME")
	if base == "" {
		home, _ := os.UserHomeDir()
		base = filepath.Join(home, ".local", "share")
	}
	return filepath.Join(base, "Kororythm", "SkinLab")
}

// disks are where desktops and people mount other disks.
var disks = []string{"/run/media/*/*", "/media/*/*", "/mnt/*", "/mnt"}

// onDisk finds SkinLab's folder on a mounted Windows disk.
func onDisk() string {
	if runtime.GOOS != "linux" {
		return ""
	}
	for _, d := range disks {
		for _, docs := range []string{"Documents", "OneDrive/Documents"} {
			found, _ := filepath.Glob(filepath.Join(d, "Users", "*", docs, "Kororythm SkinLab"))
			for _, f := range found {
				if Valid(f) {
					return f
				}
			}
		}
	}
	return ""
}

// Enlarged says which pictures to copy in SkinLab's four times larger version too:
// all of them would be 150 MB. The others are copied in their original size only.
var Enlarged = func(name string) bool { return true }

// Adopt copies what the player needs from SkinLab's folder src into dst, which
// appears only once it is complete.
func Adopt(src, dst string) error {
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return err
	}
	tmp, err := os.MkdirTemp(filepath.Dir(dst), ".skinlab-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	for _, dir := range needed {
		from := filepath.Join(src, dir)
		if _, err := os.Stat(from); err != nil {
			continue // SkinLab without the Windows 7 frame, or without upscaling
		}
		err := filepath.WalkDir(from, func(p string, e fs.DirEntry, err error) error {
			if err != nil {
				return err
			}
			rel, err := filepath.Rel(src, p)
			if err != nil {
				return err
			}
			if e.IsDir() {
				return os.MkdirAll(filepath.Join(tmp, rel), 0o755)
			}
			if !e.Type().IsRegular() || strings.HasPrefix(dir, "upscaled/") && !Enlarged(strings.TrimSuffix(e.Name(), filepath.Ext(p))) {
				return nil
			}
			return copyFile(p, filepath.Join(tmp, rel))
		})
		if err != nil {
			return err
		}
	}
	if err := os.Chmod(tmp, 0o755); err != nil {
		return err
	}
	return os.Rename(tmp, dst)
}

func copyFile(from, to string) error {
	in, err := os.Open(from)
	if err != nil {
		return err
	}
	defer in.Close()
	out, err := os.Create(to)
	if err != nil {
		return err
	}
	if _, err := io.Copy(out, in); err != nil {
		out.Close()
		return err
	}
	return out.Close()
}
