package com.koro.kororythm.ui.viz.battery

import android.content.Context
import android.opengl.GLSurfaceView
import androidx.annotation.OptIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.util.UnstableApi
import com.koro.kororythm.AudioBus
import com.koro.kororythm.dsp.SpectrumTap
import kotlinx.coroutines.delay

/** Which visualization the Prism layout shows, and which Battery preset; remembered. */
object VisChoice {
    const val RANDOM = "Randomization"
    var battery by mutableStateOf(true)
        private set
    var preset by mutableStateOf(RANDOM)
        private set
    private var loaded = false

    fun load(ctx: Context) {
        if (loaded) return
        loaded = true
        val p = ctx.getSharedPreferences("viz", Context.MODE_PRIVATE)
        battery = p.getString("mode", "battery") == "battery"
        preset = p.getString("battery", RANDOM) ?: RANDOM
    }

    fun set(ctx: Context, battery: Boolean, preset: String = this.preset) {
        this.battery = battery; this.preset = preset
        ctx.getSharedPreferences("viz", Context.MODE_PRIVATE).edit()
            .putString("mode", if (battery) "battery" else "prism").putString("battery", preset).apply()
    }
}

/**
 * Battery on screen. Reads one TimedLevel per Battery frame from [SpectrumTap] (which works
 * them out only while this is shown); with nothing playing the picture blurs away.
 * [preset] is a preset name or [VisChoice.RANDOM] for a new preset every 20–40 s.
 */
@OptIn(UnstableApi::class)
@Composable
fun BatteryView(preset: String, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    val presets = remember { BatteryPresets.all(ctx) }
    val renderer = remember {
        val silent = ByteArray(4096).also { for (i in 2048 until 4096) it[i] = 128.toByte() }
        var last: ByteArray? = null
        BatteryRenderer({
            if (!AudioBus.playing.value) { last = null; null }
            else SpectrumTap.pollLevels()?.also { last = it } ?: last ?: silent
        })
    }
    DisposableEffect(Unit) {
        SpectrumTap.wantLevels = true
        onDispose { SpectrumTap.wantLevels = false }
    }
    LaunchedEffect(preset) {
        if (preset != VisChoice.RANDOM) {
            renderer.load(presets.firstOrNull { it.name == preset } ?: presets.first())
        } else while (true) {
            val cur = renderer.current
            renderer.load(presets.filter { it !== cur }.random())
            delay(20_000L + (Math.random() * 20_000).toLong())
        }
    }
    AndroidView(
        factory = { c ->
            GLSurfaceView(c).apply {
                setEGLContextClientVersion(3)
                preserveEGLContextOnPause = true
                setRenderer(renderer)
                renderMode = GLSurfaceView.RENDERMODE_CONTINUOUSLY
            }
        },
        modifier = modifier,
        onRelease = { it.onPause() },
    )
}
