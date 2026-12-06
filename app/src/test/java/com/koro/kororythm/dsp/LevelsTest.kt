package com.koro.kororythm.dsp

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.PI
import kotlin.math.sin

class LevelsTest {
    @Test fun sineLightsItsBinAndWaveIsCentred() {
        val rate = 44100
        val a = LevelsAnalyzer(rate)
        var got: ByteArray? = null
        val f = 2153.3 // bin 100 of a 2048-point FFT at 44.1 kHz
        for (i in 0 until rate / 10) {
            val l = (0.5 * sin(2 * PI * f * i / rate)).toFloat()
            a.feed(l, 0f) { got = it }
        }
        val b = got!!
        assertEquals(4096, b.size)
        val left = IntArray(1024) { b[it].toInt() and 255 }
        val peak = left.indices.maxBy { left[it] }
        assertTrue("peak at $peak", peak in 98..100) // byte i is FFT bin i + 1
        assertTrue(left[peak] > 200)
        assertTrue((b[1024 + 99].toInt() and 255) < 20) // silent right channel
        assertEquals(128, b[3072 + 5].toInt() and 255)
        val wave = IntArray(1024) { b[2048 + it].toInt() and 255 }
        assertTrue(wave.max() > 180 && wave.min() < 76)
    }
}
