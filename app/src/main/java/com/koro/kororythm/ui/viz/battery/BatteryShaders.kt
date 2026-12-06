package com.koro.kororythm.ui.viz.battery

// GLSL shared with the Windows app (desktop/frontend/js/battery.js).
internal object BatteryShaders {
    const val VS_QUAD = """#version 300 es
in vec2 a; void main(){ gl_Position = vec4(a, 0., 1.); }"""

    const val FS_SHIFT = """#version 300 es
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
}"""

    const val FS_BOXH = """#version 300 es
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
}"""

    const val FS_BLUR = """#version 300 es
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
}"""

    const val VS_DRAW = """#version 300 es
in vec2 a; in float v; uniform vec2 size; out float vv;
void main(){ vv = v; gl_Position = vec4(a.x / size.x * 2. - 1., 1. - a.y / size.y * 2., 0., 1.); }"""

    const val FS_DRAW = """#version 300 es
precision highp float; in float vv; out vec4 o;
void main(){ o = vec4(vv / 255., 0., 0., 1.); }"""

    const val FS_SHOW = """#version 300 es
precision highp float; precision highp sampler2D;
uniform sampler2D src; uniform sampler2D pal; uniform vec2 sim; uniform vec2 view; out vec4 o;
void main(){
  ivec2 q = ivec2(floor(gl_FragCoord.xy * sim / view));
  float v = texelFetch(src, q, 0).r;
  o = vec4(texelFetch(pal, ivec2(int(floor(v * 255. + .5)), 0), 0).rgb, 1.);
}"""

}