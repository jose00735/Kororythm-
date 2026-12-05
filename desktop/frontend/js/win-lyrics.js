// Lyrics window: the playing song's lyrics, time-synced lines lit up as they're sung (click a
// line to jump there). FIND LYRICS searches LRCLIB; SAVE INTO FILE writes them into the
// FLAC / MP3 so every player sees them. Lyrics already inside the file show by themselves.
import { el, textButton, titleBar, resizeGrip, fmt } from "./ui.js";
import { api, cmd, on } from "./bridge.js";

export function lyricsWindow(root) {
  let st = null, pinned = null, tick = { positionMs: 0, at: Date.now(), playing: false }, playingId = "";
  let lastIdx = -2, autoTried = new Set();
  const title = el("div", { class: "ly-title" });
  const sub = el("div", { class: "ly-sub" });
  const msg = el("div", { class: "ly-msg", role: "status" });
  const body = el("div", { class: "lcd ly-body", tabindex: "0" });
  const find = textButton("FIND LYRICS", "Search LRCLIB for this song's lyrics", () => run("find"), "accent");
  const save = textButton("SAVE INTO FILE", "Write these lyrics into the song file (FLAC / MP3 tags)", () => run("save"));
  const follow = textButton("FOLLOW PLAYING", "Show the song that's playing", () => { pinned = null; load(); });

  root.append(titleBar("LYRICS"), el("div", { class: "body ly-wrap" },
    el("div", { class: "ly-head" }, el("div", { class: "ly-meta" }, title, sub)),
    body,
    el("div", { class: "ly-actions" }, find, save, follow, el("span", { class: "spacer" }), msg),
    el("div", { class: "dl-foot" }, el("span", { class: "spacer" }), resizeGrip())));

  const id = () => pinned || playingId || "current";

  async function run(op) {
    msg.textContent = op === "find" ? "Searching LRCLIB…" : "Saving…";
    find.disabled = save.disabled = true;
    try { show(await api(`lyrics/${encodeURIComponent(id())}/${op}`, {})); }
    catch (e) { msg.textContent = String(e.message || e); }
    finally { find.disabled = false; save.disabled = !(st && st.searched && !st.inFile && (st.found.synced || st.found.plain)); }
  }

  async function load() {
    try {
      const s = await api(`lyrics/${encodeURIComponent(id())}`);
      show(s);
      // like Android: search once by itself when a song has nothing yet
      if (s.id && !s.inFile && !s.searched && !autoTried.has(s.id) && !document.hidden) { autoTried.add(s.id); run("find"); }
    } catch { show(null); }
  }

  function show(s) {
    st = s; lastIdx = -2;
    msg.textContent = s?.message || "";
    follow.style.display = pinned ? "" : "none";
    if (!s || !s.id) { title.textContent = "LYRICS"; sub.textContent = ""; body.replaceChildren(hint("Play a song to see its lyrics.")); find.disabled = save.disabled = true; return; }
    title.textContent = s.title || "—";
    sub.textContent = [s.artist, s.inFile ? "lyrics inside the file" : s.found.source && s.found.source !== "none" ? `from ${s.found.source}` : ""].filter(Boolean).join(" · ");
    find.disabled = false;
    save.disabled = !(s.searched && !s.inFile && (s.found.synced || s.found.plain));
    if (s.lines.length) {
      body.replaceChildren(...s.lines.map((l, i) => el("button", { class: "ly-line", "data-i": i, title: `Jump to ${fmt(l.ms)}`, onclick: () => { if (!pinned || pinned === playingId) cmd("seek", { ms: l.ms }); } }, l.text || "♪")));
    } else if (s.found.plain) {
      body.replaceChildren(el("pre", { class: "ly-plain" }, s.found.plain));
    } else if (s.found.instrumental) {
      body.replaceChildren(hint("Instrumental — no lyrics."));
    } else {
      body.replaceChildren(hint("No lyrics yet.\nPress FIND LYRICS to search LRCLIB."));
    }
  }
  const hint = (t) => el("div", { class: "ly-hint" }, t);

  // light up the line being sung
  (function loop() {
    if (st?.lines?.length && (!pinned || pinned === playingId)) {
      const p = tick.playing ? tick.positionMs + (Date.now() - tick.at) : tick.positionMs;
      let i = -1;
      for (let k = 0; k < st.lines.length && st.lines[k].ms <= p + 150; k++) i = k;
      if (i !== lastIdx) {
        lastIdx = i;
        body.querySelectorAll(".ly-line.on").forEach((n) => n.classList.remove("on"));
        const n = body.querySelector(`.ly-line[data-i="${i}"]`);
        if (n) { n.classList.add("on"); n.scrollIntoView({ block: "center", behavior: "smooth" }); }
      }
    }
    requestAnimationFrame(loop);
  })();

  on("tick", (t) => { tick = t; });
  on("state", (s) => { const nid = s.track?.id || ""; if (nid !== playingId) { playingId = nid; if (!pinned) load(); } });
  on("lyricsShow", (d) => { pinned = d.id; load(); });
  load();
  return {};
}
