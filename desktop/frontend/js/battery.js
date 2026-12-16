// BATTERY, the visualization of Windows Media Player 12, rewritten from wmp.dll.
//
// Battery keeps an 8-bit picture whose values index a 256-colour palette. Every
// frame (WMP runs it about 30 times a second) it
//   1. runs the preset's "pre" effects, which draw lines and dots into it,
//   2. moves every pixel with the preset's shift (new[p] = old[table[p]]),
//   3. runs the "post" effects,
//   4. blurs it with a five-pixel plus and fades it by one step (never below 1).
// The palette is either the preset's own or a random gradient that keeps
// changing. The shifts and effects below follow wmp.dll's code (CShiitake,
// CJDar, CDotPlane…), only drawn at the window's real size: lengths that were
// pixels in WMP are scaled by `s`, the size of one of WMP's pixels here.

import { PRESETS } from "./battery-presets.js";

export { PRESETS };

const BASE = 320 * 240; // WMP drew Battery around 320×240 and stretched it
const TAU = 6.2831854820251465;
const trunc = Math.trunc;
const rand = () => Math.floor(Math.random() * 32768);

// ---------------------------------------------------------------- shaders --

const VS_QUAD = `#version 300 es
in vec2 a; void main(){ gl_Position = vec4(a, 0., 1.); }`;

// Shift: each pixel reads the old picture at a place worked out like wmp.dll's
// CBatteryShiftTable (centre-relative angle and radius, integer results).
const FS_SHIFT = `#version 300 es
precision highp float; precision highp int; precision highp sampler2D;
uniform sampler2D src; uniform int kind; uniform float p[8]; uniform vec2 size; uniform float s;
out vec4 o;
float tr(float v){ return v < 0. ? ceil(v) : floor(v); }
float hash(vec2 q){ return fract(sin(dot(q, vec2(12.9898, 78.233))) * 43758.5453); }
void main(){
  float W = size.x, H = size.y;
  vec2 g = floor(gl_FragCoord.xy);
  float x = g.x, y = H - 1. - g.y;              // Battery counts rows from the top
  float cx = floor(W * .5), cy = floor(H * .5);
  float x0 = x, y0 = y;
  float dx, dy, a, r, nx, ny;
  bool polar = true;
  if (kind == 1) {                                // CLinearShift
    nx = x + tr(p[0] * s); ny = y + tr(p[1] * s); polar = false;
  } else if (kind == 7) {                         // CTileShift
    float z = H * p[0]; if (z == 0.) z = 1e-4;
    float fx = x - tr(x / z) * z, fy = y - tr(y / z) * z;
    nx = x - tr(fx * pow(fx / z, 3.)); ny = y - tr(fy * pow(fy / z, 3.)); polar = false;
  } else if (kind == 6) {                         // CSwirlShift, first the waves
    x += tr(sin(2. * p[2] * 3.14 / H * y0) * p[1] * s);
    y += tr(cos(2. * p[2] * 3.14 / W * x0) * p[1] * s);
  }
  if (polar) {
    dx = cx - x; dy = cy - y; a = atan(dy, dx); r = sqrt(dx * dx + dy * dy);
    if (kind == 2) {                              // CRingSpinShift
      float t = floor(H * .5) * p[1]; if (t == 0.) t = 1e-4;
      float f = r - tr(r / t) * t; r = r - f * f / t; a += p[0];
    } else if (kind == 3) {                       // CShiitake
      float r1 = r + p[0] * s; float sv = cy != 0. ? r1 * 6.283185307 / cy : r1;
      a += p[1] * cos(p[3] * sv) + p[2] * sv; r = r1;
    } else if (kind == 4) {                       // CStarburstShift
      float k = tr(H * p[1]); float u = r / floor(W * .5);
      if (p[3] == 0.) { float v = u * sin(tr(p[2]) * a); r += k * v * v * v; a += p[0] * v; }
      else { float n = p[2] == 0. ? 1. : p[2]; float q = tr(a / (6.28 / n));
        if (mod(abs(q), 2.) == 1.) r += k * u * u * u; else r -= k * u * u * u; a += p[0] * u; }
    } else if (kind == 5) {                       // CStretchShift
      float k = tr(H * p[1]); float u = W < 2. ? 0. : r / floor(W * .5);
      r -= k * u * u * u; a += u * p[0];
    } else if (kind == 6) {                       // CSwirlShift, then the turn
      a += p[0]; r -= sin(a * p[2]) * p[1] * s;
    } else if (kind == 8) {                       // CTwirlocity
      float h = H * .5; float v = p[2] == 0. ? r / h : (r == 0. ? 0. : h / r);
      a += cos(v * 3.1415927 * p[0]) * p[1];
    }
    nx = (W - cx) - tr(r * cos(a)); ny = (H - cy) - tr(r * sin(a));
    if (kind == 6) {                              // and its fixed jitter
      float e = (floor(hash(vec2(x0, y0)) * 4.) - 2.) * s;
      if (x0 < cx) { ny += y0 < cy ? -e : e; nx -= e; } else { ny += y0 < cy ? e : -e; nx += e; }
    }
  }
  if (nx < 0. || ny < 0. || nx >= W || ny >= H) { nx = x0; ny = y0; }
  o = texelFetch(src, ivec2(int(nx), int(H - 1. - ny)), 0);
}`;

// CPlusBlur: average of the pixel and its four neighbours, through the fade
// table fade[v] = clamp(v - 1, 1, 255). Here one of WMP's pixels is s×s of ours,
// so each of the five taps is the mean of an s×s block: first a row mean
// (FS_BOXH, kept with its fraction in G), then column means and the plus.
const FS_BOXH = `#version 300 es
precision highp float; precision highp sampler2D;
uniform sampler2D src; uniform vec2 size; uniform float d;
out vec4 o;
void main(){
  ivec2 g = ivec2(gl_FragCoord.xy); int k = int(d), lo = -(k - 1) / 2; float sum = 0.;
  for (int i = 0; i < 16; i++) { if (i >= k) break;
    ivec2 q = clamp(g + ivec2(lo + i, 0), ivec2(0), ivec2(size) - 1);
    sum += floor(texelFetch(src, q, 0).r * 255. + .5); }
  float m = sum / float(k);
  o = vec4(floor(m) / 255., fract(m), 0., 1.);
}`;
const FS_BLUR = `#version 300 es
precision highp float; precision highp sampler2D;
uniform sampler2D src; uniform vec2 size; uniform float d; uniform float fade;
out vec4 o;
float box(ivec2 c){
  int k = int(d), lo = -(k - 1) / 2; float sum = 0.;
  for (int i = 0; i < 16; i++) { if (i >= k) break;
    vec4 t = texelFetch(src, clamp(c + ivec2(0, lo + i), ivec2(0), ivec2(size) - 1), 0);
    sum += floor(t.r * 255. + .5) + t.g; }
  return sum / float(k);
}
void main(){
  ivec2 g = ivec2(gl_FragCoord.xy); int k = int(d);
  float sum = box(g) + box(g + ivec2(k, 0)) + box(g - ivec2(k, 0)) + box(g + ivec2(0, k)) + box(g - ivec2(0, k));
  float v = floor(sum / 5. + 1e-3);
  if (fade > 0.) v = clamp(v - 1., 1., 255.);
  o = vec4(v / 255., 0., 0., 1.);
}`;

// Lines and dots the effects draw: triangles with a palette index each.
const VS_DRAW = `#version 300 es
in vec2 a; in float v; uniform vec2 size; out float vv;
void main(){ vv = v; gl_Position = vec4(a.x / size.x * 2. - 1., 1. - a.y / size.y * 2., 0., 1.); }`;
const FS_DRAW = `#version 300 es
precision highp float; in float vv; out vec4 o;
void main(){ o = vec4(vv / 255., 0., 0., 1.); }`;

const FS_SHOW = `#version 300 es
precision highp float; precision highp sampler2D;
uniform sampler2D src; uniform sampler2D pal; out vec4 o;
void main(){
  float v = texelFetch(src, ivec2(gl_FragCoord.xy), 0).r;
  o = vec4(texelFetch(pal, ivec2(int(floor(v * 255. + .5)), 0), 0).rgb, 1.);
}`;

// Copy: carries the picture over, scaled, when the surface changes size, so a
// resize (or the window settling on a new size) does not start Battery over.
const FS_COPY = `#version 300 es
precision highp float; precision highp sampler2D;
uniform sampler2D src; uniform vec2 size; out vec4 o;
void main(){ o = texture(src, gl_FragCoord.xy / size); }`;

const SHIFT_KIND = { CLinearShift: 1, CRingSpinShift: 2, CShiitake: 3, CStarburstShift: 4, CStretchShift: 5, CSwirlShift: 6, CTileShift: 7, CTwirlocity: 8 };

// ---------------------------------------------------------------- palettes --

function parsePalette(hex) {
  const p = new Uint8Array(768);
  for (let i = 0; i < 768; i++) p[i] = parseInt(hex.substr(i * 2, 2), 16);
  return p;
}

// CRenderData::RandomTransition: a dark stop, a light stop and up to nine
// random ones, sorted by brightness (now and then the other way round) and
// spread evenly over the 256 entries.
function randomPalette() {
  const n = (rand() % 10 !== 0 ? rand() % 4 : rand() % 10) + 2;
  const inv = rand() % 10 === 0;
  const stops = [[rand() % 32, rand() % 32, rand() % 32], [255 - rand() % 32, 255 - rand() % 32, 255 - rand() % 32]];
  for (let i = 2; i < n; i++) stops.push([rand() % 256, rand() % 256, rand() % 256]);
  const lum = (c) => c[0] + c[1] + c[2];
  stops.sort((a, b) => (inv ? lum(b) - lum(a) : lum(a) - lum(b)));
  const p = new Uint8Array(768), seg = Math.floor(256 / (n - 1));
  let from = 0;
  for (let k = 0; k < n - 1; k++) {
    const to = k === n - 2 ? 255 : from + seg;
    for (let i = from; i <= to; i++) {
      const t = to === from ? 0 : (i - from) / (to - from);
      for (let c = 0; c < 3; c++) p[i * 3 + c] = Math.round(stops[k][c] + (stops[k + 1][c] - stops[k][c]) * t);
    }
    from = to;
  }
  return p;
}

// ---------------------------------------------------------------- drawing --

class Canvas8 {
  constructor() { this.v = []; }
  reset(W, H, s) { this.v.length = 0; this.W = W; this.H = H; this.w = Math.max(1, s); }
  quad(ax, ay, bx, by, cx, cy, dx, dy, val) { this.v.push(ax, ay, val, bx, by, val, cx, cy, val, ax, ay, val, cx, cy, val, dx, dy, val); }
  rect(x, y, w, h, val) { this.quad(x, y, x + w, y, x + w, y + h, x, y + h, val); }
  dot(x, y, val) { const w = this.w; this.rect(Math.round(x - w / 2 + 0.5), Math.round(y - w / 2 + 0.5), w, w, val); }
  line(x1, y1, x2, y2, val) {
    val &= 255;
    const dx = x2 - x1, dy = y2 - y1, len = Math.hypot(dx, dy), h = this.w / 2;
    if (len < 0.5) return this.dot(x1, y1, val);
    // square caps so joined segments leave no gaps
    const ux = (dx / len) * h, uy = (dy / len) * h, nx = -uy, ny = ux;
    x1 += 0.5 - ux; y1 += 0.5 - uy; x2 += 0.5 + ux; y2 += 0.5 + uy;
    this.quad(x1 + nx, y1 + ny, x2 + nx, y2 + ny, x2 - nx, y2 - ny, x1 - nx, y1 - ny, val);
  }
  border(val) { const { W, H, w } = this; this.rect(0, 0, W, w, val); this.rect(0, H - w, W, w, val); this.rect(0, 0, w, H, val); this.rect(W - w, 0, w, H, val); }
  // CBatterySurface::DrawJCurve: from one point to another around a centre,
  // the radius easing with a quarter sine, the colour going from c1 to c2.
  jcurve(x1, y1, x2, y2, cx, cy, n, c1, c2) {
    if (n <= 0) return;
    const ax = x1 - cx, ay = y1 - cy, bx = x2 - cx, by = y2 - cy;
    const r1 = Math.hypot(ax, ay), dr = Math.hypot(bx, by) - r1;
    let a1 = ax === 0 && ay === 0 ? 0 : Math.atan2(ay, ax), a2 = bx === 0 && by === 0 ? 0 : Math.atan2(by, bx);
    let da = a2 - a1;
    if (da > Math.PI) da -= TAU; else if (da < -Math.PI) da += TAU;
    const step = da / n, ph = Math.PI / (2 * n), cs = (c2 - c1) / n;
    let px = x1, py = y1, a = a1, t = 0, c = c1;
    for (let i = 0; i < n; i++) {
      a += step; t += ph; c += cs;
      const r = r1 + dr * Math.sin(t);
      const qx = trunc(cx + Math.cos(a) * r), qy = trunc(cy + Math.sin(a) * r);
      this.line(px, py, qx, qy, trunc(c));
      px = qx; py = qy;
    }
  }
}

// ---------------------------------------------------------------- effects --
// L = 4096 bytes like WMP's TimedLevel: freq L, freq R, wave L, wave R.

const fl = (L, i) => L[i & 1023], fr = (L, i) => L[1024 + (i & 1023)], wl = (L, i) => L[2048 + (i & 1023)], wr = (L, i) => L[3072 + (i & 1023)];

class JBall { // a ball bouncing round the picture; JDar bends its curves round it
  constructor() { this.x = 0; this.y = 0; this.vx = 0; this.vy = 0; }
  move(k, W, H) {
    this.x += k * this.vx; this.y += k * this.vy;
    if ((this.x >= W && this.vx > 0) || (this.x <= 0 && this.vx < 0)) this.vx = -this.vx;
    if ((this.y >= H && this.vy > 0) || (this.y <= 0 && this.vy < 0)) this.vy = -this.vy;
  }
}

const EFFECTS = {
  CEdgeGradiant: () => {
    let c = 0, step = 1;
    return (d) => { if (c < 0 || c > 255) step = -step; c += step; d.border(c & 255); };
  },
  CCosEdgeGradiant: (p) => {
    let ph = 0;
    return (d) => { ph += p[0]; if (ph > TAU) ph = 0; d.border(trunc(Math.cos(ph) * 253 + 1) & 255); };
  },
  CWaveEdge: (p) => (d, L) => {
    const { W, H, w } = d, spec = p[0] !== 0;
    const a = (i) => (spec ? fl(L, i) : wl(L, i)), b = (i) => (spec ? fr(L, i) : wr(L, i));
    for (let x = 0, i = 0; x < W; x += w, i++) { d.rect(x, 0, w, w, a(i)); d.rect(x, H - w, w, w, b(i)); }
    for (let y = 0, i = 0; y < H; y += w, i++) { d.rect(0, y, w, w, a(i)); d.rect(W - w, y, w, w, b(i)); }
  },
  CSpectrumEdge: (p) => {
    const hist = new Array(16).fill(0);
    let idx = 0;
    return (d, L) => {
      if (p[1] === 0 || !(p[2] > 0)) return;
      const n = trunc(p[2]);
      if (n > 15 || trunc(p[1]) >= 1023) return;
      idx = (idx + 1) % n; hist[idx] = 0;
      for (let i = 0; i < p[1]; i += 2) hist[idx] += fr(L, i + 1) + fl(L, i);
      let tot = 0;
      for (let k = 0; k < p[2]; k++) tot += hist[k];
      let v = trunc(tot / (p[2] * p[1])) & 255;
      if (p[0] === 0) v = 255 - v; else if (p[0] > 5) v = trunc(v * 0.9);
      d.border(v);
    };
  },
  CEdgeTrace: (p) => {
    let off = 0;
    return (d) => {
      const s = d.w, Wb = Math.round(d.W / s), Hb = Math.round(d.H / s), gap = Math.max(1, trunc(p[0]));
      off = ((off + 1) % gap) + 3;
      const put = (x, y, v) => d.rect(x * s, y * s, s, s, v);
      let e = off;
      for (; e < Wb - 4; e += gap) { put(e - 3, 0, 245); put(e - 2, 0, 255); put(e - 1, 0, 255); put(e, 0, 245); put(e - 2, 1, 245); put(e - 1, 1, 245); }
      e = Math.max(3, e - Wb);
      for (; e < Hb - 4; e += gap) { put(Wb - 1, e - 3, 245); put(Wb - 1, e - 2, 255); put(Wb - 1, e - 1, 255); put(Wb - 1, e, 245); put(Wb - 2, e - 2, 245); put(Wb - 2, e - 1, 245); }
      e = Math.max(3, e - Hb);
      for (; e < Wb - 4; e += gap) { const x = Wb - 1 - e; put(x - 2, Hb - 1, 245); put(x - 1, Hb - 1, 255); put(x, Hb - 1, 255); put(x + 1, Hb - 1, 245); put(x - 1, Hb - 2, 245); put(x, Hb - 2, 245); }
      e = Math.max(3, e - Wb);
      for (; e < Hb - 4; e += gap) { const y = Hb - 1 - e; put(0, y - 2, 245); put(0, y - 1, 255); put(0, y, 255); put(0, y + 1, 245); put(1, y - 1, 245); put(1, y, 245); }
    };
  },
  CCircleWaveform: (p) => {
    let rot = 0;
    const mode = trunc(p[0]), circles = trunc(p[1]), frac = Math.min(1, p[2]);
    return (d, L) => {
      const { W, H, w: s } = d;
      const amp = trunc((fl(L, 0) / 256) * (H >> 1));
      const n = trunc(frac * 1024);
      for (let c = 0; c < circles; c++) {
        let cx = W >> 1, cy = H >> 1;
        if (circles > 1) {
          const th = (TAU / p[1]) * c + rot, k = W >> 3;
          cx += trunc(Math.cos(th) * k); cy += trunc(Math.sin(th) * k);
        }
        let ax = 0, ay = 0, bx = 0, by = 0;
        for (let j = 0; j < n; j++) {
          const ang = (j / n) * Math.PI;
          let c1, c2;
          if (mode === 0) { c1 = Math.abs(wl(L, j) - 128) * 2; c2 = Math.abs(wr(L, j) - 128) * 2; }
          else if (mode === 1) { c1 = wl(L, j); c2 = wr(L, j); }
          else if (mode === 2) { c1 = c2 = 255; }
          else { const v = trunc((j / n) * 768); c1 = c2 = ((v >> 8) & 1) === 0 ? v & 255 : 255 - (v & 255); }
          const r1 = amp * (wl(L, j) / 256) + 20 * s, r2 = amp * (wr(L, j) / 256) + 20 * s;
          const cos = Math.cos(ang), sin = Math.sin(ang);
          const x1 = cx + trunc(cos * r1), y1 = cy + trunc(sin * r1);
          const x2 = cx + trunc(cos * r2), y2 = cy - trunc(sin * r2);
          if (j > 0) { d.line(ax, ay, x1, y1, c1); d.line(bx, by, x2, y2, c2); }
          ax = x1; ay = y1; bx = x2; by = y2;
        }
      }
      rot += 0.04908738657832146;
    };
  },
  CJiggyScribble: (p) => {
    let rot = 0;
    return (d, L) => {
      const { W, H, w: s } = d, lines = p[6] === 9;
      const lvl = (fr(L, 3) + fr(L, 5) + fr(L, 1) + fl(L, 4) + fl(L, 2) + fl(L, 0)) / 1530;
      const big = lvl * (p[1] - p[0]) * s, small = p[0] * s;
      rot += p[4]; if (rot > TAU) rot -= TAU;
      const cx = W >> 1, cy = H >> 1, n = trunc(p[2]), dt = p[2] === 0 ? TAU : TAU / p[2];
      const at = (t) => {
        const X = small * Math.cos(p[3] * t) + big * Math.cos(t), Y = small * Math.sin(p[3] * t) + big * Math.sin(t);
        const r = Math.hypot(X, Y), a = Math.atan2(X, Y) + rot;
        return [Math.cos(a) * r + cx, Math.sin(a) * r + cy];
      };
      let [px, py] = at(0), t = 0;
      for (let i = 0; i < n; i++, t += dt) {
        const [x, y] = at(t);
        if (lines) d.line(trunc(px), trunc(py), trunc(x), trunc(y), 255);
        else if (x > 0 && y > 0 && x < W && y < H) d.dot(x, y, 255);
        px = x; py = y;
      }
    };
  },
  CJDar: (p) => {
    const ball = new JBall();
    ball.x = rand() % 200; ball.y = rand() % 200; ball.vx = rand() / 32767; ball.vy = rand() / 32767;
    let colour = rand() & 255, angle = rand() / 32767 * Math.PI, toggle = 0, placed = false;
    return (d, L) => {
      if (p[3] === 0) return;
      const { W, H, w: s } = d;
      if (!placed) { ball.x *= W / 320; ball.y *= H / 240; placed = true; }
      const segs = trunc(p[3]);
      ball.move(6 * s, W, H);
      const lv = (fr(L, 0) + fl(L, 1) + fl(L, 0)) / 9000;
      colour = (colour + trunc(6 * lv)) & 255;
      angle += lv; if (angle > TAU) angle -= TAU;
      const cx = W >> 1, cy = H >> 1, jit = rand() % Math.max(1, W >> 1);
      let total = 0;
      for (let i = 0; i < 1024; i++) total += fl(L, i) + fr(L, i);
      const per = trunc(1024 / segs);
      if (!total || !per) return;
      let px = cx, py = cy, cum = 0;
      for (let k = 0; k < segs; k++) {
        let seg = 0; // from the top of the spectrum down, like wmp.dll
        for (let i = 1023 - k * per; i > 1023 - (k + 1) * per && i >= 0; i--) seg += fl(L, i) + fr(L, i);
        cum += seg;
        const r = (cum * jit) / total;
        let off = (seg / (per * 2 * 255)) * p[4];
        const mode = trunc(p[1]);
        const flip = mode === 0 ? k & 1 : mode === 1 ? (toggle = (toggle + 1) & 1) : rand() & 1;
        if (flip === 1) off = -off;
        const a = angle + off;
        const x = trunc(Math.cos(a) * r) + cx, y = trunc(Math.sin(a) * r) + cy;
        d.jcurve(px, py, x, y, ball.x, ball.y, 100, colour, 255);
        if (p[2] === 0) d.jcurve(W - px, H - py, W - x, H - y, W - ball.x, H - ball.y, 100, colour, 255);
        px = x; py = y;
      }
    };
  },
  // A plane of dots: each frame a new row of the spectrum (log-spaced) comes in
  // at the back, rows slide forward, peaks fall back under gravity, and the
  // whole plane can turn about any of the three axes (bits of p2).
  CDotPlane: (p) => {
    const N = Math.max(2, trunc(p[0])), flags = trunc(p[1]);
    const h = new Float32Array(N * N), vel = new Float32Array(N * N), z = new Float32Array(N);
    let head = 0, ax = 0, ay = 0, az = 0;
    for (let r = 0; r < N; r++) z[r] = -N * 0.5 + ((r - head + N) % N);
    return (d, L) => {
      const { W, H } = d;
      // new row
      head = (head + 1) % N;
      let k = 1;
      for (let i = 0; i < N; i++) {
        const v = Math.max(fl(L, k), fr(L, k)) >> 2;
        h[head * N + i] = v * v * 0.015; vel[head * N + i] = 0;
        k = Math.max(trunc(k * 1.096), k + 1);
      }
      z[head] = -N * 0.5;
      for (let r = 0; r < N; r++) {
        if (r === head) continue;
        z[r] += 1;
        for (let i = 0; i < N; i++) {
          const q = r * N + i;
          if (h[q] > 0) { h[q] = Math.max(0, h[q] - vel[q]); vel[q] += 0.01; }
        }
      }
      if (flags & 1) ax = (ax + TAU / 300) % TAU;
      if (flags & 2) ay = (ay + TAU / 300) % TAU;
      if (flags & 4) az = (az + TAU / 300) % TAU;
      // camera: looking down at the plane from the front, like WMP's default
      const dist = (p[3] || 384) / 384 * N * 1.9, f = Math.min(W, H) * 1.25;
      const ex = 0.62, ey = 0.55, ez = 0.56, el = Math.hypot(ex, ey, ez);
      const fx = -ex / el, fy = -ey / el, fz = -ez / el; // forward
      let rx = -fz, rz = fx; const rl = Math.hypot(rx, rz); rx /= rl; rz /= rl; // right = forward × up
      const ux = -rz * fy, uy = rz * fx - rx * fz, uz = rx * fy;  // up = right × forward
      const cX = Math.cos(ax), sX = Math.sin(ax), cY = Math.cos(ay), sY = Math.sin(ay), cZ = Math.cos(az), sZ = Math.sin(az);
      for (let r = 0; r < N; r++) {
        for (let i = 0; i < N; i++) {
          let x = i - N / 2, y = h[r * N + i] * 0.35, zz = z[r];
          let t;
          t = y * cX - zz * sX; zz = y * sX + zz * cX; y = t;
          t = x * cY - zz * sY; zz = x * sY + zz * cY; x = t;
          t = x * cZ - y * sZ; y = x * sZ + y * cZ; x = t;
          // to camera space (camera at -forward·dist)
          const px = x + fx * dist, py = y + fy * dist, pz = zz + fz * dist;
          const cxv = px * rx + pz * rz, cyv = px * ux + py * uy + pz * uz, czv = px * fx + py * fy + pz * fz;
          if (czv <= 0.1) continue;
          const sx = W / 2 + (cxv / czv) * f, sy = H / 2 - (cyv / czv) * f;
          if (sx >= 0 && sy >= 0 && sx < W && sy < H) d.dot(sx, sy, 254);
        }
      }
    };
  },
};

// ---------------------------------------------------------------- engine --

export function batteryEngine(canvas) {
  const gl = canvas.getContext("webgl2", { antialias: false, alpha: false, preserveDrawingBuffer: false });
  if (!gl) return null;

  const compile = (vs, fs) => {
    const prog = gl.createProgram();
    for (const [type, src] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]]) {
      const sh = gl.createShader(type);
      gl.shaderSource(sh, src); gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(sh));
      gl.attachShader(prog, sh);
    }
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
    const u = {};
    const n = gl.getProgramParameter(prog, gl.ACTIVE_UNIFORMS);
    for (let i = 0; i < n; i++) { const name = gl.getActiveUniform(prog, i).name; u[name.replace("[0]", "")] = gl.getUniformLocation(prog, name); }
    return { prog, u, a: gl.getAttribLocation(prog, "a"), v: gl.getAttribLocation(prog, "v") };
  };
  const shiftP = compile(VS_QUAD, FS_SHIFT), blurP = compile(VS_QUAD, FS_BLUR), boxP = compile(VS_QUAD, FS_BOXH), drawP = compile(VS_DRAW, FS_DRAW), showP = compile(VS_QUAD, FS_SHOW), copyP = compile(VS_QUAD, FS_COPY);

  const quadBuf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, quadBuf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]), gl.STATIC_DRAW);
  const drawBuf = gl.createBuffer();

  const palTex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, palTex);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);

  let W = 0, H = 0, s = 1, tex = [], fbo = [], cur = 0;
  function surface(w, h) {
    const oldTex = tex, oldFbo = fbo, oldCur = cur;
    tex = []; fbo = [];
    for (let i = 0; i < 3; i++) { // two surfaces and the blur's scratch
      const t = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.NEAREST);
      for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
      const f = gl.createFramebuffer();
      gl.bindFramebuffer(gl.FRAMEBUFFER, f);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
      gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT);
      tex.push(t); fbo.push(f);
    }
    if (oldTex.length) { // keep what was on screen, scaled to the new size
      gl.useProgram(copyP.prog);
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, oldTex[oldCur]);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.uniform1i(copyP.u.src, 0);
      gl.uniform2f(copyP.u.size, w, h);
      for (const i of [0, 1]) { gl.bindFramebuffer(gl.FRAMEBUFFER, fbo[i]); gl.viewport(0, 0, w, h); quad(); }
      for (const t of oldTex) gl.deleteTexture(t);
      for (const f of oldFbo) gl.deleteFramebuffer(f);
    }
    cur = 0;
    W = w; H = h; s = Math.min(16, Math.max(1, Math.round(Math.sqrt((w * h) / BASE))));
  }

  const draw = new Canvas8();
  let preset = null, pre = [], post = [], shiftKind = 0, shiftP8 = new Float32Array(8);
  let palFrom = randomPalette(), palTo = palFrom, palNow = new Uint8Array(palFrom), palLeft = 0, palLen = 0, palNext = 0;
  const silent = new Uint8Array(4096);
  for (let i = 2048; i < 4096; i++) silent[i] = 128;

  function startPalette(next, frames) {
    palFrom = new Uint8Array(palNow); palTo = next; palLen = palLeft = Math.max(1, frames);
  }

  function load(p) {
    preset = p;
    pre = p.pre.filter((e) => EFFECTS[e.c]).map((e) => EFFECTS[e.c](e.p));
    post = p.post.filter((e) => EFFECTS[e.c]).map((e) => EFFECTS[e.c](e.p));
    shiftKind = SHIFT_KIND[p.shift.c] || 0;
    shiftP8 = new Float32Array(p.shift.p);
    startPalette(p.pal ? parsePalette(p.pal) : randomPalette(), 25);
    palNext = p.pal ? 0 : rand() % 600;
  }

  function quad() {
    gl.bindBuffer(gl.ARRAY_BUFFER, quadBuf);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.drawArrays(gl.TRIANGLES, 0, 6);
  }
  function target(i) { gl.bindFramebuffer(gl.FRAMEBUFFER, fbo[i]); gl.viewport(0, 0, W, H); }

  function flush() { // draws what the effects queued into the current surface
    if (!draw.v.length) return;
    target(cur);
    gl.useProgram(drawP.prog);
    gl.uniform2f(drawP.u.size, W, H);
    gl.bindBuffer(gl.ARRAY_BUFFER, drawBuf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(draw.v), gl.STREAM_DRAW);
    gl.enableVertexAttribArray(drawP.a); gl.vertexAttribPointer(drawP.a, 2, gl.FLOAT, false, 12, 0);
    gl.enableVertexAttribArray(drawP.v); gl.vertexAttribPointer(drawP.v, 1, gl.FLOAT, false, 12, 8);
    gl.drawArrays(gl.TRIANGLES, 0, draw.v.length / 3);
    gl.disableVertexAttribArray(drawP.v);
    draw.reset(W, H, s);
  }

  function shift() {
    target(1 - cur);
    gl.useProgram(shiftP.prog);
    gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, tex[cur]);
    gl.uniform1i(shiftP.u.src, 0);
    gl.uniform1i(shiftP.u.kind, shiftKind);
    gl.uniform1fv(shiftP.u.p, shiftP8);
    gl.uniform2f(shiftP.u.size, W, H);
    gl.uniform1f(shiftP.u.s, s);
    quad();
    cur = 1 - cur;
  }

  function blur(fade) {
    target(2);
    gl.useProgram(boxP.prog);
    gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, tex[cur]);
    gl.uniform1i(boxP.u.src, 0);
    gl.uniform2f(boxP.u.size, W, H);
    gl.uniform1f(boxP.u.d, s);
    quad();
    target(1 - cur);
    gl.useProgram(blurP.prog);
    gl.bindTexture(gl.TEXTURE_2D, tex[2]);
    gl.uniform1i(blurP.u.src, 0);
    gl.uniform2f(blurP.u.size, W, H);
    gl.uniform1f(blurP.u.d, s);
    gl.uniform1f(blurP.u.fade, fade ? 1 : 0);
    quad();
    cur = 1 - cur;
  }

  function palette() {
    if (palLeft > 0) {
      palLeft--;
      const t = (palLen - palLeft) / palLen;
      for (let i = 0; i < 768; i++) palNow[i] = Math.round(palFrom[i] + (palTo[i] - palFrom[i]) * t);
    } else if (preset && !preset.pal && --palNext <= 0) {
      startPalette(randomPalette(), rand() % 250);
      palNext = rand() % 600 + palLen;
    }
  }

  let fadeOut = 0;
  return {
    load,
    get preset() { return preset; },
    /** One Battery frame. levels: 4096 bytes, or null when nothing plays. */
    step(levels) {
      const w = Math.max(1, canvas.width), h = Math.max(1, canvas.height);
      if (w !== W || h !== H) surface(w, h);
      draw.reset(W, H, s);
      palette();
      if (!levels) { // stopped: WMP keeps blurring the last picture away
        if (fadeOut > 0) { fadeOut--; blur(true); }
        return;
      }
      fadeOut = 300;
      for (const e of pre) e(draw, levels);
      flush();
      if (shiftKind) shift();
      for (const e of post) e(draw, levels);
      flush();
      blur(true);
    },
    present() {
      if (!W) return;
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.viewport(0, 0, W, H);
      gl.useProgram(showP.prog);
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, palTex);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB8, 256, 1, 0, gl.RGB, gl.UNSIGNED_BYTE, palNow);
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, tex[cur]);
      gl.uniform1i(showP.u.src, 0); gl.uniform1i(showP.u.pal, 1);
      quad();
    },
    silent,
  };
}
