// Help window (F1): what's new in this version, and where every feature lives, with a
// button that takes you straight there. Opens by itself once after an update.
import { el, textButton, titleBar, resizeGrip } from "./ui.js";
import { api, cmd, winOp } from "./bridge.js";

const open = (name) => () => winOp("open", { name });
const layout = (name) => () => cmd("layout", { name });

// Each topic: where it is, what to do, and an action that goes there.
const TOPICS = [
  { t: "Add your music", tags: "folder library start setup", where: "LIB on the player ▸ Settings ▸ Music folders", steps: ["Press ADD FOLDER… and pick the folder with your FLAC and MP3 files.", "Kororythm watches it and adds new songs by itself. RESCAN reads everything again."], go: ["OPEN LIBRARY", open("library")] },
  { t: "Play, queue and playlists", tags: "queue play next add to end playlist", where: "Library window (LIB or Ctrl+L)", steps: ["Double-click a song to play it with the rest of the list.", "Right-click a song: Play next, Add to end of queue, Add to playlist…, Lyrics…", "Playlist window (PL): drag to reorder, SAVE turns the queue into a playlist."], go: ["OPEN LIBRARY", open("library")] },
  { t: "Layouts and skins", tags: "classic pod media player cover stage skin neon hifi chrome look", where: "The parrot at the top-left of any window, or Ctrl+1 … Ctrl+4", steps: ["Classic: floating Winamp windows. Click any of them and all come to the front.", "Pod: an iPod with a click wheel (drag round it, Enter = centre, Esc = MENU).", "Cover Stage: a phone with cover flow — swipe or scroll the covers, click one to play it.", "Media Player 12: Windows Media Player 12 drawn with its own images (see below).", "Skins: Neon, HiFi, Pod, Chrome Deck (same parrot menu, or Settings)."], go: ["CLASSIC", layout("classic")] },
  { t: "Media Player 12 layout", tags: "windows media player wmp 12 skinlab windows 7 layout look orb", where: "Ctrl+3, the parrot menu ▸ Layout, or the tray icon ▸ Layout ▸ Media Player 12", steps: ["The library window of Windows Media Player 12, with its real buttons, orb and sliders. Kororythm doesn't include Microsoft's images: they come from your own Windows 7.", "Get them once: mount the Windows 7 disk, run Kororythm SkinLab and press Run every step. Kororythm finds Documents\\Kororythm SkinLab by itself (or Organize ▸ Where are the Media Player images? to pick the folder).", "The button at the bottom-right switches to Now Playing (Battery, the player's own visualization; right-click it ▸ Visualizations ▸ Battery for its 25 presets, or album art) and back. Play / Sync / Lyrics are the tabs at the top-right."], go: ["MEDIA PLAYER 12", layout("wmp12")] },
  { t: "Equalizer", tags: "eq bass boost preset", where: "EQ on the player", steps: ["Drag the 10 bands and the preamp; PRESETS has ready curves; BOOST adds fuller bass and treble."], go: ["OPEN EQ", open("eq")] },
  { t: "DJ: transitions, tempo, effects, hot cues", tags: "dj crossfade transition scratch rewind tempo key lock bpm effects echo flanger gate filter cue analysis levelling", where: "DJ on the player, Ctrl+J, or the parrot menu ▸ DJ", steps: ["NEXT SONG: pick how Next changes songs (crossfade, echo out, vinyl brake, rewind, scratch…). Auto-mix does it by itself near the end.", "TEMPO: ±8 %; KEY LOCK keeps the pitch.", "EFFECTS: tap a pad to turn it on; drag FILTER left for low-pass, right for high-pass (double-click resets).", "HOT CUES: click an empty letter to save the spot, click again to jump, right-click to clear.", "ANALYSIS measures BPM and loudness; Volume levelling evens out loud songs."], go: ["OPEN DJ", open("dj")] },
  { t: "Lyrics", tags: "lyrics lrc lrclib karaoke synced save", where: "LYR on the player, Ctrl+K, the parrot menu ▸ Lyrics, or right-click a song ▸ Lyrics…", steps: ["The playing song's lyrics show by themselves (searched once on LRCLIB if the file has none).", "FIND LYRICS searches again; SAVE INTO FILE writes them into the FLAC / MP3 so every player sees them.", "Synced lyrics light up line by line — click a line to jump there."], go: ["OPEN LYRICS", open("lyrics")] },
  { t: "Pair your phone and sync", tags: "phone android sync pair code wifi cable usb itunes", where: "SYNC on the player, Ctrl+Y, Settings ▸ Phone, or the tray icon ▸ Sync with phone", steps: ["Press PAIR A PHONE: a 6-digit code appears.", "On the phone: LIBRARY ▸ ⇅ ▸ pick this PC ▸ type the code. Allow Kororythm in the Windows firewall if asked.", "After that, SYNC on the phone copies songs both ways, playlists and play counts.", "No Wi-Fi? Turn on USB tethering on the phone, or press USE USB CABLE here (needs USB debugging on the phone)."], go: ["OPEN SYNC", open("sync")] },
  { t: "Use your phone as a remote", tags: "remote control phone youtube tv", where: "On the phone: LIBRARY ▸ ⇅ ▸ REMOTE (next to your paired PC)", steps: ["Pair once (see above). Then the phone shows what this PC plays and controls it: play/pause, skip, seek, volume, queue, search and playlists."], go: ["OPEN SYNC", open("sync")] },
  { t: "Download music", tags: "download youtube yt-dlp link mp3", where: "Parrot menu ▸ Downloads, Ctrl+D (Media Player 12: Stream ▸ Downloads…)", steps: ["Paste a link, press FETCH, pick the songs, choose MP3 V0 or 320 and DOWNLOAD.", "Files land in Music\\Kororythm Downloads and appear in the library by themselves."], go: ["OPEN DOWNLOADS", open("downloads")] },
  { t: "Keyboard", tags: "shortcuts keys hotkeys", where: "Any window", steps: ["Space play/pause · F1 this help · Ctrl+L library · Ctrl+J DJ · Ctrl+K lyrics · Ctrl+Y sync · Ctrl+D downloads · Ctrl+1–4 layouts.", "Double-click a title strip to shade a window to one line."], go: null },
];

const WHATS_NEW = {
  version: "2.6",
  items: [
    ["Kororythm for Linux (2.6.0)", "The same windows, skins and docking on Arch Linux. With KoroUITalgias the player follows the desktop: Media Player 12 with the desktop's own Aero frame on Windows 7, the Pod on Cupertino Surf. What you pick instead is remembered for each look; turn it off in Library ▸ Settings. On every system, the player's shaded strip can now be dragged, and opens again with a double-click or its button.", "OPEN SETTINGS", open("library")],
    ["Windows 11 Snap (2.5.3)", "The Media Player 12 window is now a real Windows window: drag it by its title bar to a screen edge or corner to snap it, use Win+arrow keys or Win+Z, and Maximise is Windows' own. Windows you dock beside it still travel with it when you move it.", "TRY IT", layout("wmp12")],
    ["Lighter and steadier (2.5.2)", "The album grid no longer piles up copies of itself while songs arrive (it could take gigabytes of memory), and covers in lists are loaded small. In Media Player 12, the controls float over Now Playing on see-through glass and fade when the mouse rests, moving the window no longer restarts Battery, windows snapped to it move with it, and Next always changes the song. The Pod's MENU and ⏮ ⏭ ⏯ work again.", "TRY IT", layout("wmp12")],
    ["Problem recorder (2.5.1)", "Sync window ▸ RECORD: make the problem happen, then STOP. Everything the sync did (each request, how fast its bytes moved, which transfer stalled) goes to a file in Documents\\Kororythm Logs, and Explorer opens on it, ready to send. The phone has the same button on its Sync screen.", "OPEN SYNC", open("sync")],
    ["Battery comes back (2.5.0)", "Now Playing in the Media Player 12 layout shows Battery, Windows Media Player 12's own visualization, rewritten from wmp.dll at your screen's full resolution: all 25 presets (brightsphere, sepiaswirl, the world…) plus Randomization, with their palettes, shifts and blur. Right-click Now Playing ▸ Visualizations ▸ Battery. The old Prism layout and light show are gone.", "TRY IT", layout("wmp12")],
    ["Sharper Media Player 12 (2.4.2)", "On scaled screens (125 %, 150 %…) every picture is now made at exactly your screen's pixel size from SkinLab's 4x copies, and sits on whole pixels, so nothing is blurred by the browser. The seek bar's blue line now starts where the song does.", null, null],
    ["Real Windows 7 glass (2.4.1)", "The Media Player 12 window is see-through and blurred like Aero: Windows blurs what's behind it, tinted with your own Windows 7 glass colour and streaks. With SkinLab 0.1.8 it also uses Windows 7's real minimise / maximise / close buttons and their glow.", "TRY IT", layout("wmp12")],
    ["Media Player 12 layout", "A new layout that is Windows Media Player 12 — its glass frame, the round play orb, the joined buttons that light up one at a time, the seek and volume sliders — drawn with the player's own images, taken from your Windows 7 with Kororythm SkinLab. Ctrl+3.", "TRY IT", layout("wmp12")],
    ["Faster sync (2.3.2)", "Three songs move at a time, the phone keeps syncing with its screen locked, and it picks the fastest link to this PC by itself (USB tethering, then the USB cable, then Wi-Fi). The Sync window shows the speed and the link.", "OPEN SYNC", open("sync")],
    ["This Help window", "Press F1 anywhere (or the parrot menu ▸ Help) to see where everything is, with buttons that take you there. It opens by itself after each update.", "HOW TO", null],
    ["DJ window", "Transitions, tempo with key lock, effect pads, hot cues and BPM analysis — the Android DJ deck on Windows.", "OPEN DJ", open("dj")],
    ["Lyrics", "Synced lyrics that light up as they're sung, LRCLIB search, and saving them into your files.", "OPEN LYRICS", open("lyrics")],
    ["Phone remote", "Your paired phone can now control this PC's music, like a phone controlling YouTube on a TV.", "OPEN SYNC", open("sync")],
    ["Pairing everywhere", "PAIR A PHONE is now in Settings, on the player (SYNC) and in every layout's menu.", "OPEN SYNC", open("sync")],
    ["Fixes", "Classic windows come to the front together; Cover Stage covers no longer stick to the mouse; no folder is picked for you on a new setup; Settings no longer go blank without folders; the iPod browser lives only in the Pod layout.", null, null],
  ],
};

export function helpWindow(root) {
  let tab = "new", q = "";
  const search = el("input", { class: "path-input help-search", placeholder: "Search help (e.g. lyrics, pair, crossfade)", "aria-label": "Search help",
    oninput: (e) => { q = e.target.value.trim().toLowerCase(); tab = "how"; render(); } });
  const tabs = el("div", { class: "help-tabs", role: "tablist" });
  const main = el("div", { class: "help-main" });
  root.append(titleBar("HELP"), el("div", { class: "body help-body" }, search, tabs, main,
    el("div", { class: "dl-foot" }, el("span", { class: "muted" }, "F1 opens this window from anywhere."), el("span", { class: "spacer" }), resizeGrip())));

  function render() {
    tabs.replaceChildren(...[["new", `WHAT'S NEW IN ${WHATS_NEW.version}`], ["how", "HOW TO"]].map(([id, label]) => {
      const b = textButton(label, label, () => { tab = id; render(); }, "toggle");
      b.classList.toggle("on", tab === id);
      b.setAttribute("role", "tab");
      b.setAttribute("aria-selected", String(tab === id));
      return b;
    }));
    if (tab === "new") {
      main.replaceChildren(...WHATS_NEW.items.map(([t, d, label, run]) => el("section", { class: "help-card" },
        el("h3", {}, t), el("p", {}, d), label ? el("div", { class: "help-go" }, textButton(label, label, run || (() => { tab = "how"; render(); }), "accent")) : null)));
      return;
    }
    const list = TOPICS.filter((x) => !q || (x.t + " " + x.tags + " " + x.where + " " + x.steps.join(" ")).toLowerCase().includes(q));
    main.replaceChildren(...(list.length ? list.map((x) => el("section", { class: "help-card" },
      el("h3", {}, x.t),
      el("p", { class: "help-where" }, el("b", {}, "Where: "), x.where),
      el("ul", {}, x.steps.map((s) => el("li", {}, s))),
      x.go ? el("div", { class: "help-go" }, textButton(x.go[0], x.go[0], x.go[1], "accent")) : null))
      : [el("p", { class: "muted" }, `Nothing matches “${q}”.`)]));
  }
  render();
  return { show(which) { tab = which || "new"; render(); } };
}
