package com.koro.kororythm.debug

import android.content.BroadcastReceiver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.os.Build
import android.os.PowerManager
import android.os.Process
import android.provider.MediaStore
import androidx.core.content.FileProvider
import androidx.work.WorkManager
import com.koro.kororythm.sync.SyncBus
import com.koro.kororythm.sync.SyncWorker
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.File
import java.io.FileWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

/**
 * Records what Kororythm does while the user reproduces a problem (RECORD on the Sync
 * screen): every sync request and how its bytes move, what the sync worker and engine do,
 * network, screen, power and battery-saver changes, and every two seconds a heartbeat of
 * the transfers still open and how long each has gone without a byte. If Android kills the
 * app mid-recording, it carries on in the same file when the app starts again. STOP adds
 * the app's own system log, saves a copy to Downloads/Kororythm and offers to share it.
 */
object Recorder {
    data class State(val on: Boolean = false, val since: Long = 0, val file: String? = null)

    private val _state = MutableStateFlow(State())
    val state: StateFlow<State> = _state

    @Volatile var on = false
        private set
    private var app: Context? = null
    private var out: FileWriter? = null
    private val io = Executors.newSingleThreadScheduledExecutor { Thread(it, "recorder").apply { isDaemon = true } }
    private var beat: ScheduledFuture<*>? = null
    private val flows = ConcurrentHashMap<Long, Flow>()
    private val ids = AtomicLong()
    private val time = SimpleDateFormat("HH:mm:ss.SSS", Locale.US)
    private var receiver: BroadcastReceiver? = null
    private var netCb: ConnectivityManager.NetworkCallback? = null
    private var oldHandler: Thread.UncaughtExceptionHandler? = null

    private fun prefs(c: Context) = c.getSharedPreferences("recorder", Context.MODE_PRIVATE)

    /** From Application.onCreate: picks a recording back up after the app was killed. */
    fun init(c: Context) {
        app = c.applicationContext
        val p = prefs(c)
        val path = p.getString("file", null)
        if (p.getBoolean("on", false) && path != null && File(path).exists()) {
            open(File(path), p.getLong("since", System.currentTimeMillis()), resumed = true)
        }
    }

    fun start(c: Context) {
        if (on) return
        app = c.applicationContext
        val dir = File(c.filesDir, "recordings").apply { mkdirs() }
        val now = System.currentTimeMillis()
        val f = File(dir, "kororythm-phone-" + SimpleDateFormat("yyyy-MM-dd_HH-mm-ss", Locale.US).format(Date(now)) + ".txt")
        prefs(c).edit().putBoolean("on", true).putString("file", f.path).putLong("since", now).apply()
        open(f, now, resumed = false)
    }

    private fun open(f: File, since: Long, resumed: Boolean) {
        val c = app ?: return
        out = FileWriter(f, true)
        on = true
        _state.value = State(true, since, f.path)
        if (resumed) log("REC", "the app was started again (Android had closed it) — recording carries on")
        else write(header(c, since))
        watch(c)
        beat = io.scheduleWithFixedDelay({ runCatching { heartbeat() } }, 2, 2, TimeUnit.SECONDS)
    }

    /** Stops; returns the file (with the app's system log added). */
    fun stop(): File? {
        val c = app ?: return null
        if (!on) return null
        log("REC", "stopped after ${(System.currentTimeMillis() - _state.value.since) / 1000} s")
        on = false
        beat?.cancel(false)
        unwatch(c)
        val path = _state.value.file
        io.submit {
            runCatching {
                out?.write("\n===== system log of this app (logcat) =====\n")
                val p = Runtime.getRuntime().exec(arrayOf("logcat", "-d", "-v", "threadtime", "--pid=${Process.myPid()}", "-t", "4000"))
                p.inputStream.bufferedReader().useLines { lines -> lines.forEach { out?.write(it); out?.write("\n") } }
            }
            runCatching { out?.close() }
            out = null
        }.get(10, TimeUnit.SECONDS)
        prefs(c).edit().putBoolean("on", false).apply()
        _state.value = State(false, 0, path)
        return path?.let { File(it) }
    }

    /** Copies a recording to Downloads/Kororythm (to move it by cable); returns where. */
    fun saveToDownloads(c: Context, f: File): String? = runCatching {
        if (Build.VERSION.SDK_INT >= 29) {
            val v = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, f.name)
                put(MediaStore.Downloads.MIME_TYPE, "text/plain")
                put(MediaStore.Downloads.RELATIVE_PATH, "Download/Kororythm")
            }
            val uri = c.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v) ?: return null
            c.contentResolver.openOutputStream(uri)!!.use { o -> f.inputStream().use { it.copyTo(o) } }
        } else {
            @Suppress("DEPRECATION")
            val d = File(android.os.Environment.getExternalStoragePublicDirectory(android.os.Environment.DIRECTORY_DOWNLOADS), "Kororythm").apply { mkdirs() }
            f.copyTo(File(d, f.name), overwrite = true)
        }
        "Download/Kororythm/${f.name}"
    }.getOrNull()

    /** The share sheet for a recording (WhatsApp, Drive, e-mail…). */
    fun share(c: Context, f: File) {
        val uri = FileProvider.getUriForFile(c, c.packageName + ".files", f)
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_STREAM, uri)
            .putExtra(Intent.EXTRA_SUBJECT, f.name).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        c.startActivity(Intent.createChooser(send, "Send the recording").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    // ---------------------------------------------------------------- writing --

    private fun write(s: String) { io.execute { runCatching { out?.write(s); out?.flush() } } }

    /** One line under [tag] (SYNC, HTTP, WORK…) when recording. */
    fun log(tag: String, msg: String) {
        if (!on) return
        val t = time.format(Date())
        write("$t  ${tag.padEnd(5)} $msg\n")
    }

    fun error(tag: String, msg: String, e: Throwable) {
        if (!on) return
        log(tag, "$msg: ${e.javaClass.simpleName}: ${e.message}\n" + e.stackTraceToString().lines().take(14).joinToString("\n") { "               $it" })
    }

    /** One transfer whose bytes the heartbeat watches. */
    class Flow internal constructor(val id: Long, val what: String, val total: Long) {
        val start = System.currentTimeMillis()
        val bytes = AtomicLong(); val last = AtomicLong(start)
        fun add(n: Long) { if (n > 0) { bytes.addAndGet(n); last.set(System.currentTimeMillis()) } }
        fun close(how: String) {
            flows.remove(id)
            val ms = System.currentTimeMillis() - start
            log("FLOW", "#$id end $what: $how, ${size(bytes.get())} in ${ms} ms (${size(bytes.get() * 1000 / ms.coerceAtLeast(1))}/s)")
        }
    }

    /** Starts watching a transfer (null when not recording). */
    fun open(what: String, total: Long = -1): Flow? {
        if (!on) return null
        val f = Flow(ids.incrementAndGet(), what, total)
        flows[f.id] = f
        log("FLOW", "#${f.id} start $what" + if (total >= 0) " (${size(total)})" else "")
        return f
    }

    private fun size(b: Long) = when {
        b >= 1 shl 20 -> String.format(Locale.US, "%.1f MB", b / 1048576.0)
        b >= 1 shl 10 -> "${b / 1024} KB"
        else -> "$b B"
    }

    // ---------------------------------------------------------------- the phone --

    private fun header(c: Context, since: Long): String {
        val pm = c.getSystemService(PowerManager::class.java)
        val ver = runCatching { c.packageManager.getPackageInfo(c.packageName, 0).let { "${it.versionName} (${if (Build.VERSION.SDK_INT >= 28) it.longVersionCode else 0})" } }.getOrDefault("?")
        return "KORORYTHM RECORDING (PHONE)\nstarted ${Date(since)}\n" +
            "Kororythm $ver on ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})\n" +
            "battery optimisation ignored for Kororythm: ${pm.isIgnoringBatteryOptimizations(c.packageName)}\n" +
            "paired PCs: ${runCatching { com.koro.kororythm.sync.SyncStore(c).pcs().joinToString { "${it.name} @ ${it.host}:${it.port}" } }.getOrDefault("?")}\n" +
            "sync screen: ${SyncBus.ui.value}\n\n"
    }

    private fun network(c: Context): String {
        val cm = c.getSystemService(ConnectivityManager::class.java)
        val n = cm.activeNetwork ?: return "no network"
        val caps = cm.getNetworkCapabilities(n) ?: return "network $n"
        val t = buildList {
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) add("Wi-Fi")
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) add("mobile")
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) add("ethernet/USB")
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) add("VPN")
        }.joinToString("+")
        val wifi = if (Build.VERSION.SDK_INT >= 29) (caps.transportInfo as? android.net.wifi.WifiInfo)?.let { " ${it.rssi} dBm ${it.linkSpeed} Mb/s" } ?: "" else ""
        return "$t$wifi, ↓${caps.linkDownstreamBandwidthKbps / 1000} ↑${caps.linkUpstreamBandwidthKbps / 1000} Mb/s"
    }

    private fun heartbeat() {
        val c = app ?: return
        val pm = c.getSystemService(PowerManager::class.java)
        val bm = c.getSystemService(BatteryManager::class.java)
        val rt = Runtime.getRuntime()
        val work = runCatching {
            WorkManager.getInstance(c).getWorkInfosForUniqueWork(SyncWorker.NAME).get(1, TimeUnit.SECONDS)
                .joinToString { w -> w.state.name + (if (Build.VERSION.SDK_INT >= 31 && w.stopReason != androidx.work.WorkInfo.STOP_REASON_NOT_STOPPED) " stopReason=${w.stopReason}" else "") + " attempt ${w.runAttemptCount}" }
        }.getOrDefault("?")
        val u = SyncBus.ui.value
        val sb = StringBuilder()
        sb.append("screen ${if (pm.isInteractive) "on" else "OFF"}, doze ${pm.isDeviceIdleMode}, saver ${pm.isPowerSaveMode}, battery ${bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)}%")
        sb.append(", ${network(c)}, ${(rt.totalMemory() - rt.freeMemory()) shr 20} MB used")
        sb.append("\n               sync worker: ${work.ifEmpty { "none" }}; screen: ${u.phase} ${u.done}/${u.total} files, ${size(u.bytes)} of ${size(u.totalBytes)}, now \"${u.current ?: ""}\" — ${u.message}")
        sb.append("\n               ${flows.size} transfers open")
        val now = System.currentTimeMillis()
        flows.values.sortedBy { it.id }.forEach { f ->
            val idle = now - f.last.get()
            sb.append("\n               #${f.id} ${f.what}: ${size(f.bytes.get())}" + (if (f.total >= 0) " of ${size(f.total)}" else "") +
                ", open ${(now - f.start) / 1000} s, last byte ${idle / 1000.0} s ago" + if (idle > 10_000) "  <-- STALLED" else "")
        }
        log("BEAT", sb.toString())
    }

    private fun watch(c: Context) {
        receiver = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context, i: Intent) { log("PHONE", i.action?.substringAfterLast('.') ?: "?") }
        }.also { r ->
            val f = IntentFilter().apply {
                addAction(Intent.ACTION_SCREEN_ON); addAction(Intent.ACTION_SCREEN_OFF); addAction(Intent.ACTION_USER_PRESENT)
                addAction(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED); addAction(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED)
                addAction(Intent.ACTION_POWER_CONNECTED); addAction(Intent.ACTION_POWER_DISCONNECTED)
            }
            runCatching { androidx.core.content.ContextCompat.registerReceiver(c, r, f, androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED) }
        }
        netCb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) = log("NET", "available $network — ${network(c)}")
            override fun onLost(network: Network) = log("NET", "LOST $network")
            override fun onLosing(network: Network, maxMsToLive: Int) = log("NET", "losing $network in $maxMsToLive ms")
        }.also { runCatching { c.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(it) } }
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        oldHandler = prev
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            if (on) { runCatching { error("CRASH", "thread ${t.name}", e); io.submit {}.get(2, TimeUnit.SECONDS) } }
            prev?.uncaughtException(t, e)
        }
    }

    private fun unwatch(c: Context) {
        receiver?.let { runCatching { c.unregisterReceiver(it) } }; receiver = null
        netCb?.let { runCatching { c.getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(it) } }; netCb = null
        oldHandler?.let { Thread.setDefaultUncaughtExceptionHandler(it) }; oldHandler = null
    }
}
