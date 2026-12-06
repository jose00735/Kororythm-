package com.koro.kororythm.ui.viz.battery

import android.content.Context
import android.opengl.GLES30
import android.opengl.GLSurfaceView
import org.json.JSONArray
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

// BATTERY, Windows Media Player 12's visualization, rewritten from wmp.dll (the same
// engine as desktop/frontend/js/battery.js). Battery keeps an 8-bit picture whose
// values index a 256-colour palette. Each frame (30 a second) it runs the preset's
// "pre" effects, moves every pixel with the preset's shift, runs the "post" effects,
// then blurs it with a five-pixel plus and fades it one step (never below 1).

class BatteryPreset(val name: String, internal val pre: List<Pair<String, DoubleArray>>, internal val shift: Pair<String, DoubleArray>,
                    internal val post: List<Pair<String, DoubleArray>>, internal val pal: ByteArray?)

object BatteryPresets {
    @Volatile private var cache: List<BatteryPreset>? = null

    /** The 25 presets WMP 12 installs (REGISTRY 10160 in wmp.dll), with wmploc.dll's names. */
    fun all(ctx: Context): List<BatteryPreset> = cache ?: synchronized(this) {
        cache ?: run {
            val arr = JSONArray(ctx.assets.open("battery_presets.json").bufferedReader().readText())
            fun eff(o: org.json.JSONObject): Pair<String, DoubleArray> {
                val p = o.getJSONArray("p"); return o.getString("c") to DoubleArray(8) { p.optDouble(it, 0.0) }
            }
            fun list(a: JSONArray) = (0 until a.length()).map { eff(a.getJSONObject(it)) }
            (0 until arr.length()).map { i ->
                val o = arr.getJSONObject(i)
                val pal = if (o.isNull("pal")) null else o.getString("pal").let { h -> ByteArray(768) { h.substring(it * 2, it * 2 + 2).toInt(16).toByte() } }
                BatteryPreset(o.getString("name"), list(o.getJSONArray("pre")), eff(o.getJSONObject("shift")), list(o.getJSONArray("post")), pal)
            }.also { cache = it }
        }
    }
}

/** CRenderData::RandomTransition: a dark stop, a light stop and random ones, sorted by brightness. */
internal fun randomPalette(): ByteArray {
    val n = (if (rnd() % 10 != 0) rnd() % 4 else rnd() % 10) + 2
    val inv = rnd() % 10 == 0
    val stops = mutableListOf(intArrayOf(rnd() % 32, rnd() % 32, rnd() % 32), intArrayOf(255 - rnd() % 32, 255 - rnd() % 32, 255 - rnd() % 32))
    for (i in 2 until n) stops.add(intArrayOf(rnd() % 256, rnd() % 256, rnd() % 256))
    stops.sortBy { (it[0] + it[1] + it[2]) * if (inv) -1 else 1 }
    val p = ByteArray(768); val seg = 256 / (n - 1)
    var from = 0
    for (k in 0 until n - 1) {
        val to = if (k == n - 2) 255 else from + seg
        for (i in from..to) {
            val t = if (to == from) 0.0 else (i - from).toDouble() / (to - from)
            for (c in 0 until 3) p[i * 3 + c] = (stops[k][c] + (stops[k + 1][c] - stops[k][c]) * t).roundToInt().toByte()
        }
        from = to
    }
    return p
}

private val SHIFT_KIND = mapOf("CLinearShift" to 1, "CRingSpinShift" to 2, "CShiitake" to 3, "CStarburstShift" to 4,
    "CStretchShift" to 5, "CSwirlShift" to 6, "CTileShift" to 7, "CTwirlocity" to 8)

/**
 * Renders Battery into a GLSurfaceView. [levels] is asked for one TimedLevel per Battery
 * frame (null while nothing plays: the picture then blurs away, as in WMP).
 */
class BatteryRenderer(private val levels: () -> ByteArray?, private val maxSide: Int = 1280) : GLSurfaceView.Renderer {
    @Volatile private var pending: BatteryPreset? = null
    @Volatile var current: BatteryPreset? = null; private set

    /** Switches preset on the GL thread (the picture carries on from where it is). */
    fun load(p: BatteryPreset) { pending = p }

    private class Prog(val id: Int, val u: Map<String, Int>, val a: Int, val v: Int)

    private lateinit var shiftP: Prog; private lateinit var boxP: Prog; private lateinit var blurP: Prog
    private lateinit var drawP: Prog; private lateinit var showP: Prog
    private var quadBuf = 0; private var drawBuf = 0; private var palTex = 0
    private val tex = IntArray(3); private val fbo = IntArray(3)
    private var W = 0; private var H = 0; private var s = 1; private var cur = 0
    private var viewW = 1; private var viewH = 1
    private val draw = Draw8()
    private var pre: List<Effect> = emptyList(); private var post: List<Effect> = emptyList()
    private var shiftKind = 0; private var shiftP8 = FloatArray(8)
    private var palFrom = randomPalette(); private var palTo = palFrom; private val palNow = palFrom.copyOf()
    private var palLeft = 0; private var palLen = 0; private var palNext = 0
    private var fadeOut = 0; private var last = 0L; private var acc = 0.0
    private val lv = Lv(ByteArray(4096))
    private val palBuf = ByteBuffer.allocateDirect(768).order(ByteOrder.nativeOrder())
    private var vbo: FloatBuffer = ByteBuffer.allocateDirect(4096 * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()

    private fun compile(vs: String, fs: String): Prog {
        fun sh(type: Int, src: String): Int {
            val s = GLES30.glCreateShader(type)
            GLES30.glShaderSource(s, src); GLES30.glCompileShader(s)
            val ok = IntArray(1); GLES30.glGetShaderiv(s, GLES30.GL_COMPILE_STATUS, ok, 0)
            check(ok[0] != 0) { GLES30.glGetShaderInfoLog(s) }
            return s
        }
        val p = GLES30.glCreateProgram()
        GLES30.glAttachShader(p, sh(GLES30.GL_VERTEX_SHADER, vs)); GLES30.glAttachShader(p, sh(GLES30.GL_FRAGMENT_SHADER, fs))
        GLES30.glBindAttribLocation(p, 0, "a")
        GLES30.glLinkProgram(p)
        val ok = IntArray(1); GLES30.glGetProgramiv(p, GLES30.GL_LINK_STATUS, ok, 0)
        check(ok[0] != 0) { GLES30.glGetProgramInfoLog(p) }
        val u = mutableMapOf<String, Int>()
        for (name in listOf("src", "kind", "p", "size", "s", "d", "fade", "pal", "sim", "view")) {
            val loc = GLES30.glGetUniformLocation(p, if (name == "p") "p[0]" else name)
            if (loc >= 0) u[name] = loc
        }
        return Prog(p, u, GLES30.glGetAttribLocation(p, "a"), GLES30.glGetAttribLocation(p, "v"))
    }

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        shiftP = compile(BatteryShaders.VS_QUAD, BatteryShaders.FS_SHIFT)
        boxP = compile(BatteryShaders.VS_QUAD, BatteryShaders.FS_BOXH)
        blurP = compile(BatteryShaders.VS_QUAD, BatteryShaders.FS_BLUR)
        drawP = compile(BatteryShaders.VS_DRAW, BatteryShaders.FS_DRAW)
        showP = compile(BatteryShaders.VS_QUAD, BatteryShaders.FS_SHOW)
        val b = IntArray(2); GLES30.glGenBuffers(2, b, 0); quadBuf = b[0]; drawBuf = b[1]
        val q = floatArrayOf(-1f, -1f, 1f, -1f, -1f, 1f, -1f, 1f, 1f, -1f, 1f, 1f)
        val qb = ByteBuffer.allocateDirect(q.size * 4).order(ByteOrder.nativeOrder()).asFloatBuffer().put(q).also { it.position(0) }
        GLES30.glBindBuffer(GLES30.GL_ARRAY_BUFFER, quadBuf)
        GLES30.glBufferData(GLES30.GL_ARRAY_BUFFER, q.size * 4, qb, GLES30.GL_STATIC_DRAW)
        val t = IntArray(1); GLES30.glGenTextures(1, t, 0); palTex = t[0]
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, palTex)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MIN_FILTER, GLES30.GL_NEAREST)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MAG_FILTER, GLES30.GL_NEAREST)
        W = 0; H = 0 // a new context: surfaces are made again
        if (current != null && pending == null) pending = current
    }

    override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
        viewW = max(1, width); viewH = max(1, height)
        val k = min(1.0, maxSide.toDouble() / max(viewW, viewH))
        surface(max(1, (viewW * k).roundToInt()), max(1, (viewH * k).roundToInt()))
    }

    private fun surface(w: Int, h: Int) {
        if (W != 0) { GLES30.glDeleteTextures(3, tex, 0); GLES30.glDeleteFramebuffers(3, fbo, 0) }
        GLES30.glGenTextures(3, tex, 0); GLES30.glGenFramebuffers(3, fbo, 0)
        for (i in 0 until 3) {
            GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, tex[i])
            GLES30.glTexImage2D(GLES30.GL_TEXTURE_2D, 0, GLES30.GL_RGBA8, w, h, 0, GLES30.GL_RGBA, GLES30.GL_UNSIGNED_BYTE, null)
            for (k in intArrayOf(GLES30.GL_TEXTURE_MIN_FILTER, GLES30.GL_TEXTURE_MAG_FILTER)) GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, k, GLES30.GL_NEAREST)
            for (k in intArrayOf(GLES30.GL_TEXTURE_WRAP_S, GLES30.GL_TEXTURE_WRAP_T)) GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, k, GLES30.GL_CLAMP_TO_EDGE)
            GLES30.glBindFramebuffer(GLES30.GL_FRAMEBUFFER, fbo[i])
            GLES30.glFramebufferTexture2D(GLES30.GL_FRAMEBUFFER, GLES30.GL_COLOR_ATTACHMENT0, GLES30.GL_TEXTURE_2D, tex[i], 0)
            GLES30.glClearColor(0f, 0f, 0f, 1f); GLES30.glClear(GLES30.GL_COLOR_BUFFER_BIT)
        }
        W = w; H = h; s = sqrt(w.toDouble() * h / (320 * 240)).roundToInt().coerceIn(1, 16); cur = 0
    }

    private fun startPalette(next: ByteArray, frames: Int) {
        palFrom = palNow.copyOf(); palTo = next; palLen = max(1, frames); palLeft = palLen
    }

    private fun apply(p: BatteryPreset) {
        current = p
        pre = p.pre.mapNotNull { makeEffect(it.first, it.second) }
        post = p.post.mapNotNull { makeEffect(it.first, it.second) }
        shiftKind = SHIFT_KIND[p.shift.first] ?: 0
        shiftP8 = FloatArray(8) { p.shift.second[it].toFloat() }
        startPalette(p.pal ?: randomPalette(), 25)
        palNext = if (p.pal != null) 0 else rnd() % 600
    }

    private fun quad() {
        GLES30.glBindBuffer(GLES30.GL_ARRAY_BUFFER, quadBuf)
        GLES30.glEnableVertexAttribArray(0)
        GLES30.glVertexAttribPointer(0, 2, GLES30.GL_FLOAT, false, 0, 0)
        GLES30.glDrawArrays(GLES30.GL_TRIANGLES, 0, 6)
    }
    private fun target(i: Int) { GLES30.glBindFramebuffer(GLES30.GL_FRAMEBUFFER, fbo[i]); GLES30.glViewport(0, 0, W, H) }
    private fun use(p: Prog, srcTex: Int) {
        GLES30.glUseProgram(p.id)
        GLES30.glActiveTexture(GLES30.GL_TEXTURE0); GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, srcTex)
        p.u["src"]?.let { GLES30.glUniform1i(it, 0) }
        p.u["size"]?.let { GLES30.glUniform2f(it, W.toFloat(), H.toFloat()) }
    }

    private fun flush() {
        if (draw.n == 0) return
        target(cur)
        GLES30.glUseProgram(drawP.id)
        drawP.u["size"]?.let { GLES30.glUniform2f(it, W.toFloat(), H.toFloat()) }
        if (vbo.capacity() < draw.n) vbo = ByteBuffer.allocateDirect(draw.v.size * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
        vbo.clear(); vbo.put(draw.v, 0, draw.n); vbo.position(0)
        GLES30.glBindBuffer(GLES30.GL_ARRAY_BUFFER, drawBuf)
        GLES30.glBufferData(GLES30.GL_ARRAY_BUFFER, draw.n * 4, vbo, GLES30.GL_STREAM_DRAW)
        GLES30.glEnableVertexAttribArray(drawP.a); GLES30.glVertexAttribPointer(drawP.a, 2, GLES30.GL_FLOAT, false, 12, 0)
        GLES30.glEnableVertexAttribArray(drawP.v); GLES30.glVertexAttribPointer(drawP.v, 1, GLES30.GL_FLOAT, false, 12, 8)
        GLES30.glDrawArrays(GLES30.GL_TRIANGLES, 0, draw.n / 3)
        GLES30.glDisableVertexAttribArray(drawP.v)
        draw.reset(W, H, s)
    }

    private fun shift() {
        target(1 - cur); use(shiftP, tex[cur])
        shiftP.u["kind"]?.let { GLES30.glUniform1i(it, shiftKind) }
        shiftP.u["p"]?.let { GLES30.glUniform1fv(it, 8, shiftP8, 0) }
        shiftP.u["s"]?.let { GLES30.glUniform1f(it, s.toFloat()) }
        quad(); cur = 1 - cur
    }

    private fun blur() {
        target(2); use(boxP, tex[cur])
        boxP.u["d"]?.let { GLES30.glUniform1f(it, s.toFloat()) }
        quad()
        target(1 - cur); use(blurP, tex[2])
        blurP.u["d"]?.let { GLES30.glUniform1f(it, s.toFloat()) }
        blurP.u["fade"]?.let { GLES30.glUniform1f(it, 1f) }
        quad(); cur = 1 - cur
    }

    private fun palette() {
        if (palLeft > 0) {
            palLeft--
            val t = (palLen - palLeft).toDouble() / palLen
            for (i in 0 until 768) {
                val a = palFrom[i].toInt() and 255; val b = palTo[i].toInt() and 255
                palNow[i] = (a + (b - a) * t).roundToInt().toByte()
            }
        } else if (current?.pal == null && current != null && --palNext <= 0) {
            startPalette(randomPalette(), rnd() % 250)
            palNext = rnd() % 600 + palLen
        }
    }

    private fun step() {
        draw.reset(W, H, s)
        palette()
        val l = levels()
        if (l == null) { if (fadeOut > 0) { fadeOut--; blur() }; return }
        fadeOut = 300
        lv.b = l
        for (e in pre) e(draw, lv)
        flush()
        if (shiftKind != 0) shift()
        for (e in post) e(draw, lv)
        flush()
        blur()
    }

    override fun onDrawFrame(gl: GL10?) {
        pending?.let { pending = null; apply(it) }
        val now = System.nanoTime()
        acc += if (last == 0L) 1 / 30.0 else min(0.25, (now - last) / 1e9)
        last = now
        var n = 0
        while (acc >= 1 / 30.0 && n < 3) { acc -= 1 / 30.0; n++; step() }
        if (acc > 0.2) acc = 0.0
        GLES30.glBindFramebuffer(GLES30.GL_FRAMEBUFFER, 0)
        GLES30.glViewport(0, 0, viewW, viewH)
        GLES30.glUseProgram(showP.id)
        GLES30.glActiveTexture(GLES30.GL_TEXTURE1); GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, palTex)
        palBuf.clear(); palBuf.put(palNow); palBuf.position(0)
        GLES30.glPixelStorei(GLES30.GL_UNPACK_ALIGNMENT, 1)
        GLES30.glTexImage2D(GLES30.GL_TEXTURE_2D, 0, GLES30.GL_RGB8, 256, 1, 0, GLES30.GL_RGB, GLES30.GL_UNSIGNED_BYTE, palBuf)
        GLES30.glActiveTexture(GLES30.GL_TEXTURE0); GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, tex[cur])
        showP.u["src"]?.let { GLES30.glUniform1i(it, 0) }
        showP.u["pal"]?.let { GLES30.glUniform1i(it, 1) }
        showP.u["sim"]?.let { GLES30.glUniform2f(it, W.toFloat(), H.toFloat()) }
        showP.u["view"]?.let { GLES30.glUniform2f(it, viewW.toFloat(), viewH.toFloat()) }
        quad()
    }
}
