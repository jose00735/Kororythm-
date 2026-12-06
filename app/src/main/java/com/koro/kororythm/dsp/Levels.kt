package com.koro.kororythm.dsp

import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.sqrt

/**
 * What Windows Media Player hands its visualizations (a TimedLevel), 30 times a second:
 * 4096 bytes = spectrum of the left and right channel (1024 bytes each, from the lowest
 * frequency up to half the sample rate, -72..0 dB onto 0..255), then the last 1024 samples
 * of each channel's waveform as bytes centred on 128. Battery reads these.
 */
class LevelsAnalyzer(sampleRate: Int) {
    val hop: Int = max(1, sampleRate / 30)
    private val n = 2048
    private val fft = Fft(n)
    private val window = DoubleArray(n) { 0.5 - 0.5 * cos(2 * PI * it / (n - 1)) }
    private val left = FloatArray(n)
    private val right = FloatArray(n)
    private var pos = 0
    private var since = 0
    private val re = DoubleArray(n)
    private val im = DoubleArray(n)

    /** Feeds one stereo frame; calls [emit] when a new TimedLevel is ready. */
    fun feed(l: Float, r: Float, emit: (ByteArray) -> Unit) {
        left[pos] = l; right[pos] = r
        pos = (pos + 1) and (n - 1)
        if (++since >= hop) { since = 0; emit(analyze()) }
    }

    private fun spectrum(src: FloatArray, out: ByteArray, at: Int) {
        for (i in 0 until n) { re[i] = src[(pos + i) and (n - 1)] * window[i]; im[i] = 0.0 }
        fft.transform(re, im)
        val norm = 4.0 / n
        for (i in 0 until 1024) {
            val k = minOf(i + 1, n / 2 - 1) // skip the DC bin, like WMP's lowest band
            val mag = sqrt(re[k] * re[k] + im[k] * im[k]) * norm
            val db = 20 * log10(mag + 1e-9)
            out[at + i] = ((db + 72) / 72 * 255).coerceIn(0.0, 255.0).toInt().toByte()
        }
    }

    private fun analyze(): ByteArray {
        val out = ByteArray(4096)
        spectrum(left, out, 0)
        spectrum(right, out, 1024)
        for (i in 0 until 1024) {
            val j = (pos + n - 1024 + i) and (n - 1)
            out[2048 + i] = (128 + left[j] * 127).coerceIn(0f, 255f).toInt().toByte()
            out[3072 + i] = (128 + right[j] * 127).coerceIn(0f, 255f).toInt().toByte()
        }
        return out
    }
}
