// What Servo (the Linux app) does differently from other browsers.
//
// It draws an inline <svg> as a picture of its own, which the page's colours do
// not reach: "currentColor" would always be black. So each icon carries its
// colour itself, and gets it again whenever something around it changes.
import { SHELL } from "./bridge.js";

//
// It also forgets the picture of every equal <svg> when one of them goes away, so
// no two are equal here; and it gives boxes that take their height from their
// width (aspect-ratio, padding in percent) no height inside a flexible box.
let count = 0;

function tint(svg) {
  if (!svg.dataset.n) svg.dataset.n = ++count;
  const c = getComputedStyle(svg).color;
  if (svg.getAttribute("color") === c) return;
  svg.setAttribute("color", c);
  if (!svg.hasAttribute("fill")) svg.setAttribute("fill", "currentColor");
}

/** Boxes with their height as a part of their width. */
const RATIO = { ".art.lg": 1, ".ph-cover-face": 1, ".ph-strip": 0.82 };
const sizes = SHELL && new ResizeObserver((list) => { for (const e of list) shape(e.target); });
function shape(e) {
  const r = Object.entries(RATIO).find(([k]) => e.matches(k));
  const h = `${Math.round(e.offsetWidth * r[1] * 100) / 100}px`;
  if (e.offsetWidth && e.style.height !== h) e.style.height = h;
}
const seen = new WeakSet();
function shapes() {
  for (const e of document.querySelectorAll(Object.keys(RATIO).join())) {
    if (seen.has(e)) continue;
    seen.add(e);
    if (e.matches(".ph-strip")) e.style.paddingBottom = "0";
    e.style.aspectRatio = "auto";
    shape(e); sizes.observe(e);
  }
}

if (SHELL) {
  let all = false;
  const some = new Set();
  const run = () => {
    const list = all ? document.querySelectorAll("svg") : [...some].flatMap((e) => [...e.querySelectorAll("svg")]);
    all = false; some.clear();
    list.forEach(tint);
    shapes();
  };
  let queued = 0;
  const later = (e) => {
    if (e) some.add(e); else all = true;
    queued ||= requestAnimationFrame(() => { queued = 0; run(); });
  };
  new MutationObserver((list) => {
    for (const m of list) {
      if (m.type === "attributes") later(m.target === document.body ? null : m.target);
      else for (const n of m.addedNodes) if (n.nodeType === 1) later(n.parentNode);
    }
  }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "data-skin", "disabled", "aria-pressed"] });
  for (const ev of ["pointerover", "pointerout", "pointerdown", "pointerup", "focusin", "focusout"]) {
    addEventListener(ev, (e) => { const b = e.target.closest?.("button, .slider, .row, li"); if (b) later(b); }, true);
  }
  addEventListener("transitionend", (e) => { if (e.propertyName === "color") later(e.target); }, true);
  later();
}
