import { icon, parrot } from "./icons.js";
import { winOp, WIN, SHELL, api } from "./bridge.js";

const cmdLayout = (name) => api("cmd", { op: "layout", name });

export function el(tag, attrs = {}, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k === "class") e.className = v;
    else if (k === "html") e.innerHTML = v;
    else if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v === true ? "" : v);
  }
  for (const k of kids.flat()) if (k != null) e.append(k);
  return e;
}

/** A song's cover sized for a box px CSS pixels wide (small copies keep the window light). */
export const artUrl = (id, px) => `/api/art/${encodeURIComponent(id)}${px ? `?s=${Math.ceil(px * (devicePixelRatio || 1))}` : ""}`;

export const fmt = (ms) => {
  if (!ms || ms < 0) ms = 0;
  const s = Math.floor(ms / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
};

/** A button with a drawn icon (and an accessible name). */
export function iconButton(name, label, onClick, cls = "") {
  return el("button", { class: `btn icon ${cls}`, title: label, "aria-label": label, html: icon[name], onclick: onClick });
}

/** A text button, e.g. EQ / PL / LIB toggles. */
export function textButton(text, label, onClick, cls = "") {
  return el("button", { class: `btn text ${cls}`, title: label, "aria-label": label, onclick: onClick }, text);
}

/**
 * A slider drawn as a track and a thumb. value is 0..1. While the user drags,
 * outside updates are ignored so the thumb does not jump.
 */
export function slider({ vertical = false, label, onInput, onChange, cls = "" }) {
  const thumb = el("span", { class: "thumb" });
  const fill = el("span", { class: "fill" });
  const root = el("div", {
    class: `slider ${vertical ? "v" : "h"} ${cls}`, role: "slider", tabindex: "0",
    "aria-label": label, "aria-valuemin": "0", "aria-valuemax": "100",
  }, el("span", { class: "track" }, fill), thumb);
  let value = 0, dragging = false;
  const draw = () => {
    const p = `${value * 100}%`;
    if (vertical) { thumb.style.bottom = p; fill.style.height = p; } else { thumb.style.left = p; fill.style.width = p; }
    root.setAttribute("aria-valuenow", String(Math.round(value * 100)));
  };
  const fromEvent = (e) => {
    const r = root.getBoundingClientRect();
    const v = vertical ? 1 - (e.clientY - r.top) / r.height : (e.clientX - r.left) / r.width;
    return Math.max(0, Math.min(1, v));
  };
  root.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    e.stopPropagation();
    dragging = true;
    root.setPointerCapture(e.pointerId);
    value = fromEvent(e); draw(); onInput?.(value);
  });
  root.addEventListener("pointermove", (e) => { if (dragging) { value = fromEvent(e); draw(); onInput?.(value); } });
  const end = () => { if (dragging) { dragging = false; onChange?.(value); } };
  root.addEventListener("pointerup", end);
  root.addEventListener("pointercancel", end);
  root.addEventListener("keydown", (e) => {
    const step = e.shiftKey ? 0.1 : 0.02;
    const d = { ArrowRight: step, ArrowUp: step, ArrowLeft: -step, ArrowDown: -step }[e.key];
    if (d === undefined) return;
    e.preventDefault();
    value = Math.max(0, Math.min(1, value + d)); draw(); onInput?.(value); onChange?.(value);
  });
  root.set = (v) => { if (!dragging) { value = Math.max(0, Math.min(1, v || 0)); draw(); } };
  root.dragging = () => dragging;
  draw();
  return root;
}

/** Scrolling text for long song titles, like Winamp's display. */
export function marquee(cls = "") {
  const inner = el("span", { class: "mq-inner" });
  const root = el("div", { class: `marquee ${cls}` }, inner);
  let text = "";
  root.set = (t) => {
    if (t === text) return;
    text = t;
    inner.textContent = t;
    inner.classList.remove("run");
    requestAnimationFrame(() => {
      const over = inner.scrollWidth - root.clientWidth;
      if (over > 4) {
        inner.textContent = `${t}   ***   ${t}   ***   `;
        inner.style.setProperty("--mq-dur", `${Math.max(8, t.length * 0.32)}s`);
        inner.classList.add("run");
      }
    });
  };
  return root;
}

/**
 * The title strip: drag to move (snapping happens in Go), double-click to
 * shade, and minimise / shade / close buttons.
 */
export function titleBar(title, { closable = true } = {}) {
  const logo = el("button", { class: "tb-logo", html: parrot, title: "Layouts, skins and more", "aria-label": "Kororythm menu" });
  logo.addEventListener("click", () => {
    const r = logo.getBoundingClientRect();
    contextMenu(r.left, r.bottom + 2, [
      { label: "Help & what's new  (F1)", run: () => winOp("open", { name: "help" }) },
      "-",
      ...[["classic", "Classic"], ["pod", "Pod"], ["wmp12", "Media Player 12"], ["cover", "Cover Stage"]].map(([id, n], i) => ({ label: `Layout: ${n}  (Ctrl+${i + 1})`, run: () => cmdLayout(id) })),
      "-",
      ...[["neon", "Neon"], ["hifi", "HiFi"], ["pod", "Pod"], ["chrome", "Chrome Deck"]].map(([id, n]) => ({ label: `Skin: ${n}`, run: () => api("cmd", { op: "skin", name: id }) })),
      "-",
      { label: "Library  (Ctrl+L)", run: () => winOp("toggle", { name: "library" }) },
      { label: "Downloads  (Ctrl+D)", run: () => winOp("toggle", { name: "downloads" }) },
      { label: "Sync with phone  (Ctrl+Y)", run: () => winOp("toggle", { name: "sync" }) },
      { label: "DJ  (Ctrl+J)", run: () => winOp("toggle", { name: "dj" }) },
      { label: "Lyrics  (Ctrl+K)", run: () => winOp("toggle", { name: "lyrics" }) },
    ]);
  });
  const bar = el("div", { class: "titlebar" },
    logo,
    el("span", { class: "tb-title" }, title),
    el("span", { class: "tb-rule" }),
    el("span", { class: "tb-buttons" },
      WIN === "player" ? iconButton("min", "Minimise", () => winOp("minimize"), "tb") : null,
      iconButton("shade", "Shade (show only this strip)", () => winOp("shade"), "tb"),
      closable ? iconButton("close", WIN === "player" ? "Quit Kororythm" : "Close window", () => winOp("close"), "tb") : null,
    ),
  );
  let start = null, pending = null, raf = 0;
  bar.addEventListener("pointerdown", (e) => {
    if (e.target.closest("button") || e.button !== 0) return;
    start = { x: e.screenX, y: e.screenY };
    bar.setPointerCapture(e.pointerId);
    winOp("dragStart");
  });
  bar.addEventListener("pointermove", (e) => {
    if (!start) return;
    pending = { dx: Math.round(e.screenX - start.x), dy: Math.round(e.screenY - start.y) };
    if (!raf) raf = requestAnimationFrame(() => { raf = 0; if (pending) winOp("dragMove", pending); });
  });
  const end = () => { if (start) { start = null; winOp("dragEnd"); } };
  bar.addEventListener("pointerup", end);
  bar.addEventListener("pointercancel", end);
  bar.addEventListener("dblclick", (e) => { if (!e.target.closest("button")) winOp("shade"); });
  return bar;
}

/** Bottom-right corner grip that resizes the window. */
export function resizeGrip() {
  const g = el("div", { class: "grip", title: "Resize", html: icon.grip });
  let start = null;
  g.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    start = { x: e.screenX, y: e.screenY, w: window.innerWidth, h: window.innerHeight };
    g.setPointerCapture(e.pointerId);
    if (SHELL) { start = null; winOp("resizeStart"); }
  });
  g.addEventListener("pointermove", (e) => {
    if (!start) return;
    winOp("resize", { w: Math.round(start.w + e.screenX - start.x), h: Math.round(start.h + e.screenY - start.y) });
  });
  g.addEventListener("pointerup", () => { start = null; });
  return g;
}

/**
 * A small right-click menu. items: [{label, run}], "-" for a divider, or
 * {label, sub: [items]} for an item that opens another menu beside it.
 */
export function contextMenu(x, y, items) {
  document.querySelectorAll(".ctx").forEach((m) => m.remove());
  const closeAll = () => { document.querySelectorAll(".ctx").forEach((m) => m.remove()); removeEventListener("pointerdown", close, true); removeEventListener("keydown", esc, true); };
  const build = (list, px, py, level, backX = px) => {
    const m = el("div", { class: "ctx", role: "menu", "data-level": level });
    let child = null;
    const openSub = (btn, it) => {
      child?.remove();
      const r = btn.getBoundingClientRect();
      child = build(it.sub, r.right - 2, r.top - 4, level + 1, m.getBoundingClientRect().left + 2);
    };
    for (const it of list) {
      if (it === "-") { m.append(el("div", { class: "ctx-sep" })); continue; }
      const btn = el("button", { class: `ctx-item${it.sub ? " ctx-has" : ""}`, role: "menuitem", "aria-haspopup": it.sub ? "menu" : null }, it.label);
      if (it.sub) {
        btn.addEventListener("pointerenter", () => openSub(btn, it));
        btn.addEventListener("click", () => openSub(btn, it));
        btn.addEventListener("keydown", (e) => { if (e.key === "ArrowRight") { openSub(btn, it); child.querySelector("button")?.focus(); } });
      } else {
        btn.addEventListener("pointerenter", () => { child?.remove(); child = null; });
        btn.addEventListener("click", () => { closeAll(); it.run(); });
      }
      if (level > 0) btn.addEventListener("keydown", (e) => { if (e.key === "ArrowLeft" || e.key === "Escape") { e.stopPropagation(); m.remove(); } });
      m.append(btn);
    }
    document.body.append(m);
    const r = m.getBoundingClientRect();
    const left = level > 0 && px + r.width > innerWidth - 4 ? backX - r.width : px;
    m.style.left = `${Math.max(4, Math.min(left, innerWidth - r.width - 4))}px`;
    m.style.top = `${Math.max(4, Math.min(py, innerHeight - r.height - 4))}px`;
    return m;
  };
  const close = (e) => { if (!e.target.closest(".ctx")) closeAll(); };
  const esc = (e) => { if (e.key === "Escape" && !e.target.closest?.(".ctx:not([data-level='0'])")) { e.stopPropagation(); closeAll(); } };
  const root = build(items, x, y, 0);
  setTimeout(() => addEventListener("pointerdown", close, true));
  addEventListener("keydown", esc, true);
  root.querySelector("button")?.focus();
}

/**
 * A small in-window dialog (instead of the browser's prompt/confirm).
 * With input = true it returns the typed text, else true/false.
 */
export function ask(message, { input = false, value = "", ok = "OK", danger = false } = {}) {
  return new Promise((resolve) => {
    const field = input ? el("input", { class: "ask-input", value, "aria-label": message }) : null;
    const done = (v) => { back.remove(); resolve(v); };
    const okBtn = textButton(ok, ok, () => done(input ? field.value.trim() || null : true), danger ? "danger" : "accent");
    const box = el("div", { class: "ask", role: "dialog", "aria-modal": "true", "aria-label": message },
      el("div", { class: "ask-msg" }, message), field,
      el("div", { class: "ask-row" }, textButton("CANCEL", "Cancel", () => done(input ? null : false)), okBtn));
    const back = el("div", { class: "ask-back" }, box);
    back.addEventListener("keydown", (e) => {
      if (e.key === "Escape") done(input ? null : false);
      if (e.key === "Enter") okBtn.click();
    });
    document.body.append(back);
    (field || okBtn).focus();
    field?.select();
  });
}

/** Lets an element drag the whole window (snapping is done in Go). */
export function dragBy(handle, skip = "", { native = false } = {}) {
  let start = null, raf = 0, pending = null;
  const end = () => { if (start) { start = null; if (!(native && SHELL)) winOp("dragEnd"); } };
  handle.addEventListener("pointerdown", (e) => {
    if (e.target.closest("button, input, .slider" + (skip ? ", " + skip : "")) || e.button !== 0) return;
    if (native && window._wails) return; // inside the app Windows drags it (--wails-draggable)
    start = { x: e.screenX, y: e.screenY };
    if (native && SHELL) return; // see below: only once it moves, so a double-click stays one
    handle.setPointerCapture(e.pointerId);
    winOp("dragStart");
  });
  handle.addEventListener("pointermove", (e) => {
    if (!start) return;
    if (native && SHELL) {
      if (e.buttons === 0) start = null;
      else if (Math.hypot(e.screenX - start.x, e.screenY - start.y) > 3) { start = null; winOp("systemMove"); }
      return;
    }
    if (e.buttons === 0) return end(); // the button came up where we didn't hear it
    pending = { dx: Math.round(e.screenX - start.x), dy: Math.round(e.screenY - start.y) };
    if (!raf) raf = requestAnimationFrame(() => { raf = 0; winOp("dragMove", pending); });
  });
  handle.addEventListener("pointerup", end);
  handle.addEventListener("pointercancel", end);
  handle.addEventListener("lostpointercapture", end);
}
