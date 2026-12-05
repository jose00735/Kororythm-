package com.koro.kororythm.sync

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** A song as the PC's remote shows it. */
data class RemoteTrack(val id: String, val title: String, val artist: String?, val album: String?, val durationMs: Long, val hasArt: Boolean, val queued: Boolean = false) {
    companion object {
        fun parse(j: JSONObject) = RemoteTrack(
            j.getString("id"), j.optString("title"), j.optStringOrNull("artist"), j.optStringOrNull("album"),
            j.optLong("durationMs"), j.optBoolean("hasArt"), j.optBoolean("queued"),
        )
    }
}

/** The PC's player, as the phone remote sees it. */
data class RemoteState(
    val pc: String = "",
    val track: RemoteTrack? = null,
    val playing: Boolean = false,
    val positionMs: Long = 0,
    val durationMs: Long = 0,
    /** When positionMs was measured (phone clock), so the bar can run between updates. */
    val at: Long = System.currentTimeMillis(),
    val volume: Double = 0.8,
    val shuffle: Boolean = false,
    val repeat: String = "off",
    val cur: Int = -1,
    val queue: List<RemoteTrack> = emptyList(),
    val source: String? = null,
) {
    fun position(now: Long = System.currentTimeMillis()): Long =
        if (playing) (positionMs + (now - at)).coerceAtMost(durationMs.takeIf { it > 0 } ?: Long.MAX_VALUE) else positionMs

    fun withTick(t: JSONObject) = copy(playing = t.optBoolean("playing", playing), positionMs = t.optLong("positionMs", positionMs),
        durationMs = t.optLong("durationMs", durationMs).takeIf { it > 0 } ?: durationMs, at = System.currentTimeMillis())

    companion object {
        fun parse(j: JSONObject) = RemoteState(
            pc = j.optString("pc"),
            track = j.optJSONObject("track")?.let(RemoteTrack::parse),
            playing = j.optBoolean("playing"),
            positionMs = j.optLong("positionMs"),
            durationMs = j.optLong("durationMs"),
            volume = j.optDouble("volume", 0.8),
            shuffle = j.optBoolean("shuffle"),
            repeat = j.optString("repeat", "off"),
            cur = j.optInt("cur", -1),
            queue = j.optJSONArray("queue").objects().map(RemoteTrack::parse),
            source = j.optStringOrNull("source"),
        )
    }
}

data class RemotePlaylist(val id: String, val name: String, val count: Int)

/** Remote-control calls (protocol/SYNC.md, "Remote control"). */
class RemoteClient(private val c: SyncClient) {
    suspend fun state(): RemoteState = withContext(Dispatchers.IO) { RemoteState.parse(c.getJson("/v1/remote/state")) }

    /** Sends a command, e.g. {"op":"toggle"}, {"op":"seek","ms":60000}, {"op":"playAt","i":3}. */
    suspend fun cmd(op: String, args: JSONObject.() -> Unit = {}): RemoteState = withContext(Dispatchers.IO) {
        RemoteState.parse(c.postJson("/v1/remote/cmd", JSONObject().put("op", op).apply(args)))
    }

    suspend fun search(q: String): List<RemoteTrack> = withContext(Dispatchers.IO) {
        JSONArray(c.getText("/v1/remote/search?q=" + java.net.URLEncoder.encode(q, "UTF-8"))).objects().map(RemoteTrack::parse)
    }

    suspend fun playlists(): List<RemotePlaylist> = withContext(Dispatchers.IO) {
        JSONArray(c.getText("/v1/remote/playlists")).objects().map { RemotePlaylist(it.getString("id"), it.optString("name"), it.optInt("count")) }
    }

    suspend fun art(id: String): ByteArray? = c.art(id)

    /** Follows the PC live until cancelled: [onMessage] gets ("state" | "tick", data). */
    suspend fun events(onMessage: (String, JSONObject) -> Unit) = withContext(Dispatchers.IO) {
        c.stream("/v1/remote/events") { line ->
            if (!currentCoroutineContext().isActive) return@stream false
            if (line.startsWith("data: ")) runCatching {
                val m = JSONObject(line.removePrefix("data: "))
                onMessage(m.optString("t"), m.optJSONObject("d") ?: JSONObject())
            }
            true
        }
    }
}
