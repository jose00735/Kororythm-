package com.koro.kororythm.sync

import android.content.Context
import android.os.Environment
import android.os.StatFs
import com.koro.kororythm.downloads.MusicStore
import com.koro.kororythm.library.Library
import com.koro.kororythm.library.Scanner
import com.koro.kororythm.library.TrackEntity
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withPermit
import java.io.File

enum class SyncPhase { IDLE, COMPARING, MOVING, DONE, ERROR }

/** What the Sync screen draws. */
data class SyncUi(
    val phase: SyncPhase = SyncPhase.IDLE,
    val pc: String? = null,
    val message: String = "",
    val done: Int = 0,
    val total: Int = 0,
    val bytes: Long = 0,
    val totalBytes: Long = 0,
    val current: String? = null,
    val toPhone: Int = 0,
    val toPc: Int = 0,
    val skipped: Int = 0,
    val at: Long = System.currentTimeMillis(),
    /** How the phone reaches the PC (USB tethering, USB cable, Wi-Fi). */
    val link: String? = null,
    /** When the transfers started (for the speed). */
    val startedAt: Long = 0,
)

/** A song on its way (one flying cover in the animation). */
data class Flight(val toPhone: Boolean, val title: String, val art: ByteArray?, val at: Long = System.currentTimeMillis())

/** Shared between the sync worker and the screen (same process). */
object SyncBus {
    val ui = MutableStateFlow(SyncUi())
    val flights = MutableSharedFlow<Flight>(extraBufferCapacity = 32)
}

private const val PARALLEL = 3

/**
 * Keeps the CPU and Wi-Fi at full speed while a sync runs, so locking the screen doesn't
 * stall it (Wi-Fi power saving otherwise slows a locked phone to a crawl).
 */
private class KeepAwake(context: Context) : AutoCloseable {
    private val cpu = (context.getSystemService(Context.POWER_SERVICE) as android.os.PowerManager)
        .newWakeLock(android.os.PowerManager.PARTIAL_WAKE_LOCK, "kororythm:sync").apply { setReferenceCounted(false); acquire(6 * 60 * 60 * 1000L) }
    @Suppress("DEPRECATION")
    private val wifi = runCatching {
        (context.applicationContext.getSystemService(Context.WIFI_SERVICE) as android.net.wifi.WifiManager).createWifiLock(
            if (android.os.Build.VERSION.SDK_INT >= 29) android.net.wifi.WifiManager.WIFI_MODE_FULL_LOW_LATENCY else android.net.wifi.WifiManager.WIFI_MODE_FULL_HIGH_PERF,
            "kororythm:sync",
        ).apply { setReferenceCounted(false); acquire() }
    }.getOrNull()

    override fun close() {
        runCatching { if (cpu.isHeld) cpu.release() }
        runCatching { wifi?.takeIf { it.isHeld }?.release() }
    }
}

/** Runs one sync with a paired PC. */
class SyncEngine(private val context: Context, private val store: SyncStore = SyncStore(context)) {
    private val dao = Library.dao
    private fun ui(f: (SyncUi) -> SyncUi) = SyncBus.ui.update(f)
    private val rec = com.koro.kororythm.debug.Recorder

    /** The phone's songs with fingerprints (computed once per file, then kept in the library). */
    private suspend fun manifest(onCount: (Int, Int) -> Unit): Pair<List<TrackEntity>, List<ManifestTrack>> {
        val tracks = dao.tracksNow()
        val out = ArrayList<ManifestTrack>(tracks.size)
        val withFp = ArrayList<TrackEntity>(tracks.size)
        tracks.forEachIndexed { i, t ->
            var fp = t.syncFp
            if (fp == null) {
                fp = runCatching { Fingerprint.of(context, android.net.Uri.parse(t.uri)) }.getOrNull() ?: return@forEachIndexed
                dao.setSyncFp(t.id, fp)
                if (i % 10 == 0) onCount(i, tracks.size)
            }
            val f: String = fp
            withFp += t.copy(syncFp = f)
            out += ManifestTrack(f, fileName(t), t.sizeBytes, t.title, t.artist, t.album, t.durationMs, t.plays, t.lastPlayed)
        }
        return withFp to out
    }

    private fun fileName(t: TrackEntity): String {
        val ext = when (t.codec?.uppercase()) { "FLAC" -> "flac"; "MP3" -> "mp3"; null -> "bin"; else -> t.codec.lowercase() }
        val base = listOfNotNull(t.artist, t.title).joinToString(" - ").replace(Regex("[\\\\/:*?\"<>|]"), "_").take(120)
        return "$base.$ext"
    }

    /** Free space on the phone's shared storage. */
    private fun free(): Long = runCatching { StatFs(Environment.getExternalStorageDirectory().path).availableBytes }.getOrDefault(0)

    suspend fun run(pc: PairedPc, link: Link = Link.of(pc.host)) = KeepAwake(context).use { runAwake(pc, link) }

    private suspend fun runAwake(pc: PairedPc, link: Link) {
        val prefs = store.prefs()
        ui { SyncUi(SyncPhase.COMPARING, pc.name, "Comparing libraries…", link = link.label) }
        rec.log("SYNC", "sync with ${pc.name} at ${pc.host}:${pc.port} over ${link.label}; options $prefs; free ${free() shr 20} MB")
        val client = SyncClient(pc.host, pc.port, pc.fp, pc.token)
        try {
            val (tracks, manifest) = manifest { i, n -> ui { it.copy(message = "Reading your songs… $i / $n") } }
            val byFp = tracks.associateBy { it.syncFp!! }
            val lists = dao.playlistsNow().map { p ->
                ManifestPlaylist(p.name, dao.playlistTracks(p.id).mapNotNull { it.syncFp }, p.modified)
            }
            val budget = (free() - prefs.keepFree).coerceAtLeast(1)
            val plan = client.start(
                store.deviceId, manifest, lists,
                SyncOptions(noUpload = !prefs.upload, only = prefs.only, budget = budget, maxBits = if (prefs.to16Bit) 16 else 0),
            )
            val total = plan.toPhone.size + plan.toPc.size
            rec.log("SYNC", "plan: phone sent ${manifest.size} songs, ${lists.size} playlists; ${plan.toPhone.size} to the phone, ${plan.toPc.size} to the PC, ${plan.skipped} skipped, ${plan.bytes} bytes; session ${plan.session.take(6)}…")
            ui {
                it.copy(phase = if (total > 0) SyncPhase.MOVING else SyncPhase.COMPARING, total = total, totalBytes = plan.bytes, startedAt = System.currentTimeMillis(),
                    toPhone = plan.toPhone.size, toPc = plan.toPc.size, skipped = plan.skipped,
                    message = "${plan.toPhone.size} to the phone · ${plan.toPc.size} to the PC")
            }
            val work = File(context.cacheDir, "sync").apply { mkdirs() }
            val got = java.util.concurrent.ConcurrentHashMap<String, Long>() // fp → new track id
            val done = java.util.concurrent.atomic.AtomicInteger()
            // One song that won't copy doesn't stop the others: it's named at the end.
            val failed = java.util.concurrent.ConcurrentLinkedQueue<String>()
            suspend fun oneSong(title: String, block: suspend () -> Unit) {
                try {
                    block()
                } catch (e: kotlinx.coroutines.CancellationException) {
                    throw e
                } catch (e: Exception) {
                    rec.error("SYNC", "✗ \"$title\" couldn't be copied, going on with the rest", e)
                    failed += title
                }
            }
            // Three files at a time: keeps the link busy while each one starts, ends and is filed.
            val lanes = kotlinx.coroutines.sync.Semaphore(PARALLEL)
            kotlinx.coroutines.coroutineScope {
                for (t in plan.toPhone) launch(kotlinx.coroutines.Dispatchers.IO) {
                    lanes.withPermit { oneSong(t.title) {
                        val t0 = System.currentTimeMillis()
                        rec.log("SYNC", "→ phone: \"${t.title}\" (${t.size} B, ${t.fp.take(8)})")
                        ui { it.copy(current = t.title) }
                        SyncBus.flights.tryEmit(Flight(true, t.title, t.artId?.let { client.art(it) }))
                        val part = File(work, t.fp + ".part")
                        client.download(plan.session, t.fp, part, t.size) { n -> ui { it.copy(bytes = it.bytes + n) } }
                        val ext = t.name.substringAfterLast('.', "flac").lowercase()
                        val mime = if (ext == "mp3") "audio/mpeg" else if (ext == "flac") "audio/flac" else "audio/*"
                        val uri = MusicStore.save(context, part, t.name, mime, "Music/Kororythm/Sync/" + t.folder)
                        if (uri == null) throw java.io.IOException("Android wouldn't save it to Music/Kororythm/Sync")
                        run {
                            val track = Scanner(context, dao).addOne(uri, t.name, part.length())
                            // Remember the PC's fingerprint (a 16-bit copy hashes differently but is the same song).
                            track?.let { dao.setSyncFp(it.id, t.fp); got[t.fp] = it.id }
                        }
                        part.delete()
                        rec.log("SYNC", "✓ \"${t.title}\" saved as $uri in ${System.currentTimeMillis() - t0} ms")
                        val d = done.incrementAndGet()
                        ui { it.copy(done = d) }
                    } }
                }
                for (t in plan.toPc) {
                    val local = byFp[t.fp] ?: continue
                    launch(kotlinx.coroutines.Dispatchers.IO) {
                        lanes.withPermit { oneSong(t.title) {
                            val t0 = System.currentTimeMillis()
                            rec.log("SYNC", "→ PC: \"${t.title}\" (${t.size} B, ${t.fp.take(8)})")
                            ui { it.copy(current = t.title) }
                            SyncBus.flights.tryEmit(Flight(false, t.title, local.artPath?.let { p -> runCatching { File(p).readBytes() }.getOrNull() }))
                            val uri = android.net.Uri.parse(local.uri)
                            client.upload(plan.session, t.fp, t.size, { context.contentResolver.openInputStream(uri)!! }) { n -> ui { it.copy(bytes = it.bytes + n) } }
                            rec.log("SYNC", "✓ \"${t.title}\" sent in ${System.currentTimeMillis() - t0} ms")
                            val d = done.incrementAndGet()
                            ui { it.copy(done = d) }
                        } }
                    }
                }
            }

            // Playlists the PC sent: same name → replaced, otherwise created. They keep the PC's edit time.
            val idOf = HashMap<String, Long>()
            dao.tracksNow().forEach { tr -> tr.syncFp?.let { idOf[it] = tr.id } }
            idOf.putAll(got)
            val existing = dao.playlistsNow().associateBy { it.name.trim().lowercase() }
            for (l in plan.playlists) {
                val ids = l.items.mapNotNull { idOf[it] }
                if (ids.isEmpty()) continue
                val id = existing[l.name.trim().lowercase()]?.id?.also { dao.setPlaylistOrder(it, ids) } ?: dao.createPlaylist(l.name, ids)
                dao.touchPlaylist(id, l.modified)
            }

            // Play counts: both sides' new plays added up.
            val plays = dao.tracksNow().mapNotNull { tr -> tr.syncFp?.let { it to PlayCount(tr.plays, tr.lastPlayed) } }.toMap()
            rec.log("SYNC", "files done; ${plan.playlists.size} playlists from the PC applied; sending play counts")
            val merged = client.finish(plan.session, plays)
            rec.log("SYNC", "finished")
            merged.forEach { (fp, c) -> idOf[fp]?.let { dao.setPlays(it, c.plays, c.lastPlayed) } }

            store.put(pc.copy(lastSync = System.currentTimeMillis()))
            ui {
                it.copy(phase = SyncPhase.DONE, current = null, at = System.currentTimeMillis(),
                    message = if (total == 0) "Already in sync" else "${plan.toPhone.size} to the phone · ${plan.toPc.size} to the PC" +
                        (if (plan.skipped > 0) " · ${plan.skipped} wait for more space" else "") +
                        (if (failed.isNotEmpty()) " · ${failed.size} couldn't be copied (${failed.take(2).joinToString()}${if (failed.size > 2) "…" else ""}) — SYNC again to retry" else ""))
            }
            if (plan.toPhone.isNotEmpty()) {
                com.koro.kororythm.dj.AnalysisWorker.runNow(context)
                com.koro.kororythm.genres.GenreWorker.runNow(context)
            }
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) rec.log("SYNC", "CANCELLED (Android or WorkManager stopped the sync): ${e.message}")
            else rec.error("SYNC", "sync failed", e)
            ui { it.copy(phase = SyncPhase.ERROR, message = e.message ?: e.javaClass.simpleName, at = System.currentTimeMillis()) }
            throw e
        }
    }
}
