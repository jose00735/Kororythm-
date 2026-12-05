// DJ window (port of the Android DJ screen): how songs change (transition, length, auto-mix),
// tempo ±8 % with key lock, the effect pads, hot cues A–D, and the BPM / loudness analysis.
import { el, slider, textButton, titleBar, resizeGrip } from "./ui.js";
import { api, on } from "./bridge.js";

export function djWindow(root) {
  let st = null;
  const post = (path, body) => api(path, body).then(set).catch(() => {});
  const setDJ = (patch) => post("dj", { ...st.settings, ...patch });
  const setFx = (patch) => post("dj/fx", { ...st.fx, ...patch });

  const bpm = el("span", { class: "dj-bpm-n" }, "---");
  const running = el("span", { class: "dj-running" });
  const transRow = el("div", { class: "dj-pads dj-trans" });
  const lenLabel = el("span", { class: "dj-val" });
  const len = slider({ label: "Transition length", cls: "dj-slider", onInput: (v) => { lenLabel.textContent = `${(0.3 + v * 9.7).toFixed(1)} s`; }, onChange: (v) => setDJ({ durationMs: Math.round((0.3 + v * 9.7) * 10) * 100 }) });
  const auto = el("input", { type: "checkbox", onchange: (e) => setDJ({ autoMix: e.target.checked }) });
  const tempoLabel = el("span", { class: "dj-val" });
  const tempo = slider({ label: "Tempo", cls: "dj-slider tempo", onInput: (v) => { tempoLabel.textContent = pct(0.92 + v * 0.16); }, onChange: (v) => setDJ({ tempo: Math.round((0.92 + v * 0.16) * 1000) / 1000 }) });
  const keyLock = textButton("KEY LOCK", "Keep the key when the tempo changes", () => setDJ({ keyLock: !st.settings.keyLock }), "toggle");
  const tempoReset = textButton("RESET", "Back to normal speed", () => setDJ({ tempo: 1 }));
  const pads = [
    ["ECHO", "echo"], ["FLANGER", "flanger"], ["GATE", "gate"], ["BITCRUSH", "bitcrush"],
  ].map(([label, key]) => textButton(label, label.toLowerCase(), () => setFx({ [key]: !st.fx[key] }), "toggle pad"));
  const rep = [["REPEAT ½", 0.5], ["REPEAT ¼", 0.25]].map(([label, beats]) =>
    textButton(label, `Loop the last ${label.split(" ")[1]} beat`, () => setFx({ repeatBeats: st.fx.repeatBeats === beats ? 0 : beats }), "toggle pad"));
  const filtLabel = el("span", { class: "dj-val" });
  const filt = slider({ label: "Filter: left low-pass, right high-pass", cls: "dj-slider filter", onInput: (v) => { filtLabel.textContent = filterText(v * 2 - 1); }, onChange: (v) => setFx({ filter: Math.abs(v * 2 - 1) < 0.06 ? 0 : Math.round((v * 2 - 1) * 100) / 100 }) });
  filt.addEventListener("dblclick", () => setFx({ filter: 0 }));
  const cues = ["A", "B", "C", "D"].map((n, k) => {
    const b = textButton(n, `Hot cue ${n}: click to save or jump, right-click to clear`, () => post("dj/cue", { k, op: "tap" }), "cue");
    b.addEventListener("contextmenu", (e) => { e.preventDefault(); post("dj/cue", { k, op: "clear" }); });
    return b;
  });
  const anText = el("span", { class: "dj-an" });
  const analyze = textButton("ANALYZE", "Measure BPM and loudness of every song", () => post("dj/analyze", {}));
  const level = el("input", { type: "checkbox", onchange: (e) => setDJ({ leveling: e.target.checked }) });

  root.append(titleBar("DJ"), el("div", { class: "body dj-body" },
    el("div", { class: "lcd dj-head" }, el("span", { class: "dj-bpm-l" }, "BPM"), bpm, el("span", { class: "spacer" }), running),
    el("h3", { class: "dj-h" }, "NEXT SONG"),
    transRow,
    el("div", { class: "dj-row" }, el("span", { class: "dj-k" }, "LENGTH"), len, lenLabel),
    el("label", { class: "dj-row check" }, auto, "Auto-mix: change songs this way by itself near the end"),
    el("h3", { class: "dj-h" }, "TEMPO"),
    el("div", { class: "dj-row" }, tempo, tempoLabel, keyLock, tempoReset),
    el("h3", { class: "dj-h" }, "EFFECTS"),
    el("div", { class: "dj-pads" }, ...pads, ...rep),
    el("div", { class: "dj-row" }, el("span", { class: "dj-k" }, "FILTER"), filt, filtLabel),
    el("h3", { class: "dj-h" }, "HOT CUES"),
    el("div", { class: "dj-pads cues" }, ...cues),
    el("p", { class: "dj-hint" }, "Click an empty cue to save the spot, click again to jump there, right-click to clear."),
    el("h3", { class: "dj-h" }, "ANALYSIS"),
    el("div", { class: "dj-row" }, anText, el("span", { class: "spacer" }), analyze),
    el("label", { class: "dj-row check" }, level, "Volume levelling: turn loud songs down to match quieter ones"),
    el("div", { class: "dl-foot" }, el("span", { class: "spacer" }), resizeGrip())));

  function pct(t) { const p = (t - 1) * 100; return `${p >= 0 ? "+" : ""}${p.toFixed(1)}%`; }
  function filterText(f) { return Math.abs(f) < 0.06 ? "OFF" : f < 0 ? `LOW ${Math.round(-f * 100)}%` : `HIGH ${Math.round(f * 100)}%`; }

  function set(s) {
    st = s;
    const d = s.settings;
    bpm.textContent = s.bpm ? s.bpm.toFixed(1) : "---";
    running.textContent = s.transition ? `▶ ${s.transition.toUpperCase()}` : "";
    transRow.replaceChildren(...s.transitions.map((t) => {
      const b = textButton(t.label, `${t.label}${t.overlap ? ": the next song mixes in" : ": the next song drops after the effect"}`,
        () => setDJ({ transition: t.id, durationMs: t.id === d.transition ? d.durationMs : t.defaultMs || d.durationMs }), "toggle pad");
      b.classList.toggle("on", t.id === d.transition);
      return b;
    }));
    len.set((d.durationMs / 1000 - 0.3) / 9.7);
    lenLabel.textContent = d.transition === "cut" ? "—" : `${(d.durationMs / 1000).toFixed(1)} s`;
    auto.checked = d.autoMix;
    tempo.set((d.tempo - 0.92) / 0.16);
    tempoLabel.textContent = pct(d.tempo);
    keyLock.classList.toggle("on", d.keyLock);
    ["echo", "flanger", "gate", "bitcrush"].forEach((k, i) => pads[i].classList.toggle("on", !!s.fx[k]));
    rep[0].classList.toggle("on", s.fx.repeatBeats === 0.5);
    rep[1].classList.toggle("on", s.fx.repeatBeats === 0.25);
    filt.set((s.fx.filter + 1) / 2);
    filtLabel.textContent = filterText(s.fx.filter);
    cues.forEach((b, k) => { const c = s.cues[k]; b.classList.toggle("on", c >= 0); b.title = c >= 0 ? `Cue ${"ABCD"[k]} at ${fmtMs(c)} — click to jump, right-click to clear` : `Cue ${"ABCD"[k]} empty — click to save this spot`; });
    anText.textContent = s.analyzing ? `Measuring… ${s.analyzed} of ${s.total} songs` : `BPM & loudness: ${s.analyzed} of ${s.total} songs`;
    analyze.disabled = s.analyzing;
    level.checked = d.leveling;
  }
  const fmtMs = (ms) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;

  on("dj", set);
  on("state", (s) => { if (st && (s.track?.id !== st.trackId || s.transition !== st.transition)) api("dj").then((d) => set({ ...d, transition: s.transition })).catch(() => {}); });
  api("dj").then(set).catch(() => {});
  return {};
}
