package com.koro.kororythm.ui.help

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.koro.kororythm.ui.common.NeonScreen
import com.koro.kororythm.ui.common.NeonTabs
import com.koro.kororythm.ui.common.NeonTextField
import com.koro.kororythm.ui.skin.Neon
import com.koro.kororythm.ui.skin.NeonButton
import com.koro.kororythm.ui.skin.NeonText
import com.koro.kororythm.ui.skin.neonBorder

/** Where a help topic's button takes you. */
enum class HelpGo { PLAYER, LIBRARY, STYLE, DJ, LYRICS, IMPORT, ALBUM, DOWNLOADS, SYNC }

class HelpTopic(val title: String, val where: String, val steps: List<String>, val go: HelpGo?, val button: String = "TAKE ME THERE", val tags: String = "")

/** Opens Help from anywhere (the parrot, the STYLE sheet); MainActivity watches it. */
object HelpNav {
    var requests by mutableIntStateOf(0)
        private set
    var whatsNew by mutableStateOf(false)
    fun open(whatsNew: Boolean = false) { this.whatsNew = whatsNew; requests++ }

    /** True once per installed version: Help then opens on WHAT'S NEW by itself. */
    fun firstRunOfVersion(context: Context): Boolean {
        val v = runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: return false
        val p = context.getSharedPreferences("help", Context.MODE_PRIVATE)
        val seen = p.getString("seen", null)
        p.edit().putString("seen", v).apply()
        return seen != null && seen != v // not on the very first install: the app is empty then anyway
    }
}

val WHATS_NEW = listOf(
    HelpTopic("Sync no longer gets stuck", "LIBRARY ▸ ⇅ ▸ SYNC", listOf(
        "Songs an interrupted sync had already brought over are filed instead of failing every sync after it (the PC's \"416\").",
        "A song that won't copy is skipped and named at the end; the rest still sync. SYNC again retries it.",
    ), HelpGo.SYNC, "OPEN SYNC"),
    HelpTopic("Problem recorder", "LIBRARY ▸ ⇅ ▸ ● RECORD", listOf(
        "Sync stops or acts strangely? Press ● RECORD, make it happen (start the sync, lock the screen…), then STOP.",
        "Everything the sync did is in a file: it's saved to Download/Kororythm and the share sheet opens to send it. The PC has the same button in its Sync window.",
    ), HelpGo.SYNC, "OPEN SYNC"),
    HelpTopic("Battery, from Windows Media Player 12", "STYLE ▸ Prism, then tap the screen ▸ BATTERY ▾", listOf(
        "The Prism layout now shows Battery, the visualization of Windows Media Player 12, rewritten from its own code at your phone's full resolution.",
        "All 25 presets (brightsphere, sepiaswirl, the world…) or Randomization, which changes preset every 20–40 seconds. The Prism light show is still there in the same list.",
    ), HelpGo.STYLE, "OPEN STYLE"),
    HelpTopic("Faster sync", "LIBRARY ▸ ⇅", listOf(
        "Three songs move at a time, and syncing goes on with the screen locked.",
        "It picks the fastest link to the PC by itself: USB tethering, then the USB cable, then Wi-Fi. The speed and the link show while it works.",
    ), HelpGo.SYNC, "OPEN SYNC"),
    HelpTopic("Remote for your PC", "LIBRARY ▸ ⇅ ▸ REMOTE (next to a paired PC)",
        listOf("Control the music playing on the PC from the phone: cover, seek, play/pause, skip, volume, its queue, search and playlists."), HelpGo.SYNC, "OPEN SYNC"),
    HelpTopic("Help is here", "Tap the parrot (top-left) or STYLE ▸ HELP",
        listOf("Every feature with where to find it and a button that takes you there."), null),
    HelpTopic("iPod menus only in the Pod layout", "STYLE ▸ Pod, then press MENU on the wheel",
        listOf("The click-wheel browse button in the other layouts is gone."), HelpGo.STYLE, "OPEN STYLE"),
)

val TOPICS = listOf(
    HelpTopic("Add your music", "LIBRARY ▸ IMPORT", listOf(
        "IMPORT walks you through picking folders or files; the library finds FLAC and MP3 in them.",
        "↻ in the library rescans. + ALBUM builds an album from loose files with its cover and tags.",
    ), HelpGo.IMPORT, "IMPORT", "folder add start setup"),
    HelpTopic("Library, queue and playlists", "LIBRARY (button on the player)", listOf(
        "Tabs: TRACKS, ALBUMS, ARTISTS, GENRES, PLAYLISTS, plus decade filters.",
        "Tap a song to play it. Its ⋮ menu: Play next, Add to end of queue, Add to playlist…, Edit tags & file name, Share…, Lyrics, Upgrade quality, Delete.",
        "On the Classic player, SAVE ☰ turns the queue into a playlist.",
    ), HelpGo.LIBRARY, "OPEN LIBRARY", "queue play next playlist tabs"),
    HelpTopic("Layouts and skins", "STYLE (top of the player)", listOf(
        "Layouts: Classic (Winamp), Cover Stage (cover flow), Pod (iPod with click wheel) and Prism (full screen with a Windows 7 control bar, showing Battery from Windows Media Player 12 or the Prism light show: tap the screen ▸ BATTERY ▾ to choose).",
        "Skins: Neon, HiFi, Pod, Chrome Deck.",
        "Pod: turn the wheel to move, centre to open or play, MENU to go back; Music ▸ Playlists, Artists, Albums, Songs, Genres, Decades.",
    ), HelpGo.STYLE, "OPEN STYLE", "classic cover pod prism skin look wheel"),
    HelpTopic("Equalizer and bit-perfect", "Classic layout: the EQ panel on the player", listOf(
        "ON / BOOST / PRESET / RESET, 10 bands and preamp.",
        "With a USB DAC plugged in, the BP badge shows bit-perfect output (the EQ and DJ effects are bypassed then).",
    ), HelpGo.PLAYER, "OPEN PLAYER", "eq boost preset dac bit perfect"),
    HelpTopic("DJ", "Classic layout: DJ on the player", listOf(
        "Transitions for Next and auto-mix (crossfade, echo out, filter sweep, vinyl brake, rewind, scratch) with a length.",
        "Tempo ±8 % with KEY LOCK; effect pads (echo, flanger, gate, bitcrush, repeat ½ / ¼, filter).",
        "Hot cues A–D: tap an empty pad to save, tap again to jump, long-press to clear. ANALYZE measures BPM and loudness for volume levelling.",
    ), HelpGo.DJ, "OPEN DJ", "transition crossfade tempo key lock effects cues bpm"),
    HelpTopic("Lyrics", "♪ on the player, or ⋮ on a song ▸ Lyrics", listOf(
        "Lyrics drop down over any screen; synced lines light up as they're sung.",
        "FIND LYRICS searches LRCLIB; you can save them into the file so every player sees them.",
    ), HelpGo.LYRICS, "OPEN LYRICS", "lrc karaoke synced"),
    HelpTopic("Download music", "LIBRARY ▸ ⇩ — or share a link to Kororythm from another app", listOf(
        "Paste or share a YouTube link, pick songs, and they're saved as tagged audio in your library.",
        "Upgrade quality (⋮ on a song) looks for a better FLAC or MP3 of a song you already have.",
    ), HelpGo.DOWNLOADS, "OPEN DOWNLOADS", "youtube link share upgrade"),
    HelpTopic("Sync with your PC", "LIBRARY ▸ ⇅", listOf(
        "On the PC: Kororythm for Windows ▸ SYNC (or Ctrl+Y) ▸ PAIR A PHONE shows a 6-digit code.",
        "Here: pick the PC (or TYPE AN ADDRESS), enter the code, then SYNC: songs both ways, playlists and play counts.",
        "WHAT TO SYNC: only some playlists, space to keep free, hi-res as 16-bit, auto-sync on Wi-Fi while charging.",
        "No Wi-Fi? Turn on USB tethering and tap ↻ FIND, or plug in with USB debugging and let the PC's USE USB CABLE link you.",
    ), HelpGo.SYNC, "OPEN SYNC", "pair code wifi cable usb itunes"),
    HelpTopic("Use the phone as a remote", "LIBRARY ▸ ⇅ ▸ REMOTE", listOf(
        "After pairing, REMOTE controls the PC's music like a phone controls YouTube on a TV.",
    ), HelpGo.SYNC, "OPEN SYNC", "remote control tv"),
)

/** Help: what's new in this version, and where everything is, with buttons that go there. */
@Composable
fun HelpScreen(onClose: () -> Unit, onGo: (HelpGo) -> Unit, startOnWhatsNew: Boolean = false) {
    var tab by remember { mutableIntStateOf(if (startOnWhatsNew) 0 else 1) }
    var q by remember { mutableStateOf("") }
    NeonScreen(title = "HELP", onBack = onClose) {
        Column(Modifier.fillMaxSize().padding(horizontal = 12.dp)) {
            NeonTextField(q, { q = it; if (it.isNotBlank()) tab = 1 }, Modifier.fillMaxWidth(), placeholder = "Search help (lyrics, sync, crossfade…)")
            Spacer(Modifier.height(6.dp))
            NeonTabs(listOf("WHAT'S NEW", "HOW TO"), tab, { tab = it })
            Spacer(Modifier.height(8.dp))
            val list = if (tab == 0) WHATS_NEW else TOPICS.filter { t ->
                q.isBlank() || (t.title + " " + t.where + " " + t.tags + " " + t.steps.joinToString(" ")).contains(q.trim(), ignoreCase = true)
            }
            if (list.isEmpty()) NeonText("Nothing matches “$q”.", size = 12.sp, color = Neon.Dim, glow = null)
            LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                items(list) { t -> TopicCard(t, onGo) }
                item { Spacer(Modifier.height(24.dp)) }
            }
        }
    }
}

@Composable
private fun TopicCard(t: HelpTopic, onGo: (HelpGo) -> Unit) {
    Column(Modifier.fillMaxWidth().neonBorder(Neon.Cyan, 8.dp, 0.45f).padding(12.dp)) {
        NeonText(t.title, size = 14.sp, weight = FontWeight.Bold)
        Spacer(Modifier.height(3.dp))
        Row {
            NeonText("WHERE ", size = 10.sp, color = Neon.Orange, glow = null, weight = FontWeight.Bold)
            NeonText(t.where, size = 11.sp, color = Neon.Dim, glow = null, maxLines = 3)
        }
        Spacer(Modifier.height(4.dp))
        t.steps.forEach { s ->
            Row(Modifier.padding(top = 3.dp)) {
                NeonText("•", Modifier.width(12.dp), size = 12.sp, color = Neon.Cyan, glow = null)
                NeonText(s, size = 12.sp, glow = null, maxLines = 6)
            }
        }
        t.go?.let { g ->
            Spacer(Modifier.height(8.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
                NeonButton(t.button, { onGo(g) }, accent = Neon.Orange)
            }
        }
    }
}
