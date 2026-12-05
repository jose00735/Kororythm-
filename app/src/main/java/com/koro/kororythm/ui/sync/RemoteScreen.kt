package com.koro.kororythm.ui.sync

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.koro.kororythm.sync.PairedPc
import com.koro.kororythm.sync.RemoteClient
import com.koro.kororythm.sync.RemotePlaylist
import com.koro.kororythm.sync.RemoteState
import com.koro.kororythm.sync.RemoteTrack
import com.koro.kororythm.sync.SyncClient
import com.koro.kororythm.ui.common.ArtThumb
import com.koro.kororythm.ui.common.NeonScreen
import com.koro.kororythm.ui.common.NeonTabs
import com.koro.kororythm.ui.common.NeonTextField
import com.koro.kororythm.ui.player.NeonSeekBar
import com.koro.kororythm.ui.player.TIcon
import com.koro.kororythm.ui.player.TransportButton
import com.koro.kororythm.ui.player.formatTime
import com.koro.kororythm.ui.skin.Neon
import com.koro.kororythm.ui.skin.NeonButton
import com.koro.kororythm.ui.skin.NeonText
import com.koro.kororythm.ui.skin.neonBorder
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * The phone as a remote for the PC, like controlling YouTube on a TV from your phone: what
 * the PC is playing (cover, title, a live seek bar), play / pause / skip, volume, shuffle and
 * repeat, the PC's queue (tap to jump), search its library and its playlists to play or queue.
 */
@Composable
fun RemoteScreen(pc: PairedPc, onClose: () -> Unit, preview: RemoteState? = null) {
    val remote = remember(pc) { RemoteClient(SyncClient(pc.host, pc.port, pc.fp, pc.token)) }
    var st by remember { mutableStateOf(preview ?: RemoteState(pc = pc.name)) }
    var online by remember { mutableStateOf(preview != null) }
    var error by remember { mutableStateOf<String?>(null) }
    var tab by remember { mutableStateOf(0) }
    val scope = rememberCoroutineScope()
    var now by remember { mutableLongStateOf(preview?.at ?: System.currentTimeMillis()) }

    if (preview == null) {
        // Follow the PC live; reconnect after a drop.
        LaunchedEffect(pc) {
            while (true) {
                try {
                    remote.events { kind, d ->
                        online = true; error = null
                        when (kind) {
                            "state" -> st = RemoteState.parse(d)
                            "tick" -> st = st.withTick(d)
                        }
                    }
                } catch (e: Exception) {
                    online = false
                    error = e.message
                }
                delay(2000)
            }
        }
        LaunchedEffect(Unit) { while (true) withFrameMillis { now = System.currentTimeMillis() } }
    }
    fun send(op: String, args: org.json.JSONObject.() -> Unit = {}) {
        scope.launch {
            runCatching { remote.cmd(op, args) }.onSuccess { st = it; error = null }.onFailure { error = it.message }
        }
    }

    NeonScreen(title = "REMOTE", onBack = onClose, backLabel = "◂ SYNC", actions = {
        Box(Modifier.size(10.dp).clip(RoundedCornerShape(50)).background(if (online) Neon.Cyan else Neon.Orange))
    }) {
        Column(Modifier.fillMaxSize().padding(horizontal = 14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                CastIcon(if (online) Neon.Cyan else Neon.Dim)
                Spacer(Modifier.width(8.dp))
                NeonText(
                    if (online) "PLAYING ON ${(st.pc.ifBlank { pc.name }).uppercase()}" else "CONNECTING TO ${pc.name.uppercase()}…",
                    size = 10.sp, color = Neon.Dim, glow = null, spacing = 2.sp,
                )
            }
            error?.takeIf { !online }?.let { NeonText(it, size = 10.sp, color = Neon.Orange, glow = null, maxLines = 2) }
            Spacer(Modifier.height(10.dp))

            // now playing
            Row(verticalAlignment = Alignment.CenterVertically) {
                var art by remember { mutableStateOf<ByteArray?>(null) }
                LaunchedEffect(st.track?.id) {
                    art = st.track?.takeIf { it.hasArt && preview == null }?.let { remote.art(it.id) }
                }
                Box(Modifier.size(124.dp).neonBorder(Neon.Cyan, 10.dp, 0.8f).clip(RoundedCornerShape(10.dp))) {
                    ArtThumb(null, size = 124.dp, bytes = art)
                }
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    NeonText(st.track?.title ?: "Nothing playing", size = 17.sp, weight = FontWeight.Bold, maxLines = 2)
                    st.track?.artist?.let { NeonText(it, size = 12.sp, color = Neon.Dim, glow = null) }
                    st.track?.album?.let { NeonText(it, size = 11.sp, color = Neon.Dim, glow = null) }
                    st.source?.let { NeonText("from $it", Modifier.padding(top = 4.dp), size = 10.sp, color = Neon.Orange, glow = null) }
                }
            }
            Spacer(Modifier.height(10.dp))
            val pos = st.position(now)
            NeonSeekBar(pos, st.durationMs, { ms -> st = st.copy(positionMs = ms, at = System.currentTimeMillis()); send("seek") { put("ms", ms) } })
            Row(Modifier.fillMaxWidth()) {
                NeonText(formatTime(pos), size = 10.sp, color = Neon.Dim, glow = null)
                Spacer(Modifier.weight(1f))
                NeonText(formatTime(st.durationMs), size = 10.sp, color = Neon.Dim, glow = null)
            }
            Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
                TransportButton(TIcon.SHUFFLE, { send("shuffle") { put("on", !st.shuffle) } }, size = 40.dp, active = st.shuffle)
                TransportButton(TIcon.PREV, { send("prev") }, size = 48.dp)
                TransportButton(if (st.playing) TIcon.PAUSE else TIcon.PLAY, { st = st.copy(playing = !st.playing, positionMs = pos, at = System.currentTimeMillis()); send("toggle") }, size = 64.dp, accent = Neon.Orange, active = true)
                TransportButton(TIcon.NEXT, { send("next") }, size = 48.dp)
                NeonButton(when (st.repeat) { "one" -> "↻1"; "all" -> "↻"; else -> "↻" }, { send("repeat") }, active = st.repeat != "off")
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                NeonText("VOL", size = 10.sp, color = Neon.Dim, glow = null, spacing = 2.sp)
                Spacer(Modifier.width(8.dp))
                VolumeBar(st.volume.toFloat(), Modifier.weight(1f)) { v -> st = st.copy(volume = v.toDouble()); send("volume") { put("v", v.toDouble()) } }
                Spacer(Modifier.width(8.dp))
                NeonText("${(st.volume * 100).toInt()}", Modifier.width(30.dp), size = 11.sp, glow = null)
            }
            Spacer(Modifier.height(10.dp))
            NeonTabs(listOf("UP NEXT", "SEARCH", "PLAYLISTS"), tab, { tab = it })
            Spacer(Modifier.height(6.dp))
            Box(Modifier.weight(1f)) {
                when (tab) {
                    0 -> QueueList(st) { i -> send("playAt") { put("i", i) } }
                    1 -> SearchList(remote, preview != null,
                        onPlay = { list, i -> send("playTracks") { put("ids", org.json.JSONArray(list.map { it.id })); put("i", i); put("source", "Phone remote") } },
                        onQueue = { t, next -> send("enqueue") { put("ids", org.json.JSONArray(listOf(t.id))); put("next", next) } })
                    else -> PlaylistList(remote, preview != null) { p -> send("playPlaylist") { put("name", p.id) } }
                }
            }
        }
    }
}

@Composable
private fun CastIcon(c: Color) = Canvas(Modifier.size(18.dp, 14.dp).semantics { contentDescription = "Remote control" }) {
    val w = size.width; val h = size.height
    drawRoundRect(c, Offset(w * 0.1f, 0f), Size(w * 0.9f, h * 0.78f), CornerRadius(3f), style = androidx.compose.ui.graphics.drawscope.Stroke(2.2f))
    for (k in 1..3) drawArc(c, 180f, 90f, false, Offset(-w * 0.12f * k, h - w * 0.12f * k), Size(w * 0.24f * k, w * 0.24f * k), style = androidx.compose.ui.graphics.drawscope.Stroke(2f))
}

@Composable
private fun VolumeBar(v: Float, modifier: Modifier, onChange: (Float) -> Unit) {
    var drag by remember { mutableStateOf<Float?>(null) }
    val f = drag ?: v
    Canvas(
        modifier.height(24.dp)
            .pointerInput(Unit) { detectTapGestures { o -> onChange((o.x / size.width).coerceIn(0f, 1f)) } }
            .pointerInput(Unit) {
                detectHorizontalDragGestures(
                    onDragStart = { o -> drag = (o.x / size.width).coerceIn(0f, 1f) },
                    onDragEnd = { drag?.let(onChange); drag = null },
                    onDragCancel = { drag = null },
                ) { c, _ -> drag = (c.position.x / size.width).coerceIn(0f, 1f) }
            },
    ) {
        val y = size.height / 2
        drawRoundRect(Neon.Dim.copy(alpha = 0.4f), Offset(0f, y - 3f), Size(size.width, 6f), CornerRadius(3f))
        drawRoundRect(Neon.Cyan, Offset(0f, y - 3f), Size(size.width * f, 6f), CornerRadius(3f))
        drawCircle(Neon.Cyan, 9f, Offset(size.width * f, y))
    }
}

@Composable
private fun TrackRow(t: RemoteTrack, on: Boolean = false, trailing: @Composable () -> Unit = {}, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).then(if (on) Modifier.neonBorder(Neon.Cyan, 6.dp, 0.6f) else Modifier).padding(horizontal = 8.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            NeonText(t.title, size = 13.sp, weight = if (on) FontWeight.Bold else FontWeight.Normal, color = if (on) Neon.Cyan else Neon.Ink, glow = null)
            NeonText(listOfNotNull(t.artist, if (t.queued) "queued by you" else null).joinToString(" · "), size = 10.sp, color = Neon.Dim, glow = null)
        }
        if (t.durationMs > 0) NeonText(formatTime(t.durationMs), size = 10.sp, color = Neon.Dim, glow = null)
        trailing()
    }
}

@Composable
private fun QueueList(st: RemoteState, onJump: (Int) -> Unit) {
    if (st.queue.isEmpty()) { NeonText("The PC's queue is empty. Pick something under SEARCH or PLAYLISTS.", size = 11.sp, color = Neon.Dim, glow = null, maxLines = 3); return }
    LazyColumn { itemsIndexed(st.queue) { i, t -> TrackRow(t, on = i == st.cur) { onJump(i) } } }
}

@Composable
private fun SearchList(remote: RemoteClient, preview: Boolean, onPlay: (List<RemoteTrack>, Int) -> Unit, onQueue: (RemoteTrack, Boolean) -> Unit) {
    var q by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<RemoteTrack>>(emptyList()) }
    LaunchedEffect(q) {
        if (preview) return@LaunchedEffect
        delay(250)
        results = runCatching { remote.search(q) }.getOrDefault(emptyList())
    }
    Column {
        NeonTextField(q, { q = it }, Modifier.fillMaxWidth(), placeholder = "Search the PC's library")
        Spacer(Modifier.height(6.dp))
        LazyColumn {
            itemsIndexed(results) { i, t ->
                TrackRow(t, trailing = {
                    Spacer(Modifier.width(6.dp))
                    NeonButton("NEXT", { onQueue(t, true) })
                    Spacer(Modifier.width(4.dp))
                    NeonButton("+", { onQueue(t, false) })
                }) { onPlay(results, i) }
            }
        }
    }
}

@Composable
private fun PlaylistList(remote: RemoteClient, preview: Boolean, onPlay: (RemotePlaylist) -> Unit) {
    var lists by remember { mutableStateOf<List<RemotePlaylist>?>(null) }
    LaunchedEffect(Unit) { if (!preview) lists = runCatching { remote.playlists() }.getOrDefault(emptyList()) }
    val l = lists
    if (l == null) { NeonText("Loading…", size = 11.sp, color = Neon.Dim, glow = null); return }
    if (l.isEmpty()) { NeonText("No playlists on the PC yet.", size = 11.sp, color = Neon.Dim, glow = null); return }
    LazyColumn {
        items(l) { p ->
            Row(Modifier.fillMaxWidth().clickable { onPlay(p) }.padding(horizontal = 8.dp, vertical = 9.dp), verticalAlignment = Alignment.CenterVertically) {
                NeonText(p.name, Modifier.weight(1f), size = 13.sp, glow = null)
                NeonText("${p.count} songs", size = 10.sp, color = Neon.Dim, glow = null)
                Spacer(Modifier.width(8.dp))
                NeonButton("PLAY", { onPlay(p) }, accent = Neon.Orange)
            }
        }
    }
}
