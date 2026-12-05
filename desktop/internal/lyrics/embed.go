package lyrics

import (
	"bytes"
	"encoding/binary"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"unicode/utf16"

	"github.com/dhowden/tag"
)

// ReadEmbedded returns lyrics stored inside the file (FLAC LYRICS / UNSYNCEDLYRICS, MP3 USLT).
func ReadEmbedded(path string) (Found, bool) {
	f, err := os.Open(path)
	if err != nil {
		return Found{}, false
	}
	defer f.Close()
	m, err := tag.ReadFrom(f)
	if err != nil {
		return Found{}, false
	}
	text := strings.TrimSpace(m.Lyrics())
	if text == "" {
		if raw := m.Raw(); raw != nil {
			for _, k := range []string{"lyrics", "unsyncedlyrics", "LYRICS", "UNSYNCEDLYRICS"} {
				if v, ok := raw[k].(string); ok && strings.TrimSpace(v) != "" {
					text = strings.TrimSpace(v)
					break
				}
			}
		}
	}
	if text == "" {
		return Found{}, false
	}
	if IsLRC(text) {
		return Found{Synced: text, Plain: ToPlain(text), Source: "file"}, true
	}
	return Found{Plain: text, Source: "file"}, true
}

// WriteEmbedded saves text (LRC or plain) into the file's tags, keeping the other tags.
// FLAC: the LYRICS Vorbis comment. MP3: an ID3v2 USLT frame.
func WriteEmbedded(path, text string) error {
	b, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	var out []byte
	switch {
	case bytes.HasPrefix(b, []byte("fLaC")):
		out, err = flacWithLyrics(b, text)
	case strings.EqualFold(filepath.Ext(path), ".mp3"):
		out, err = mp3WithLyrics(b, text)
	default:
		return errors.New("only FLAC and MP3 files can hold lyrics")
	}
	if err != nil {
		return err
	}
	tmp := path + ".kororythm-tmp"
	if err := os.WriteFile(tmp, out, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

// flacWithLyrics rewrites the metadata blocks with LYRICS=text in the Vorbis comment.
func flacWithLyrics(b []byte, text string) ([]byte, error) {
	pos := 4
	type block struct {
		typ  byte
		data []byte
	}
	var blocks []block
	for {
		if pos+4 > len(b) {
			return nil, errors.New("flac: cut-off metadata")
		}
		h := b[pos]
		l := int(b[pos+1])<<16 | int(b[pos+2])<<8 | int(b[pos+3])
		if pos+4+l > len(b) {
			return nil, errors.New("flac: cut-off metadata")
		}
		blocks = append(blocks, block{h & 0x7f, b[pos+4 : pos+4+l]})
		pos += 4 + l
		if h&0x80 != 0 {
			break
		}
	}
	audio := b[pos:]

	vendor := "Kororythm"
	var comments []string
	var kept []block
	for _, bl := range blocks {
		switch bl.typ {
		case 4: // VORBIS_COMMENT
			d := bl.data
			if len(d) >= 4 {
				vl := int(binary.LittleEndian.Uint32(d))
				if 4+vl <= len(d) {
					vendor = string(d[4 : 4+vl])
					p := 4 + vl
					if p+4 <= len(d) {
						n := int(binary.LittleEndian.Uint32(d[p:]))
						p += 4
						for i := 0; i < n && p+4 <= len(d); i++ {
							cl := int(binary.LittleEndian.Uint32(d[p:]))
							p += 4
							if p+cl > len(d) {
								break
							}
							c := string(d[p : p+cl])
							p += cl
							k := strings.ToUpper(strings.SplitN(c, "=", 2)[0])
							if k != "LYRICS" && k != "UNSYNCEDLYRICS" {
								comments = append(comments, c)
							}
						}
					}
				}
			}
		case 1: // PADDING: replaced below
		default:
			kept = append(kept, bl)
		}
	}
	comments = append(comments, "LYRICS="+text)
	var vc bytes.Buffer
	binary.Write(&vc, binary.LittleEndian, uint32(len(vendor)))
	vc.WriteString(vendor)
	binary.Write(&vc, binary.LittleEndian, uint32(len(comments)))
	for _, c := range comments {
		binary.Write(&vc, binary.LittleEndian, uint32(len(c)))
		vc.WriteString(c)
	}
	// STREAMINFO stays first; then the other blocks, the comment, and fresh padding last.
	all := append([]block{}, kept[0])
	all = append(all, kept[1:]...)
	all = append(all, block{4, vc.Bytes()}, block{1, make([]byte, 2048)})
	var out bytes.Buffer
	out.WriteString("fLaC")
	for i, bl := range all {
		if len(bl.data) >= 1<<24 {
			return nil, errors.New("flac: metadata block too big")
		}
		h := bl.typ
		if i == len(all)-1 {
			h |= 0x80
		}
		out.Write([]byte{h, byte(len(bl.data) >> 16), byte(len(bl.data) >> 8), byte(len(bl.data))})
		out.Write(bl.data)
	}
	out.Write(audio)
	return out.Bytes(), nil
}

func syncsafe(b []byte) int {
	return int(b[0]&0x7f)<<21 | int(b[1]&0x7f)<<14 | int(b[2]&0x7f)<<7 | int(b[3]&0x7f)
}

func putSyncsafe(n int) []byte {
	return []byte{byte(n >> 21 & 0x7f), byte(n >> 14 & 0x7f), byte(n >> 7 & 0x7f), byte(n & 0x7f)}
}

// mp3WithLyrics rebuilds the ID3v2 tag (v2.3 or v2.4; a new file gets v2.4) with one USLT
// frame holding text, keeping every other frame.
func mp3WithLyrics(b []byte, text string) ([]byte, error) {
	ver := byte(4)
	var frames []byte
	audio := b
	if len(b) >= 10 && string(b[:3]) == "ID3" {
		ver = b[3]
		if ver != 3 && ver != 4 {
			return nil, errors.New("only ID3v2.3 and v2.4 tags can be edited")
		}
		flags := b[5]
		if flags&0x80 != 0 {
			return nil, errors.New("this MP3's tag uses unsynchronisation, which isn't supported")
		}
		size := syncsafe(b[6:10])
		end := 10 + size
		if flags&0x10 != 0 {
			end += 10
		}
		if end > len(b) {
			return nil, errors.New("id3: cut-off tag")
		}
		body := b[10 : 10+size]
		if flags&0x40 != 0 && len(body) >= 4 { // extended header: skip it
			var ext int
			if ver == 4 {
				ext = syncsafe(body[:4])
			} else {
				ext = int(binary.BigEndian.Uint32(body[:4])) + 4
			}
			if ext > len(body) {
				return nil, errors.New("id3: bad extended header")
			}
			body = body[ext:]
		}
		p := 0
		for p+10 <= len(body) && body[p] != 0 {
			id := string(body[p : p+4])
			var fl int
			if ver == 4 {
				fl = syncsafe(body[p+4 : p+8])
			} else {
				fl = int(binary.BigEndian.Uint32(body[p+4 : p+8]))
			}
			if p+10+fl > len(body) {
				break
			}
			if id != "USLT" {
				frames = append(frames, body[p:p+10+fl]...)
			}
			p += 10 + fl
		}
		audio = b[end:]
	}
	// USLT: encoding, language, empty descriptor, text
	var data bytes.Buffer
	if ver == 4 {
		data.WriteByte(3) // UTF-8
		data.WriteString("eng")
		data.WriteByte(0)
		data.WriteString(text)
	} else {
		data.WriteByte(1) // UTF-16 with BOM
		data.WriteString("eng")
		data.Write([]byte{0xFF, 0xFE, 0, 0})
		data.Write([]byte{0xFF, 0xFE})
		for _, u := range utf16.Encode([]rune(text)) {
			data.Write([]byte{byte(u), byte(u >> 8)})
		}
	}
	var fr bytes.Buffer
	fr.WriteString("USLT")
	if ver == 4 {
		fr.Write(putSyncsafe(data.Len()))
	} else {
		binary.Write(&fr, binary.BigEndian, uint32(data.Len()))
	}
	fr.Write([]byte{0, 0})
	fr.Write(data.Bytes())
	frames = append(frames, fr.Bytes()...)
	frames = append(frames, make([]byte, 1024)...) // padding
	var out bytes.Buffer
	out.Write([]byte{'I', 'D', '3', ver, 0, 0})
	out.Write(putSyncsafe(len(frames)))
	out.Write(frames)
	out.Write(audio)
	return out.Bytes(), nil
}
