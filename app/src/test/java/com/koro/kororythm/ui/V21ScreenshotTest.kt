package com.koro.kororythm.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.cash.paparazzi.DeviceConfig
import app.cash.paparazzi.Paparazzi
import com.koro.kororythm.sync.Flight
import com.koro.kororythm.sync.SyncPhase
import com.koro.kororythm.sync.SyncUi
import com.koro.kororythm.ui.skin.GridBackground
import com.koro.kororythm.ui.skin.SkinId
import com.koro.kororythm.ui.skin.SkinState
import com.koro.kororythm.ui.sync.SyncStage
import org.junit.After
import org.junit.Rule
import org.junit.Test

/** v2.1: the sync animation — radar, covers flying both ways, the parrot landing. */
class V21ScreenshotTest {
    @get:Rule val paparazzi = Paparazzi(
        deviceConfig = DeviceConfig.PIXEL_6,
        theme = "android:Theme.Material.NoActionBar",
        showSystemUi = false,
        maxPercentDifference = 0.1,
    )

    @After fun reset() = SkinState.set(SkinId.NEON)

    private val moving = SyncUi(SyncPhase.MOVING, "JOSE-PC", done = 3, total = 8, bytes = 41_000_000, totalBytes = 96_000_000, current = "Neon Runway")
    private val now = 1_000_000L

    private fun stages(name: String) = paparazzi.snapshot(name) {
        androidx.compose.foundation.layout.Box {
            GridBackground(1f)
            Column(Modifier.padding(12.dp)) {
                val m = Modifier.fillMaxWidth().height(230.dp).padding(bottom = 10.dp)
                SyncStage(SyncUi(), searching = true, modifier = m, frozenMs = now)
                SyncStage(moving, false, m, frozenMs = now, demoFlights = listOf(Flight(true, "a", null) to 0.35f, Flight(false, "b", null) to 0.22f), demoElapsed = 2f)
                SyncStage(moving.copy(phase = SyncPhase.DONE), false, m, frozenMs = now, demoElapsed = 1.6f)
            }
        }
    }

    @Test fun neon() = stages("210_sync_neon")

    @Test fun help() {
        paparazzi.snapshot("213_help_whats_new") { com.koro.kororythm.ui.help.HelpScreen({}, {}, startOnWhatsNew = true) }
        paparazzi.snapshot("214_help_how_to") { com.koro.kororythm.ui.help.HelpScreen({}, {}) }
    }

    @Test fun remote() {
        val q = listOf(
            com.koro.kororythm.sync.RemoteTrack("1", "Neon Runway", "Grid Pilots", "Runways", 252_000, false),
            com.koro.kororythm.sync.RemoteTrack("2", "Lightcycle Lullaby", "Grid Pilots", "Runways", 231_000, false),
            com.koro.kororythm.sync.RemoteTrack("3", "Midnight Circuit", "Voltage Bloom", "Bloomfield", 198_000, false, queued = true),
            com.koro.kororythm.sync.RemoteTrack("4", "Analog Horizon", "Static Coast", "Coastlines", 305_000, false),
        )
        val st = com.koro.kororythm.sync.RemoteState(pc = "JOSE-PC", track = q[1], playing = true, positionMs = 83_000, durationMs = 231_000,
            at = now, volume = 0.7, shuffle = true, repeat = "all", cur = 1, queue = q, source = "Road trip")
        val pc = com.koro.kororythm.sync.PairedPc("JOSE-PC", "192.168.1.20", 47800, "be6669f1".padEnd(64, '0'), "t")
        paparazzi.snapshot("212_remote") { com.koro.kororythm.ui.sync.RemoteScreen(pc, onClose = {}, preview = st) }
    }
    @Test fun pod() { SkinState.set(SkinId.POD); stages("211_sync_pod") }
}
