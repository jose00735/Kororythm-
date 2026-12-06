package com.koro.kororythm.ui.viz.battery

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.random.Random

// Battery's effects, as wmp.dll draws them (same as desktop/frontend/js/battery.js).
// Lengths that were pixels at WMP's ~320×240 are scaled by s.

internal const val TAU = 6.2831854820251465
internal fun rnd() = Random.nextInt(32768)
private fun tr(v: Double) = v.toLong().toInt()

/** The lines and dots one frame draws, as triangles with a palette index each. */
internal class Draw8 {
    var v = FloatArray(4096); var n = 0
    var W = 1; var H = 1; var w = 1f
    fun reset(W: Int, H: Int, s: Int) { n = 0; this.W = W; this.H = H; w = max(1, s).toFloat() }
    private fun push(x: Float, y: Float, c: Float) {
        if (n + 3 > v.size) v = v.copyOf(v.size * 2)
        v[n++] = x; v[n++] = y; v[n++] = c
    }
    fun quad(ax: Float, ay: Float, bx: Float, by: Float, cx: Float, cy: Float, dx: Float, dy: Float, c: Int) {
        val f = (c and 255).toFloat()
        push(ax, ay, f); push(bx, by, f); push(cx, cy, f); push(ax, ay, f); push(cx, cy, f); push(dx, dy, f)
    }
    fun rect(x: Float, y: Float, rw: Float, rh: Float, c: Int) = quad(x, y, x + rw, y, x + rw, y + rh, x, y + rh, c)
    fun dot(x: Double, y: Double, c: Int) {
        val x0 = (x - w / 2 + 0.5).roundToInt().toFloat(); val y0 = (y - w / 2 + 0.5).roundToInt().toFloat()
        rect(x0, y0, w, w, c)
    }
    fun line(x1i: Double, y1i: Double, x2i: Double, y2i: Double, c: Int) {
        val dx = x2i - x1i; val dy = y2i - y1i; val len = hypot(dx, dy); val h = w / 2.0
        if (len < 0.5) return dot(x1i, y1i, c)
        val ux = dx / len * h; val uy = dy / len * h; val nx = -uy; val ny = ux
        val x1 = x1i + 0.5 - ux; val y1 = y1i + 0.5 - uy; val x2 = x2i + 0.5 + ux; val y2 = y2i + 0.5 + uy
        quad((x1 + nx).toFloat(), (y1 + ny).toFloat(), (x2 + nx).toFloat(), (y2 + ny).toFloat(),
            (x2 - nx).toFloat(), (y2 - ny).toFloat(), (x1 - nx).toFloat(), (y1 - ny).toFloat(), c)
    }
    fun border(c: Int) {
        val Wf = W.toFloat(); val Hf = H.toFloat()
        rect(0f, 0f, Wf, w, c); rect(0f, Hf - w, Wf, w, c); rect(0f, 0f, w, Hf, c); rect(Wf - w, 0f, w, Hf, c)
    }
    /** CBatterySurface::DrawJCurve: round a centre, radius easing with a quarter sine, colour c1→c2. */
    fun jcurve(x1: Double, y1: Double, x2: Double, y2: Double, cx: Double, cy: Double, steps: Int, c1: Int, c2: Int) {
        if (steps <= 0) return
        val ax = x1 - cx; val ay = y1 - cy; val bx = x2 - cx; val by = y2 - cy
        val r1 = hypot(ax, ay); val dr = hypot(bx, by) - r1
        val a1 = if (ax == 0.0 && ay == 0.0) 0.0 else atan2(ay, ax)
        val a2 = if (bx == 0.0 && by == 0.0) 0.0 else atan2(by, bx)
        var da = a2 - a1
        if (da > PI) da -= TAU else if (da < -PI) da += TAU
        val step = da / steps; val ph = PI / (2 * steps); val cs = (c2 - c1).toDouble() / steps
        var px = x1; var py = y1; var a = a1; var t = 0.0; var c = c1.toDouble()
        repeat(steps) {
            a += step; t += ph; c += cs
            val r = r1 + dr * sin(t)
            val qx = tr(cx + cos(a) * r).toDouble(); val qy = tr(cy + sin(a) * r).toDouble()
            line(px, py, qx, qy, tr(c))
            px = qx; py = qy
        }
    }
}

/** 4096 bytes like WMP's TimedLevel: freq L, freq R, wave L, wave R. */
internal class Lv(var b: ByteArray) {
    fun fl(i: Int) = b[i and 1023].toInt() and 255
    fun fr(i: Int) = b[1024 + (i and 1023)].toInt() and 255
    fun wl(i: Int) = b[2048 + (i and 1023)].toInt() and 255
    fun wr(i: Int) = b[3072 + (i and 1023)].toInt() and 255
}

internal typealias Effect = (Draw8, Lv) -> Unit

internal fun makeEffect(name: String, p: DoubleArray): Effect? = when (name) {
    "CEdgeGradiant" -> {
        var c = 0; var step = 1
        { d: Draw8, _: Lv -> if (c < 0 || c > 255) step = -step; c += step; d.border(c and 255) }
    }
    "CCosEdgeGradiant" -> {
        var ph = 0.0
        { d: Draw8, _: Lv -> ph += p[0]; if (ph > TAU) ph = 0.0; d.border(tr(cos(ph) * 253 + 1) and 255) }
    }
    "CWaveEdge" -> { d: Draw8, L: Lv ->
        val spec = p[0] != 0.0; val w = d.w
        var x = 0f; var i = 0
        while (x < d.W) { d.rect(x, 0f, w, w, if (spec) L.fl(i) else L.wl(i)); d.rect(x, d.H - w, w, w, if (spec) L.fr(i) else L.wr(i)); x += w; i++ }
        var y = 0f; i = 0
        while (y < d.H) { d.rect(0f, y, w, w, if (spec) L.fl(i) else L.wl(i)); d.rect(d.W - w, y, w, w, if (spec) L.fr(i) else L.wr(i)); y += w; i++ }
    }
    "CSpectrumEdge" -> {
        val hist = IntArray(16); var idx = 0
        effect@{ d: Draw8, L: Lv ->
            if (p[1] == 0.0 || !(p[2] > 0)) return@effect
            val n = tr(p[2])
            if (n > 15 || tr(p[1]) >= 1023) return@effect
            idx = (idx + 1) % n; hist[idx] = 0
            var i = 0
            while (i < p[1]) { hist[idx] += L.fr(i + 1) + L.fl(i); i += 2 }
            var tot = 0; var k = 0
            while (k < p[2]) { tot += hist[k]; k++ }
            var v = tr(tot / (p[2] * p[1])) and 255
            if (p[0] == 0.0) v = 255 - v else if (p[0] > 5) v = tr(v * 0.9)
            d.border(v)
        }
    }
    "CEdgeTrace" -> {
        var off = 0
        { d: Draw8, _: Lv ->
            val s = d.w; val Wb = (d.W / s).roundToInt(); val Hb = (d.H / s).roundToInt(); val gap = max(1, tr(p[0]))
            off = (off + 1) % gap + 3
            fun put(x: Int, y: Int, v: Int) = d.rect(x * s, y * s, s, s, v)
            var e = off
            while (e < Wb - 4) { put(e - 3, 0, 245); put(e - 2, 0, 255); put(e - 1, 0, 255); put(e, 0, 245); put(e - 2, 1, 245); put(e - 1, 1, 245); e += gap }
            e = max(3, e - Wb)
            while (e < Hb - 4) { put(Wb - 1, e - 3, 245); put(Wb - 1, e - 2, 255); put(Wb - 1, e - 1, 255); put(Wb - 1, e, 245); put(Wb - 2, e - 2, 245); put(Wb - 2, e - 1, 245); e += gap }
            e = max(3, e - Hb)
            while (e < Wb - 4) { val x = Wb - 1 - e; put(x - 2, Hb - 1, 245); put(x - 1, Hb - 1, 255); put(x, Hb - 1, 255); put(x + 1, Hb - 1, 245); put(x - 1, Hb - 2, 245); put(x, Hb - 2, 245); e += gap }
            e = max(3, e - Wb)
            while (e < Hb - 4) { val y = Hb - 1 - e; put(0, y - 2, 245); put(0, y - 1, 255); put(0, y, 255); put(0, y + 1, 245); put(1, y - 1, 245); put(1, y, 245); e += gap }
        }
    }
    "CCircleWaveform" -> {
        var rot = 0.0
        val mode = tr(p[0]); val circles = tr(p[1]); val frac = min(1.0, p[2]);
        { d: Draw8, L: Lv ->
            val W = d.W; val H = d.H; val s = d.w
            val amp = tr(L.fl(0) / 256.0 * (H shr 1)).toDouble()
            val n = tr(frac * 1024)
            for (c in 0 until circles) {
                var cx = (W shr 1).toDouble(); var cy = (H shr 1).toDouble()
                if (circles > 1) {
                    val th = TAU / p[1] * c + rot; val k = W shr 3
                    cx += tr(cos(th) * k); cy += tr(sin(th) * k)
                }
                var ax = 0.0; var ay = 0.0; var bx = 0.0; var by = 0.0
                for (j in 0 until n) {
                    val ang = j.toDouble() / n * PI
                    val c1: Int; val c2: Int
                    when (mode) {
                        0 -> { c1 = abs(L.wl(j) - 128) * 2; c2 = abs(L.wr(j) - 128) * 2 }
                        1 -> { c1 = L.wl(j); c2 = L.wr(j) }
                        2 -> { c1 = 255; c2 = 255 }
                        else -> { val v = tr(j.toDouble() / n * 768); c1 = if ((v shr 8) and 1 == 0) v and 255 else 255 - (v and 255); c2 = c1 }
                    }
                    val r1 = amp * (L.wl(j) / 256.0) + 20 * s; val r2 = amp * (L.wr(j) / 256.0) + 20 * s
                    val co = cos(ang); val si = sin(ang)
                    val x1 = cx + tr(co * r1); val y1 = cy + tr(si * r1)
                    val x2 = cx + tr(co * r2); val y2 = cy - tr(si * r2)
                    if (j > 0) { d.line(ax, ay, x1, y1, c1); d.line(bx, by, x2, y2, c2) }
                    ax = x1; ay = y1; bx = x2; by = y2
                }
            }
            rot += 0.04908738657832146
        }
    }
    "CJiggyScribble" -> {
        var rot = 0.0
        { d: Draw8, L: Lv ->
            val lines = p[6] == 9.0; val s = d.w
            val lvl = (L.fr(3) + L.fr(5) + L.fr(1) + L.fl(4) + L.fl(2) + L.fl(0)) / 1530.0
            val big = lvl * (p[1] - p[0]) * s; val small = p[0] * s
            rot += p[4]; if (rot > TAU) rot -= TAU
            val cx = (d.W shr 1).toDouble(); val cy = (d.H shr 1).toDouble()
            val n = tr(p[2]); val dt = if (p[2] == 0.0) TAU else TAU / p[2]
            fun at(t: Double): Pair<Double, Double> {
                val X = small * cos(p[3] * t) + big * cos(t); val Y = small * sin(p[3] * t) + big * sin(t)
                val r = hypot(X, Y); val a = atan2(X, Y) + rot
                return Pair(cos(a) * r + cx, sin(a) * r + cy)
            }
            var (px, py) = at(0.0); var t = 0.0
            for (i in 0 until n) {
                val (x, y) = at(t)
                if (lines) d.line(tr(px).toDouble(), tr(py).toDouble(), tr(x).toDouble(), tr(y).toDouble(), 255)
                else if (x > 0 && y > 0 && x < d.W && y < d.H) d.dot(x, y, 255)
                px = x; py = y; t += dt
            }
        }
    }
    "CJDar" -> {
        var bx = (rnd() % 200).toDouble(); var by = (rnd() % 200).toDouble()
        var vx = rnd() / 32767.0; var vy = rnd() / 32767.0
        var colour = rnd() and 255; var angle = rnd() / 32767.0 * PI; var toggle = 0; var placed = false
        effect@{ d: Draw8, L: Lv ->
            if (p[3] == 0.0) return@effect
            val W = d.W; val H = d.H; val s = d.w
            if (!placed) { bx *= W / 320.0; by *= H / 240.0; placed = true }
            val segs = tr(p[3])
            bx += 6 * s * vx; by += 6 * s * vy // JBall::move
            if ((bx >= W && vx > 0) || (bx <= 0 && vx < 0)) vx = -vx
            if ((by >= H && vy > 0) || (by <= 0 && vy < 0)) vy = -vy
            val lv = (L.fr(0) + L.fl(1) + L.fl(0)) / 9000.0
            colour = (colour + tr(6 * lv)) and 255
            angle += lv; if (angle > TAU) angle -= TAU
            val cx = (W shr 1).toDouble(); val cy = (H shr 1).toDouble(); val jit = rnd() % max(1, W shr 1)
            var total = 0
            for (i in 0 until 1024) total += L.fl(i) + L.fr(i)
            val per = 1024 / segs
            if (total == 0 || per == 0) return@effect
            var px = cx; var py = cy; var cum = 0
            for (k in 0 until segs) {
                var seg = 0
                var i = 1023 - k * per
                while (i > 1023 - (k + 1) * per && i >= 0) { seg += L.fl(i) + L.fr(i); i-- }
                cum += seg
                val r = cum.toDouble() * jit / total
                var off = seg / (per * 2.0 * 255) * p[4]
                val flip = when (tr(p[1])) { 0 -> k and 1; 1 -> { toggle = (toggle + 1) and 1; toggle }; else -> rnd() and 1 }
                if (flip == 1) off = -off
                val a = angle + off
                val x = tr(cos(a) * r) + cx; val y = tr(sin(a) * r) + cy
                d.jcurve(px, py, x, y, bx, by, 100, colour, 255)
                if (p[2] == 0.0) d.jcurve(W - px, H - py, W - x, H - y, W - bx, H - by, 100, colour, 255)
                px = x; py = y
            }
        }
    }
    "CDotPlane" -> {
        val N = max(2, tr(p[0])); val flags = tr(p[1])
        val h = FloatArray(N * N); val vel = FloatArray(N * N); val z = FloatArray(N) { -N * 0.5f + it }
        var head = 0; var ax = 0.0; var ay = 0.0; var az = 0.0
        { d: Draw8, L: Lv ->
            val W = d.W; val H = d.H
            head = (head + 1) % N
            var k = 1
            for (i in 0 until N) {
                val v = max(L.fl(k), L.fr(k)) shr 2
                h[head * N + i] = v * v * 0.015f; vel[head * N + i] = 0f
                k = max((k * 1.096).toInt(), k + 1)
            }
            z[head] = -N * 0.5f
            for (r in 0 until N) {
                if (r == head) continue
                z[r] += 1f
                for (i in 0 until N) {
                    val q = r * N + i
                    if (h[q] > 0) { h[q] = max(0f, h[q] - vel[q]); vel[q] += 0.01f }
                }
            }
            if (flags and 1 != 0) ax = (ax + TAU / 300) % TAU
            if (flags and 2 != 0) ay = (ay + TAU / 300) % TAU
            if (flags and 4 != 0) az = (az + TAU / 300) % TAU
            val dist = (if (p[3] != 0.0) p[3] else 384.0) / 384 * N * 1.9
            val f = min(W, H) * 1.25
            val el = hypot(hypot(0.62, 0.55), 0.56)
            val fx = -0.62 / el; val fy = -0.55 / el; val fz = -0.56 / el
            var rx = -fz; var rz = fx; val rl = hypot(rx, rz); rx /= rl; rz /= rl
            val ux = -rz * fy; val uy = rz * fx - rx * fz; val uz = rx * fy
            val cX = cos(ax); val sX = sin(ax); val cY = cos(ay); val sY = sin(ay); val cZ = cos(az); val sZ = sin(az)
            for (r in 0 until N) for (i in 0 until N) {
                var x = i - N / 2.0; var y = h[r * N + i] * 0.35; var zz = z[r].toDouble()
                var t = y * cX - zz * sX; zz = y * sX + zz * cX; y = t
                t = x * cY - zz * sY; zz = x * sY + zz * cY; x = t
                t = x * cZ - y * sZ; y = x * sZ + y * cZ; x = t
                val px = x + fx * dist; val py = y + fy * dist; val pz = zz + fz * dist
                val cxv = px * rx + pz * rz; val cyv = px * ux + py * uy + pz * uz; val czv = px * fx + py * fy + pz * fz
                if (czv <= 0.1) continue
                val sx = W / 2.0 + cxv / czv * f; val sy = H / 2.0 - cyv / czv * f
                if (sx >= 0 && sy >= 0 && sx < W && sy < H) d.dot(sx, sy, 254)
            }
        }
    }
    else -> null
}
