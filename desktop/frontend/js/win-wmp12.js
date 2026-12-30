// Media Player 12 layout: Windows Media Player 12's library window rebuilt with
// the player's own images, which Kororythm SkinLab took from the user's Windows 7
// (Kororythm ships none of them). The images are asked for by the player's own
// resource names, the way its skin did: 4153 is the transport group, 4157 the
// colour map that says which pixel belongs to which button, and so on.
import { el, fmt, artUrl, contextMenu, ask, dragBy } from "./ui.js";
import { cmd, winOp, SHELL, api, on } from "./bridge.js";
import { icon, parrot } from "./icons.js";
import { createBrowser } from "./win-library.js";
import { batteryEngine, PRESETS } from "./battery.js";

// On a scaled screen (125 %, 150 %…) every picture is made at exactly the screen's
// pixel size from SkinLab's 4x Real-ESRGAN copy, so the browser draws it 1:1.
const R = Math.round(devicePixelRatio * 100) / 100;
const SCALE = R > 1.01 ? R : 1;
const img = (n, s = SCALE) => `/api/wmp12/img/${n}${s > 1.01 ? `?d=${s}` : ""}`;
/** Rounds a length to whole screen pixels (a picture between pixels is blurred). */
const snap = (v) => Math.round(v * devicePixelRatio) / devicePixelRatio;
const url = (n, s) => `url("${img(n, s)}")`;

const cache = new Map();
function load(n, s = SCALE) {
  const k = `${n}@${s}`;
  if (!cache.has(k)) cache.set(k, new Promise((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = no; i.src = img(n, s); }));
  return cache.get(k);
}

/** One frame of a horizontal sprite strip (the player keeps button states side by side), as a data URL. */
async function frame(n, count, index) {
  const i = await load(n);
  const w = i.naturalWidth / count, c = document.createElement("canvas");
  c.width = w; c.height = i.naturalHeight;
  c.getContext("2d").drawImage(i, -w * index, 0);
  return c.toDataURL();
}

/**
 * A button group the way the player drew one: one picture per state for the whole
 * group, a colour map saying which button each pixel belongs to, and a glyph on
 * each button. Hovering lights only that button's pixels.
 */
function buttonGroup({ w, h, normal, hover, down, map, buttons, cls = "" }) {
  const box = el("div", { class: `wm-group ${cls}`, style: `width:${w}px;height:${h}px;background-image:${url(normal)}` });
  const parts = {};
  let over = null, pressed = null;
  const colourAt = { data: null, w: 0, h: 0 };
  load(map, 1).then((m) => {
    const c = document.createElement("canvas");
    c.width = m.naturalWidth; c.height = m.naturalHeight;
    const g = c.getContext("2d", { willReadFrequently: true });
    g.drawImage(m, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height);
    Object.assign(colourAt, { data: d.data, w: c.width, h: c.height });
    for (const [key, b] of Object.entries(buttons)) {
      const [r, gg, bb] = [1, 3, 5].map((o) => parseInt(key.slice(o, o + 2), 16));
      // Mask of this button's pixels, and its bounds (to centre the glyph).
      const mask = g.createImageData(c.width, c.height);
      let x0 = 1e9, y0 = 1e9, x1 = -1, y1 = -1;
      for (let y = 0; y < c.height; y++) for (let x = 0; x < c.width; x++) {
        const p = (y * c.width + x) * 4;
        if (Math.abs(d.data[p] - r) < 40 && Math.abs(d.data[p + 1] - gg) < 40 && Math.abs(d.data[p + 2] - bb) < 40) {
          mask.data[p + 3] = 255;
          x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y);
        }
      }
      if (x1 < 0) continue;
      const mc = document.createElement("canvas");
      mc.width = c.width; mc.height = c.height;
      mc.getContext("2d").putImageData(mask, 0, 0);
      const m = `url("${mc.toDataURL()}")`;
      const layer = (pic, kind) => el("div", { class: `wm-layer ${kind}`, style: `background-image:${url(pic)};-webkit-mask-image:${m};mask-image:${m}` });
      if (SHELL) { // Servo has no masks: cut the pictures out beforehand
        for (const [pic, kind] of [[hover, "hov"], [down, "dn"]]) load(pic).then((i) => {
          const cut = document.createElement("canvas");
          cut.width = i.naturalWidth; cut.height = i.naturalHeight;
          const k = cut.getContext("2d");
          k.drawImage(i, 0, 0);
          k.globalCompositeOperation = "destination-in";
          k.drawImage(mc, 0, 0, cut.width, cut.height);
          parts[key][kind].style.backgroundImage = `url("${cut.toDataURL()}")`;
        }).catch(() => {});
      }
      const part = { ...b, hov: layer(hover, "hov"), dn: layer(down, "dn"), glyph: el("div", { class: "wm-glyph" }), glyphName: null };
      const sx = w / c.width, sy = h / c.height;
      part.cx = ((x0 + x1 + 1) / 2) * sx; part.cy = ((y0 + y1 + 1) / 2) * sy;
      parts[key] = part;
      box.append(part.hov, part.dn, part.glyph);
      if (b.glyph) setGlyph(key, b.glyph);
    }
  }).catch(() => {});
  function keyAt(e) {
    if (!colourAt.data) return null;
    const r = box.getBoundingClientRect();
    const x = Math.floor(((e.clientX - r.left) / r.width) * colourAt.w), y = Math.floor(((e.clientY - r.top) / r.height) * colourAt.h);
    if (x < 0 || y < 0 || x >= colourAt.w || y >= colourAt.h) return null;
    const p = (y * colourAt.w + x) * 4, d = colourAt.data;
    for (const k of Object.keys(parts)) {
      const [r2, g2, b2] = [1, 3, 5].map((o) => parseInt(k.slice(o, o + 2), 16));
      if (Math.abs(d[p] - r2) < 40 && Math.abs(d[p + 1] - g2) < 40 && Math.abs(d[p + 2] - b2) < 40) return k;
    }
    return null;
  }
  const paint = () => {
    for (const [k, p] of Object.entries(parts)) {
      p.hov.classList.toggle("on", over === k && pressed !== k);
      p.dn.classList.toggle("on", pressed === k);
    }
    box.style.cursor = over ? "default" : "";
    box.title = over ? parts[over].title || "" : "";
    buttonsOver(over && parts[over]);
  };
  let buttonsOver = () => {};
  box.addEventListener("pointermove", (e) => { const k = keyAt(e); if (k !== over) { over = k; paint(); } });
  box.addEventListener("pointerleave", () => { over = null; pressed = null; paint(); });
  box.addEventListener("pointerdown", (e) => { if (e.button === 0) { pressed = keyAt(e); paint(); } });
  box.addEventListener("pointerup", (e) => {
    const k = keyAt(e);
    if (k && k === pressed) parts[k].onclick?.(e);
    pressed = null; paint();
  });
  function setGlyph(key, name) {
    const p = parts[key];
    if (!p) { buttons[key].glyph = name; return; }
    if (p.glyphName === name) return;
    p.glyphName = name;
    load(name, 1).then((i) => {
      p.glyph.style.cssText = `width:${i.naturalWidth}px;height:${i.naturalHeight}px;left:${snap(p.cx - i.naturalWidth / 2)}px;top:${snap(p.cy - i.naturalHeight / 2)}px;background-image:${url(name)}`;
    }).catch(() => {});
  }
  return { el: box, setGlyph, onOver: (f) => { buttonsOver = f; }, part: (k) => parts[k] };
}

/** The player's slider: a track picture, a fill, and a thumb with hover/pressed pictures. */
function wmSlider({ cls, track, fill, thumbs, thumbW, height, onInput, onChange, title, hideThumb = false, nine = 0 }) {
  // nine: the track and fill pictures have rounded ends this wide, kept as they are while the middle stretches
  const pic = (n) => nine ? `border-style:solid;border-width:0 ${nine}px;border-image:${url(n)} 0 ${nine * SCALE} fill / 0 ${nine}px stretch` : `background-image:${url(n)}`;
  const t = el("div", { class: "wm-track", style: pic(track) });
  const f = fill ? el("div", { class: "wm-fill", style: pic(fill) }) : null;
  const th = el("div", { class: "wm-thumb", style: `width:${thumbW}px;height:${height}px;background-image:${url(thumbs[0])}` });
  const box = el("div", { class: `wm-slider ${cls} ${hideThumb ? "hide-thumb" : ""}`, title, role: "slider", tabindex: "0", "aria-label": title, style: `height:${height}px` }, t, f, th);
  let v = 0, drag = false, moveRaf = 0, moveX = 0;
  for (const n of thumbs) load(n).catch(() => {}); // decoded before the first hover/press, so no flash
  const set = (x) => {
    v = Math.max(0, Math.min(1, x));
    const W = box.clientWidth - thumbW;
    th.style.left = `${snap(v * W)}px`;
    if (f) f.style.width = `${Math.max(2 * nine, snap(v * W + thumbW / 2))}px`;
    if (f) f.style.visibility = v > 0.001 ? "visible" : "hidden";
    box.setAttribute("aria-valuenow", String(Math.round(v * 100)));
  };
  const at = (e) => { const r = box.getBoundingClientRect(); return (e.clientX - r.left - thumbW / 2) / (r.width - thumbW); };
  box.addEventListener("pointerenter", () => { if (!drag) th.style.backgroundImage = url(thumbs[1]); });
  box.addEventListener("pointerleave", () => { if (!drag) th.style.backgroundImage = url(thumbs[0]); });
  box.addEventListener("pointerdown", (e) => {
    drag = true; box.classList.add("dragging"); box.setPointerCapture(e.pointerId);
    th.style.backgroundImage = url(thumbs[2] || thumbs[1]);
    set(at(e)); onInput?.(v);
  });
  // One update per frame while dragging (pointer events come faster than the screen draws).
  box.addEventListener("pointermove", (e) => {
    if (!drag) return;
    moveX = at(e);
    if (!moveRaf) moveRaf = requestAnimationFrame(() => { moveRaf = 0; if (drag) { set(moveX); onInput?.(v); } });
  });
  const release = (e) => {
    if (!drag) return;
    if (moveRaf) { cancelAnimationFrame(moveRaf); moveRaf = 0; }
    if (e?.clientX != null) set(at(e));
    drag = false; box.classList.remove("dragging"); th.style.backgroundImage = url(thumbs[1]); onChange?.(v);
  };
  box.addEventListener("pointerup", release);
  box.addEventListener("pointercancel", () => release());
  box.addEventListener("keydown", (e) => {
    const d = e.key === "ArrowRight" ? 0.02 : e.key === "ArrowLeft" ? -0.02 : 0;
    if (d) { e.preventDefault(); set(v + d); onInput?.(v); onChange?.(v); }
  });
  new ResizeObserver(() => set(v)).observe(box);
  return { el: box, set: (x) => { if (!drag) set(x); }, dragging: () => drag };
}

/** A push/toolbar button whose look is one frame of the player's sprite, stretched by its edges. */
function spriteButton(sprite, count, label, onclick, { cls = "", hoverFrame = 1, downFrame = 2, edge = 4, title } = {}) {
  const b = el("button", { class: `wm-sbtn ${cls}`, title: title || label, onclick }, label);
  Promise.all([frame(sprite, count, hoverFrame), frame(sprite, count, downFrame)]).then(([h, d]) => {
    b.style.setProperty("--hov", `url("${h}")`);
    b.style.setProperty("--dn", `url("${d}")`);
    b.style.setProperty("--edge", `${edge * SCALE}`);
    b.style.setProperty("--edgepx", `${edge}px`);
  }).catch(() => {});
  return b;
}

const NAV = [
  ["now", "Now Playing", "29718"],
  ["-", "Library", "29737"],
  ["playlists", "Playlists", "29732"],
  ["-", "Music", "29711"],
  ["artists", "Artist", "29714"],
  ["albums", "Album", "29710"],
  ["songs", "Songs", "29720"],
  ["genres", "Genre", "29717"],
  ["decades", "Year", "29730"],
  ["-", "Kororythm", "29774"],
  ["settings", "Settings", "29712"],
];

export function wmp12Window(root) {
  let st = null;
  let tick = { positionMs: 0, durationMs: 0, playing: false, at: Date.now() };
  let view = "lib"; // or "now"
  let tab = "play";
  let packFound = false;
  const saved = (k, d) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
  const save = (k, v) => { try { localStorage.setItem(k, v); } catch { /* private window */ } };
  let vizMode = saved("wmp12.viz", "battery");
  if (!["none", "art", "battery"].includes(vizMode)) vizMode = "battery";
  let batteryPick = saved("wmp12.battery", "Randomization");
  let levels = null, levelsAt = 0;
  const history = [];

  // ---- caption (glass) ----
  const capMin = el("button", { class: "wm-cap min", title: "Minimise", "aria-label": "Minimise", onclick: () => winOp("minimize") }, el("i"));
  const capMax = el("button", { class: "wm-cap max", title: "Maximise", "aria-label": "Maximise", onclick: () => toggleMax() }, el("i"));
  const capClose = el("button", { class: "wm-cap close", title: "Close", "aria-label": "Quit Kororythm", onclick: () => winOp("quit") }, el("i"));
  const capGlow = el("div", { class: "wm-capglow" });
  const capBtns = el("div", { class: "wm-capbtns" }, capGlow, capMin, capMax, capClose);
  const caption = el("div", { class: "wm-caption" },
    el("span", { class: "wm-app", html: parrot }),
    el("span", { class: "wm-title" }, "Kororythm"),
    el("span", { class: "spacer" }),
    capBtns);
  // Inside the app the caption and the address row are a real Windows title bar
  // (--wails-draggable in wmp12.css): Windows moves the window itself, so Windows
  // 11 Snap works — drag to an edge or a corner, Win+arrow keys, Win+Z — and
  // Maximise is Windows' own. In a plain browser (developer server) the page drags it.
  dragBy(caption, "", { native: true });
  function toggleMax() { winOp("maximize"); }
  const maxed = () => innerWidth >= screen.availWidth - 2 && innerHeight >= screen.availHeight - 2;
  addEventListener("resize", () => setCapGlyph(capMax, maxed() ? "restore" : "max"));
  caption.addEventListener("dblclick", (e) => { if (!e.target.closest("button")) toggleMax(); });

  // ---- address row (glass): back/forward, breadcrumb, Play/Sync/Lyrics tabs ----
  const back = el("button", { class: "wm-nav back", title: "Back", "aria-label": "Back", onclick: () => goBack() });
  const fwd = el("button", { class: "wm-nav fwd", title: "Forward", "aria-label": "Forward", onclick: () => goFwd() });
  const crumbBar = el("div", { class: "wm-crumbs" });
  const tabs = el("div", { class: "wm-tabs", role: "tablist" });
  const TABS = [["play", "Play"], ["sync", "Sync"], ["lyrics", "Lyrics"]];
  function renderTabs() {
    tabs.replaceChildren(...TABS.map(([id, label]) => el("button", {
      class: `wm-tab ${tab === id && !paneHidden ? "on" : ""}`, role: "tab", "aria-selected": String(tab === id),
      onclick: () => {
        if (id === "play") { paneHidden = tab === "play" ? !paneHidden : false; tab = "play"; listPane.hidden = paneHidden; renderTabs(); return; }
        winOp("toggle", { name: id });
      },
    }, label)));
  }
  let paneHidden = false;
  const address = el("div", { class: "wm-address" }, el("div", { class: "wm-backfwd" }, back, fwd), crumbBar, tabs);
  dragBy(address, "", { native: true });

  // ---- command bar ----
  let searchT = 0;
  const search = el("input", {
    class: "wm-search", type: "search", placeholder: "Search", "aria-label": "Search the library",
    oninput: (e) => { clearTimeout(searchT); searchT = setTimeout(() => { if (e.target.value.trim()) { go("songs", true); browser.search(e.target.value.trim()); } }, 200); },
  });
  const searchBtn = el("button", { class: "wm-search-btn", title: "Search", "aria-label": "Search", onclick: () => search.focus() });
  frame("WW_SEARCH_PNG", 3, 0).then((f) => searchBtn.style.backgroundImage = `url("${f}")`).catch(() => {});
  const menus = {
    organize: () => [
      { label: "Manage libraries: add a music folder…", run: () => api("lib/folders", { pick: true }).catch(() => go("settings")) },
      { label: "Rescan music folders", run: () => api("lib/scan", {}) },
      "-",
      { label: "Layout: Classic", run: () => cmd("layout", { name: "classic" }) },
      { label: "Layout: Pod", run: () => cmd("layout", { name: "pod" }) },
      { label: "Layout: Cover Stage", run: () => cmd("layout", { name: "cover" }) },
      "-",
      { label: "Where are the Media Player images?…", run: () => showPackInfo(true) },
      { label: "Options…", run: () => go("settings") },
    ],
    stream: () => [
      { label: "Pair a phone / Sync…  (Ctrl+Y)", run: () => winOp("open", { name: "sync" }) },
      { label: "Use the phone as a remote control…", run: () => winOp("open", { name: "sync" }) },
      { label: "Downloads…  (Ctrl+D)", run: () => winOp("open", { name: "downloads" }) },
    ],
    create: () => [
      { label: "Create playlist from the Now Playing list…", run: saveList },
    ],
    tools: () => [
      { label: "DJ…  (Ctrl+J)", run: () => winOp("open", { name: "dj" }) },
      { label: "Lyrics…  (Ctrl+K)", run: () => winOp("open", { name: "lyrics" }) },
      { label: "Help & what's new  (F1)", run: () => winOp("open", { name: "help" }) },
      { label: "About Kororythm", run: async () => { const a = await api("about"); ask(`Kororythm for Windows ${a.version}\nFLAC and MP3 player · GPL-3.0\n\nThe Media Player 12 look uses images from your own Windows 7, taken with Kororythm SkinLab.`, { ok: "OK" }); } },
    ],
  };
  const menuBtn = (label, key) => {
    const b = spriteButton("WMP_TOOLBARBUTTON_PNG", 3, el("span", {}, label, el("span", { class: "wm-dd" })), (e) => {
      const r = e.currentTarget.getBoundingClientRect();
      contextMenu(r.left, r.bottom + 1, menus[key]());
    }, { cls: "wm-tb", edge: 3, title: label });
    return b;
  };
  const commandBar = el("div", { class: "wm-command" },
    menuBtn("Organize", "organize"), menuBtn("Stream", "stream"), menuBtn("Create playlist", "create"), menuBtn("Tools", "tools"),
    el("span", { class: "spacer" }),
    el("label", { class: "wm-searchbox" }, search, searchBtn),
    spriteButton("WMP_TOOLBARBUTTON_PNG", 3, el("span", { class: "wm-help" }, "?"), () => winOp("open", { name: "help" }), { cls: "wm-tb", edge: 3, title: "Help (F1)" }));

  // ---- navigation pane ----
  const tree = el("nav", { class: "wm-tree", "aria-label": "Navigation" });
  let curNav = "albums";
  function renderTree() {
    tree.replaceChildren(...NAV.map(([id, label, ic]) => id === "-"
      ? el("div", { class: "wm-node head" }, el("span", { class: "wm-ic", style: `background-image:${url(ic, 1)}` }), label)
      : el("button", { class: `wm-node ${curNav === id && (view === "now") === (id === "now") ? "on" : ""} ${id === "now" ? "np" : ""}`, onclick: () => (id === "now" ? setView("now") : go(id)) },
        el("span", { class: "wm-ic", style: `background-image:${url(ic, 1)}` }), label)));
  }

  // ---- library ----
  const main = el("div", { class: "lib-main" });
  const crumbs = el("div", { class: "lib-crumbs", hidden: true });
  const browser = createBrowser({ main, crumbs, onSection: (s, q) => { curNav = q ? "" : s; renderTree(); renderCrumbs(s, q); } });
  new MutationObserver(() => renderCrumbs(curNav)).observe(crumbs, { childList: true, subtree: true, characterData: true });
  const libPane = el("div", { class: "wm-lib" }, crumbs, main);
  function renderCrumbs(s, q) {
    const title = crumbs.querySelector(".crumb-title")?.textContent || "";
    const label = NAV.find(([id]) => id === s)?.[1];
    const parts = view === "now" ? ["Now Playing"] : ["Library", ...(q ? ["Search results"] : label ? ["Music", label] : []), ...(title && title !== label && !q ? [title] : [])];
    crumbBar.replaceChildren(el("span", { class: "wm-crumb-ic", style: `background-image:${url(view === "now" ? "29718" : "29711", 1)}` }),
      ...parts.flatMap((p, i) => [el("span", { class: "wm-crumb-sep" }, "▸"), el("button", { class: "wm-crumb", onclick: () => crumbClick(i, parts) }, p)]));
    back.disabled = !history.length && !crumbs.querySelector(".crumb-back");
  }
  function crumbClick(i, parts) {
    if (parts[0] === "Now Playing") return;
    if (i === 0) go("albums");
    else if (i === 1) go("artists");
    else if (i === 2 && parts.length > 3) crumbs.querySelector(".crumb-back")?.click();
  }
  const fwdStack = [];
  function go(id, keep) {
    if (view === "now") setView("lib", true);
    if (!keep) search.value = "";
    history.push(curNav); fwdStack.length = 0;
    browser.go(id);
  }
  function goBack() {
    if (view === "now") return setView("lib");
    const b = crumbs.querySelector(".crumb-back");
    if (b) return b.click();
    const prev = history.pop();
    if (prev) { fwdStack.push(curNav); browser.go(prev); }
  }
  function goFwd() { const n = fwdStack.pop(); if (n) { history.push(curNav); browser.go(n); } }

  // ---- list pane ("Play" tab): the Now Playing list ----
  const listArt = el("div", { class: "wm-listart" });
  const listTitle = el("div", { class: "wm-listtitle" });
  const listRows = el("div", { class: "wm-listrows", role: "listbox", "aria-label": "Now Playing list" });
  const listFoot = el("div", { class: "wm-listfoot" });
  const listPane = el("aside", { class: "wm-listpane" },
    el("div", { class: "wm-listbar" },
      spriteButton("WMP_TOOLBARBUTTON_PNG", 3, "Save list", saveList, { cls: "wm-tb", edge: 3 }),
      spriteButton("WMP_TOOLBARBUTTON_PNG", 3, "Clear list", () => cmd("clear"), { cls: "wm-tb", edge: 3 })),
    el("div", { class: "wm-listhead" }, listArt, listTitle),
    el("div", { class: "wm-listsep" }),
    listRows, listFoot);
  async function saveList() {
    if (!st?.queue?.length) return;
    const n = await ask("Save the Now Playing list as", { input: true, ok: "SAVE" });
    if (n) api("playlists", { name: n, ids: st.queue.map((q) => q.id) });
  }
  function renderList() {
    const q = st?.queue || [];
    listTitle.replaceChildren(el("div", { class: "wm-lt1" }, q.length ? (st.source || "Unsaved list") : "Unsaved list"),
      el("div", { class: "wm-lt2" }, q.length ? `${q.length} item${q.length === 1 ? "" : "s"}` : "Drag items here to create a playlist"));
    listRows.replaceChildren(...q.map((t, i) => {
      const r = el("div", { class: `wm-lrow ${i === st.cur ? "cur" : ""}`, role: "option", title: `${t.title} — ${t.artist || ""}` },
        el("span", { class: "wm-lr-t" }, t.title), el("span", { class: "wm-lr-d" }, fmt(t.durationMs)));
      r.addEventListener("dblclick", () => cmd("playAt", { i }));
      r.addEventListener("contextmenu", (e) => contextMenu(e.clientX, e.clientY, [
        { label: "Play", run: () => cmd("playAt", { i }) },
        { label: "Move up", run: () => cmd("move", { i, j: Math.max(0, i - 1) }) },
        { label: "Move down", run: () => cmd("move", { i, j: Math.min(q.length - 1, i + 1) }) },
        "-", { label: "Remove from list", run: () => cmd("remove", { i }) },
      ]));
      return r;
    }));
    const ms = q.reduce((s, t) => s + (t.durationMs || 0), 0);
    listFoot.textContent = q.length ? `${q.length} item${q.length === 1 ? "" : "s"}, ${Math.round(ms / 60000)} minutes` : "";
    listRows.querySelector(".cur")?.scrollIntoView({ block: "nearest" });
  }

  // ---- Now Playing view: Battery (or the album art) ----
  const viz = el("canvas", { class: "wm-viz", "aria-hidden": "true" });
  const npArt = el("div", { class: "wm-npart" });
  const npInfo = el("div", { class: "wm-npinfo" });
  const npTitle = el("div", { class: "wm-nptitle" });
  const npSwitch = el("button", { class: "wm-npswitch", title: "Switch to Library", "aria-label": "Switch to Library", style: `background-image:${url("4190")}`, onclick: () => setView("lib") });
  const nowPane = el("div", { class: "wm-now", hidden: true }, viz, npArt, npInfo, npTitle, npSwitch);
  nowPane.addEventListener("contextmenu", (e) => contextMenu(e.clientX, e.clientY, [
    { label: "Show list", run: () => { setView("lib"); paneHidden = false; listPane.hidden = false; renderTabs(); } },
    { label: "Full screen", run: () => toggleMax() },
    "-",
    { label: `${st?.shuffle ? "✓ " : ""}Shuffle`, run: () => cmd("shuffle", { on: !st?.shuffle }) },
    { label: `${st?.repeat !== "off" ? "✓ " : ""}Repeat`, run: () => cmd("repeat") },
    "-",
    { label: "Visualizations", sub: [
      { label: `${vizMode === "none" ? "● " : ""}No visualization`, run: () => setViz("none") },
      { label: `${vizMode === "art" ? "● " : ""}Album art`, run: () => setViz("art") },
      "-",
      { label: `${vizMode === "battery" ? "● " : ""}Battery`, sub: [
        { label: `${vizMode === "battery" && batteryPick === "Randomization" ? "● " : ""}Randomization`, run: () => pickBattery("Randomization") },
        ...PRESETS.map((p) => ({ label: `${vizMode === "battery" && batteryPick === p.name ? "● " : ""}${p.name}`, run: () => pickBattery(p.name) })),
      ] },
    ] },
    "-",
    { label: "Lyrics…", run: () => winOp("open", { name: "lyrics" }) },
    { label: "More options…", run: () => { setView("lib"); go("settings"); } },
    { label: "Help with playback…", run: () => winOp("open", { name: "help" }) },
  ]));
  nowPane.addEventListener("dblclick", () => toggleMax());
  const applyViz = () => { nowPane.dataset.viz = vizMode; };
  function setViz(m) { vizMode = m; save("wmp12.viz", m); applyViz(); }
  applyViz();

  const body = el("div", { class: "wm-body" }, tree, el("div", { class: "wm-centre" }, libPane, nowPane), listPane);

  // ---- transport bar (glass) ----
  const seek = wmSlider({ cls: "wm-seek", track: "4159", fill: "3881", thumbs: ["3883", "3884", "3884"], thumbW: 16, height: 9, title: "Seek", hideThumb: true, nine: 5,
    onChange: (v) => seekTo(Math.round(v * (tick.durationMs || 0))) });
  // After a seek the next few position ticks can still carry the old place; the
  // bar used to jump back there and forward again (the blink). Move at once and
  // trust only ticks near the new place for a moment.
  let seekHold = 0, seekMs = 0;
  function seekTo(ms) {
    seekMs = ms; seekHold = performance.now() + 1200;
    tick = { ...tick, positionMs: ms, at: Date.now() };
    cmd("seek", { ms });
  }
  const staleTick = (posMs) => performance.now() < seekHold && Math.abs(posMs - seekMs) > 1500;
  const vol = wmSlider({ cls: "wm-vol", track: "5240", thumbs: ["3885", "3886", "3887"], thumbW: 14, height: 23, title: "Volume", onInput: (v) => cmd("volume", { v }) });
  const shuffle = buttonGroup({ w: 25, h: 25, normal: "4723", hover: "4724", down: "4725", map: "4726", buttons: { "#ff0000": { title: "Turn shuffle on", glyph: "4175", onclick: () => cmd("shuffle", { on: !st?.shuffle }) } } });
  const repeat = buttonGroup({ w: 25, h: 25, normal: "4723", hover: "4724", down: "4725", map: "4726", buttons: { "#ff0000": { title: "Turn repeat on", glyph: "4177", onclick: () => cmd("repeat") } } });
  const playGlow = el("div", { class: "wm-glow", style: `background-image:${url("4160")}` });
  const transport = buttonGroup({ w: 182, h: 51, normal: "4153", hover: "4154", down: "4155", map: "4157", cls: "wm-transport",
    buttons: {
      "#ff0000": { title: "Stop", glyph: "4179", onclick: () => cmd("stop") },
      "#00ffff": { title: "Previous", glyph: "4168", onclick: () => cmd("prev") },
      "#00ff00": { title: "Play", glyph: "4162", onclick: () => cmd("toggle") },
      "#0000ff": { title: "Next", glyph: "4166", onclick: () => cmd("next") },
    } });
  transport.el.append(playGlow);
  transport.onOver((p) => {
    const on = !!p && p.glyph === playPart()?.glyph;
    if (on) Object.assign(playGlow.style, { left: `${p.cx - 26}px`, top: `${p.cy - 26}px` });
    playGlow.classList.toggle("on", on);
  });
  const playPart = () => transport.part("#00ff00");
  const mute = buttonGroup({ w: 25, h: 25, normal: "4723", hover: "4724", down: "4725", map: "4726",
    buttons: {
      "#ff0000": { title: "Mute", glyph: "5247", onclick: () => { muted = !muted; if (muted) { lastVol = st?.volume || 0.8; cmd("volume", { v: 0 }); } else cmd("volume", { v: lastVol || 0.8 }); } },
    } });
  let muted = false, lastVol = 0.8;
  const modeBtn = buttonGroup({ w: 25, h: 25, normal: "4723", hover: "4724", down: "4725", map: "4726", buttons: { "#ff0000": { title: "Switch to Now Playing", glyph: "4191", onclick: () => setView(view === "now" ? "lib" : "now") } } });
  const meta = el("div", { class: "wm-meta" });
  const time = el("button", { class: "wm-time", title: "Elapsed / remaining", onclick: () => { remaining = !remaining; } });
  let remaining = false;
  // The player's own capsule (2164) with the buttons placed on it where it has room for them.
  const place = (e, x, w, h) => { e.style.left = `${x}px`; e.style.top = `${34 - h / 2}px`; e.classList.add("wm-at"); return e; };
  const capsule = el("div", { class: "wm-capsule", style: `background-image:${url("2164")}` },
    place(shuffle.el, 110, 25, 25), place(repeat.el, 135, 25, 25),
    place(transport.el, 171, 182, 51),
    place(mute.el, 354, 25, 25), place(vol.el, 391, 80, 23));
  const transBar = el("div", { class: "wm-transbar" },
    seek.el,
    el("div", { class: "wm-transrow" },
      el("div", { class: "wm-left" }, el("div", { class: "wm-metawrap" }, meta, time)),
      capsule,
      el("div", { class: "wm-right" }, modeBtn.el)));

  // ---- missing images note ----
  const packNote = el("div", { class: "wm-packnote", hidden: true });
  function showPackInfo(force) {
    api("wmp12").then((s) => {
      packFound = s.found;
      root.classList.toggle("no-pack", !s.found);
      applyFrame(s);
      if (s.found && !force) { packNote.hidden = true; return; }
      packNote.hidden = false;
      packNote.replaceChildren(el("div", { class: "wm-pn-box" },
        el("div", { class: "wm-pn-t" }, s.found ? "Media Player 12 images" : "The Media Player 12 images aren't here yet"),
        el("p", {}, s.found
          ? `Kororythm is using the images in ${s.dir}.`
          : "This layout draws Windows Media Player 12 with the player's own images, taken from your Windows 7 with Kororythm SkinLab. Kororythm doesn't include Microsoft's images."),
        s.found ? null : el("ol", {},
          ...(SHELL ? [
            "On Windows, run Kororythm SkinLab with your Windows 7 disk and press “Run every step”.",
            "Here, open that Windows disk in the file manager so it is mounted.",
            "Press “Look again”: Kororythm finds Documents\\Kororythm SkinLab on it and copies the images.",
          ] : [
            "Mount your Windows 7 disk so it has a drive letter.",
            "Run Kororythm SkinLab and press “Run every step”.",
            "Come back here: Kororythm looks in Documents\\Kororythm SkinLab by itself.",
          ]).map((t) => el("li", {}, t))),
        s.found || !s.looked?.length ? null : el("div", { class: "wm-pn-looked" }, `Looked in: ${s.looked.join(" · ")}`),
        el("div", { class: "wm-pn-row" },
          el("button", { class: "wm-pbtn", onclick: () => api("wmp12/folder", { pick: true }).then(() => location.reload()) }, "Choose the SkinLab folder…"),
          s.found ? el("button", { class: "wm-pbtn", onclick: () => { packNote.hidden = true; } }, "OK") : el("button", { class: "wm-pbtn", onclick: () => cmd("layout", { name: "classic" }) }, "Use Classic instead"),
          el("button", { class: "wm-pbtn", onclick: () => location.reload() }, "Look again"))));
    }).catch(() => {});
  }

  // ---- the Windows 7 frame: real caption buttons and glass (from aero.msstyles) ----
  const DPI = devicePixelRatio > 1.75 ? 192 : devicePixelRatio > 1.37 ? 144 : devicePixelRatio > 1.12 ? 120 : 96;
  let aero = null;
  const frameEl = () => root.querySelector(".wm-frame");
  function setCapGlyph(btn, kind) {
    if (!aero) return;
    const g = `glyph-${kind}-${DPI}`;
    const part = aero.parts.find((p) => p.name === g);
    if (!part) return;
    const w = (part.rect[2] - part.rect[0]) * 96 / DPI, h = ((part.rect[3] - part.rect[1]) / part.frames) * 96 / DPI;
    const i = btn.querySelector("i");
    i.style.cssText = `width:${w}px;height:${h}px`;
    for (const [k, f] of [["n", 0], ["h", 1], ["p", 2]]) i.style.setProperty(`--g${k}`, `url("${img(`${g}-${f}`, 1)}")`);
  }
  /** Draws the glass of the desktop's own title bar on below it: the same colour, and its streaks and light without a break. */
  function carryOn(glass, full) {
    const f = frameEl();
    removeEventListener("focus", root.glassy); removeEventListener("blur", root.glassy);
    root.classList.toggle("carried", !!glass);
    if (!glass) { root.glassy = null; return; }
    const { width, lean, rows } = glass.streaks, rgb = parseInt(glass.color.slice(1), 16), slant = Math.sqrt(1 + lean * lean);
    // The lines lean, so the gradient runs at a right angle to them. It starts at the lower left corner of its box: a box
    // of the right height, twice the pattern or more, makes that the corner of the window's frame.
    const stops = rows.map(([at, grey, a]) => `rgba(${grey},${grey},${grey},${a}) ${(at / slant).toFixed(2)}px`).join(",");
    const lines = `repeating-linear-gradient(${(Math.atan2(1, lean) * 180 / Math.PI).toFixed(3)}deg,${stops})`;
    let front = document.hasFocus();
    root.glassy = (e) => {
      if (e?.type) front = e.type === "focus"; // document.hasFocus() comes too late in Servo, and it takes the window for the screen
      else if (e) full = e.full;
      const high = (2 * width - (full ? glass.titleMaximized * lean : glass.title * lean - glass.side)) / lean;
      const alpha = (front ? glass.active : glass.inactive) + (full ? glass.maximized : 0), white = front ? 0.62 : 0.5;
      f.style.setProperty("--carried", `${lines}, ` + (full ? "" : `linear-gradient(90deg, rgba(255,255,255,${white * 0.5}), rgba(255,255,255,${white * 0.42}) 6px, rgba(255,255,255,0) 34px), `)
        + `linear-gradient(rgba(${rgb >> 16},${(rgb >> 8) & 255},${rgb & 255},${alpha}), rgba(${rgb >> 16},${(rgb >> 8) & 255},${rgb & 255},${alpha}))`);
      f.style.setProperty("--carried-size", `6000px ${high.toFixed(2)}px, ${full ? "" : "34px 100%, "}100% 100%`);
    };
    root.glassy();
    addEventListener("focus", root.glassy); addEventListener("blur", root.glassy);
  }
  function applyFrame(s) {
    root.classList.toggle("glass", !!s.glass);
    if (s.aero && !aero) api("wmp12/aero").then((a) => {
      aero = a;
      root.classList.add("aero");
      const c = a.colorization || {};
      // Windows 7 mixed the glass from the blurred background, the colour and the afterglow.
      const rgb = (v) => [(v >>> 16) & 255, (v >>> 8) & 255, v & 255];
      const cb = c.color_balance ?? 8, ab = c.afterglow_balance ?? 43;
      const [r1, g1, b1] = rgb(c.color ?? 0x6b74b8fc), [r2, g2, b2] = rgb(c.afterglow ?? 0x6b74b8fc);
      const mix = (x, y) => Math.round((x * cb + y * ab) / Math.max(1, cb + ab));
      const f = frameEl();
      f.style.setProperty("--tint", `rgba(${mix(r1, r2)},${mix(g1, g2)},${mix(b1, b2)},${Math.min(0.85, ((cb + ab) / 100) * 0.8).toFixed(2)})`);
      f.style.setProperty("--reflection", `url("${img("glass-reflection", 1)}")`);
      for (const [btn, part] of [[capMin, "caption-min"], [capMax, "caption-max"], [capClose, "caption-close"]]) {
        const p = a.parts.find((x) => x.name === part);
        if (!p) continue;
        const [l, r, t, b] = p.sizing || [12, 12, 6, 8];
        btn.style.borderImageSlice = `${t} ${r} ${b} ${l} fill`;
        btn.style.borderWidth = `${t}px ${r}px ${b}px ${l}px`;
        for (const [k, i] of [["n", 0], ["h", 1], ["p", 2]]) btn.style.setProperty(`--b${k}`, `url("${img(`${part}-${i}`, 1)}")`);
      }
      setCapGlyph(capMin, "min"); setCapGlyph(capMax, restore ? "restore" : "max"); setCapGlyph(capClose, "close");
      capGlow.style.setProperty("--glow-caption", `url("${img("glow-caption", 1)}")`);
      capGlow.style.setProperty("--glow-close", `url("${img("glow-close", 1)}")`);
    }).catch(() => {});
  }
  for (const b of [capMin, capMax, capClose]) {
    b.addEventListener("pointerenter", () => {
      if (!aero) return;
      capGlow.className = `wm-capglow on ${b === capClose ? "close" : ""}`;
      capGlow.style.left = `${b.offsetLeft + b.offsetWidth / 2}px`;
    });
    b.addEventListener("pointerleave", () => { capGlow.className = "wm-capglow"; });
  }

  const client = el("div", { class: "wm-client", style: `--libbg:${url("LIBRARY_BACKGROUND7_PNG", 1)}` }, commandBar, body, transBar);
  // On Linux the title bar, its buttons and the borders are the desktop's own: with
  // KoroUITalgias' Windows 7 those are Aero. The glass below them still moves the window.
  if (SHELL) {
    root.classList.add("native");
    const look = () => api("look/glass").then(({ glass, full }) => carryOn(glass, full)).catch(() => {});
    look(); on("look", look);
    on("full", (full) => root.glassy?.({ full }));
  }
  root.append(el("div", { class: "wm-frame" }, SHELL ? null : caption, address, client, packNote, SHELL ? null : el("div", { class: "wm-grip", title: "Resize" })));
  for (const n of ["5350", "5351", "5352", "5353", "COMMAND_BAR_BG_PNG", "BASKET_CB_BG_PNG", "LBG_TOP_PNG", "BASKET_BG_BOTTOM_PNG", "BASKET_TITLE_SEPARATOR_PNG", "5321"]) root.style.setProperty(`--i-${n}`, url(n));
  // keep the capsule (and so every button on it) on whole screen pixels
  new ResizeObserver(() => {
    capsule.style.transform = "";
    const x = capsule.getBoundingClientRect().left;
    capsule.style.transform = `translateX(${snap(x) - x}px)`;
  }).observe(transBar);
  if (!SHELL) setupGrip(root.querySelector(".wm-grip"));
  renderTree(); renderTabs(); renderCrumbs("albums");
  showPackInfo(false);
  // Windows turns the blur on as the window first shows: look again shortly after.
  for (const ms of [1200, 4000]) setTimeout(() => api("wmp12").then(applyFrame).catch(() => {}), ms);

  // Now Playing: the controls fade out after a few seconds of a still mouse
  // (while something plays) and come back on any movement, like the real player.
  let idleT = 0;
  function wake() {
    root.classList.remove("idle");
    clearTimeout(idleT);
    if (view !== "now") return;
    idleT = setTimeout(() => {
      const busy = !tick.playing || seek.dragging() || vol.dragging() || transBar.matches(":hover") || document.querySelector(".ctx");
      if (view === "now" && !busy) root.classList.add("idle"); else wake();
    }, 3000);
  }
  for (const ev of ["pointermove", "pointerdown", "wheel", "keydown"]) addEventListener(ev, wake, { passive: true });
  document.documentElement.addEventListener("pointerleave", () => { // the mouse left the window: fade soon
    if (view !== "now" || !tick.playing) return;
    clearTimeout(idleT);
    idleT = setTimeout(() => { if (view === "now" && tick.playing) root.classList.add("idle"); }, 1000);
  });

  function setView(v, quiet) {
    view = v;
    wake();
    nowPane.hidden = v !== "now";
    libPane.hidden = v === "now";
    root.classList.toggle("now", v === "now");
    modeBtn.setGlyph("#ff0000", v === "now" ? "4190" : "4191");
    renderTree();
    if (!quiet) renderCrumbs(curNav);
  }

  const position = () => tick.playing ? Math.min(tick.durationMs || Infinity, tick.positionMs + (Date.now() - tick.at)) : tick.positionMs;

  // ---- Battery, Media Player 12's visualization (battery.js) ----
  let battery = null;
  try { battery = batteryEngine(viz); } catch (e) { console.error("Battery", e); }
  // The GPU can drop the canvas's context (a driver reset, the window moving
  // between monitors). Ask for it back and carry on with the same preset.
  viz.addEventListener("webglcontextlost", (e) => { e.preventDefault(); });
  viz.addEventListener("webglcontextrestored", () => {
    const p = battery?.preset;
    try { battery = batteryEngine(viz); } catch (e) { console.error("Battery", e); battery = null; }
    if (p) battery?.load(p);
  });
  let nextRandom = 0;
  function pickBattery(name) {
    batteryPick = name; save("wmp12.battery", name);
    setViz("battery");
    nextRandom = 0;
    if (name !== "Randomization") battery?.load(PRESETS.find((p) => p.name === name) || PRESETS[0]);
  }
  if (batteryPick !== "Randomization" && !PRESETS.some((p) => p.name === batteryPick)) batteryPick = "Randomization";
  if (batteryPick !== "Randomization") battery?.load(PRESETS.find((p) => p.name === batteryPick));
  const fitViz = () => {
    const r = viz.getBoundingClientRect();
    const w = Math.round(r.width * devicePixelRatio), h = Math.round(r.height * devicePixelRatio);
    const k = Math.min(1, 2048 / Math.max(w, h, 1)); // keep it light on huge screens
    const cw = Math.max(1, Math.round(w * k)), ch = Math.max(1, Math.round(h * k));
    if (viz.width !== cw || viz.height !== ch) { viz.width = cw; viz.height = ch; }
  };
  let lastT = performance.now(), acc = 0;
  (function loop(now) {
    const dt = Math.min(0.25, (now - lastT) / 1000 || 0); lastT = now;
    if (battery && view === "now" && vizMode === "battery" && !document.hidden) {
      if (batteryPick === "Randomization" && now >= nextRandom) { // a new preset every 20–40 s
        const cur = battery.preset;
        let p; do { p = PRESETS[Math.floor(Math.random() * PRESETS.length)]; } while (PRESETS.length > 1 && p === cur);
        battery.load(p);
        nextRandom = now + 20000 + Math.random() * 20000;
      }
      fitViz();
      acc += dt;
      let n = 0;
      while (acc >= 1 / 30 && n < 3) { // Battery's own pace: 30 frames a second
        acc -= 1 / 30; n++;
        const fresh = tick.playing && levels && now - levelsAt < 500;
        battery.step(fresh ? levels : tick.playing ? battery.silent : null);
      }
      if (acc > 0.2) acc = 0;
      if (n) battery.present();
    }
    const pos = position(), dur = tick.durationMs || st?.track?.durationMs || 0;
    if (!seek.dragging()) seek.set(dur ? pos / dur : 0);
    time.textContent = remaining && dur ? `-${fmt(dur - pos)}` : fmt(pos);
    requestAnimationFrame(loop);
  })(performance.now());

  addEventListener("keydown", (e) => {
    if (e.target.closest("input")) return;
    if (e.key === " ") { e.preventDefault(); cmd("toggle"); }
    else if (e.key === "ArrowRight" && !e.target.closest(".wm-slider")) cmd("seek", { ms: position() + 5000 });
    else if (e.key === "ArrowLeft" && !e.target.closest(".wm-slider")) cmd("seek", { ms: Math.max(0, position() - 5000) });
    else if (e.altKey && e.key === "ArrowLeft") goBack();
  });

  let artId = null;
  return {
    state(s) {
      st = s;
      if (!staleTick(s.positionMs)) tick = { positionMs: s.positionMs, durationMs: s.durationMs, playing: s.playing, at: Date.now() };
      else tick = { ...tick, durationMs: s.durationMs, playing: s.playing };
      browser.state(s);
      const t = s.track;
      transport.setGlyph("#00ff00", s.playing ? "4164" : "4162");
      if (transport.part("#00ff00")) transport.part("#00ff00").title = s.playing ? "Pause" : "Play";
      shuffle.setGlyph("#ff0000", s.shuffle ? "4174" : "4175");
      repeat.setGlyph("#ff0000", s.repeat !== "off" ? "4176" : "4177");
      muted = s.volume === 0;
      mute.setGlyph("#ff0000", muted ? "5244" : s.volume < 0.34 ? "5245" : s.volume < 0.67 ? "5246" : "5247");
      if (!vol.dragging()) vol.set(s.volume);
      meta.textContent = t ? `${t.title}${t.artist ? " — " + t.artist : ""}` : "";
      npTitle.textContent = t ? (t.album || t.title) : "";
      npInfo.replaceChildren(
        el("div", { class: "wm-np-t" }, t?.title || "Nothing playing"),
        el("div", { class: "wm-np-a" }, t ? [t.artist, t.album].filter(Boolean).join(" — ") : "Pick something in the Library"),
        t ? el("div", { class: "wm-np-f" }, [t.codec, t.bitDepth ? `${t.bitDepth}-bit` : "", t.sampleRate ? `${t.sampleRate / 1000} kHz` : ""].filter(Boolean).join(" · ")) : null);
      if (t?.id !== artId) {
        artId = t?.id;
        for (const box of [listArt, npArt]) {
          box.replaceChildren();
          const ph = el("div", { class: "wm-artph", style: `background-image:${url("ALBUM_0_PNG")}` });
          box.append(ph);
          if (t?.hasArt) { const i = el("img", { src: artUrl(t.id, 200), alt: "", decoding: "async" }); i.onload = () => ph.remove(); i.onerror = () => i.remove(); box.append(i); }
        }
      }
      renderList();
    },
    tick(t) { if (!staleTick(t.positionMs)) tick = { ...t, at: Date.now() }; },
    levels(l) {
      if (typeof l !== "string") return;
      const bin = atob(l), out = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
      if (out.length === 4096) { levels = out; levelsAt = performance.now(); }
    },
  };
}

function setupGrip(g) {
  let start = null;
  g.addEventListener("pointerdown", (e) => { e.preventDefault(); start = { x: e.screenX, y: e.screenY, w: innerWidth, h: innerHeight }; g.setPointerCapture(e.pointerId); });
  g.addEventListener("pointermove", (e) => { if (start) winOp("resize", { w: Math.max(720, Math.round(start.w + e.screenX - start.x)), h: Math.max(480, Math.round(start.h + e.screenY - start.y)) }); });
  g.addEventListener("pointerup", () => { start = null; });
}
