package com.koro.kororythm.sync

import com.koro.kororythm.debug.Recorder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.SocketTimeoutException
import java.net.URL
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.X509Certificate
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

class SyncException(message: String, val status: Int = 0) : IOException(message)

/**
 * Talks HTTPS to one PC. The PC's certificate is self-signed, so instead of a CA the
 * connection is pinned to its SHA-256 [fp] (learned at pairing, where the code proof binds it).
 */
class SyncClient(val host: String, val port: Int, private val pin: String?, private val token: String? = null) {

    var connectTimeoutMs = 5_000

    /** The certificate fingerprint the server actually showed (set after the first request). */
    @Volatile var seenFp: String? = null
        private set

    private val trust = object : X509TrustManager {
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = throw java.security.cert.CertificateException()
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
            val fp = Fingerprint.hex(MessageDigest.getInstance("SHA-256").digest(chain[0].encoded))
            seenFp = fp
            if (pin != null && !fp.equals(pin, ignoreCase = true)) throw java.security.cert.CertificateException("This isn't the PC you paired with (its key changed)")
        }
        override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
    }
    private val ssl = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), SecureRandom()) }

    private fun open(path: String, method: String = "GET"): HttpsURLConnection {
        val h = if (host.contains(':')) "[$host]" else host
        val c = URL("https://$h:$port$path").openConnection() as HttpsURLConnection
        c.sslSocketFactory = ssl.socketFactory
        c.hostnameVerifier = javax.net.ssl.HostnameVerifier { _, _ -> true } // pinned above instead
        c.requestMethod = method
        c.connectTimeout = connectTimeoutMs
        c.readTimeout = 60_000
        token?.let { c.setRequestProperty("Authorization", "Bearer $it") }
        Recorder.log("HTTP", "$method $path → $h:$port")
        return c
    }

    private fun check(c: HttpURLConnection): HttpURLConnection {
        val t0 = System.currentTimeMillis()
        val code = try { c.responseCode } catch (e: IOException) {
            Recorder.error("HTTP", "${c.requestMethod} ${c.url.path}: no answer after ${System.currentTimeMillis() - t0} ms", e); throw e
        }
        Recorder.log("HTTP", "${c.requestMethod} ${c.url.path} answered $code in ${System.currentTimeMillis() - t0} ms" +
            (c.getHeaderField("Content-Length")?.let { ", $it bytes" } ?: ""))
        if (code !in 200..299) {
            val msg = runCatching { JSONObject(c.errorStream.bufferedReader().readText()).optString("error") }.getOrNull()
            throw SyncException(msg?.takeIf { it.isNotBlank() } ?: "PC answered $code", code)
        }
        return c
    }

    private fun json(c: HttpURLConnection): JSONObject = check(c).inputStream.bufferedReader().use { JSONObject(it.readText()) }

    private fun post(path: String, body: JSONObject): JSONObject {
        val c = open(path, "POST")
        c.doOutput = true
        c.setRequestProperty("Content-Type", "application/json")
        c.outputStream.use { it.write(body.toString().toByteArray()) }
        return json(c)
    }

    // ---- small helpers for the remote ----
    internal fun getJson(path: String): JSONObject = json(open(path))
    internal fun getText(path: String): String = check(open(path)).inputStream.bufferedReader().use { it.readText() }
    internal fun postJson(path: String, body: JSONObject): JSONObject = post(path, body)

    /**
     * Reads a server-sent-events stream line by line until [onLine] returns false, the stream
     * ends, or the caller is cancelled. Reads wake every second to notice cancellation (a
     * blocked TLS read can't be interrupted), keeping any half line between wake-ups.
     */
    internal suspend fun stream(path: String, onLine: suspend (String) -> Boolean) {
        val c = open(path)
        c.readTimeout = 1_000
        check(c)
        try {
            val ins = c.inputStream
            val line = java.io.ByteArrayOutputStream()
            val chunk = ByteArray(8192)
            var lastData = System.currentTimeMillis()
            while (kotlinx.coroutines.currentCoroutineContext().isActive) {
                val n = try { ins.read(chunk) } catch (_: java.net.SocketTimeoutException) {
                    if (System.currentTimeMillis() - lastData > 40_000) throw SyncException("The PC stopped answering")
                    continue
                }
                if (n < 0) break
                lastData = System.currentTimeMillis()
                for (i in 0 until n) {
                    val b = chunk[i]
                    if (b == '\n'.code.toByte()) {
                        val text = line.toString(Charsets.UTF_8).trimEnd('\r')
                        line.reset()
                        if (!onLine(text)) return
                    } else line.write(b.toInt())
                }
            }
        } finally {
            runCatching { c.disconnect() }
        }
    }

    suspend fun hello(): PcHello = withContext(Dispatchers.IO) { PcHello.parse(json(open("/v1/hello")), host) }

    /** Pairs with the code shown on the PC; returns the token, after checking the PC's own proof. */
    suspend fun pair(code: String, device: String, name: String): Pair<String, PcHello> = withContext(Dispatchers.IO) {
        val hello = PcHello.parse(json(open("/v1/hello")), host)
        val fp = seenFp ?: throw SyncException("No certificate from the PC")
        val nonce = Fingerprint.hex(ByteArray(16).also { SecureRandom().nextBytes(it) })
        val r = post("/v1/pair", JSONObject().put("device", device).put("name", name).put("nonce", nonce)
            .put("proof", SyncProtocol.proof(code, "kororythm-pair", nonce, fp)))
        if (seenFp != fp) throw SyncException("The PC's key changed while pairing")
        if (r.optString("proof") != SyncProtocol.proof(code, "kororythm-server", nonce, fp)) throw SyncException("The PC couldn't prove it showed that code")
        r.getString("token") to hello.copy(fp = fp)
    }

    suspend fun start(device: String, tracks: List<ManifestTrack>, playlists: List<ManifestPlaylist>, options: SyncOptions): Plan =
        withContext(Dispatchers.IO) {
            val body = JSONObject().put("device", device)
                .put("tracks", org.json.JSONArray(tracks.map { it.json() }))
                .put("playlists", org.json.JSONArray(playlists.map { it.json() }))
                .put("options", options.json())
            Plan.parse(post("/v1/sync/start", body))
        }

    /**
     * Downloads a song into [dest], resuming a partial file; [progress] gets bytes as they come.
     * A partial file that is already [size] long is complete (an earlier sync stopped before
     * filing it) and isn't asked for again; one the PC can't resume (416: longer than the
     * song, or from an older copy) is thrown away and the song fetched from the start.
     */
    suspend fun download(session: String, fp: String, dest: File, size: Long = -1, progress: (Long) -> Unit) = withContext(Dispatchers.IO) {
        if (size > 0 && dest.exists() && dest.length() == size) {
            Recorder.log("SYNC", "${fp.take(8)}: already fully downloaded earlier (${size} B), filing it")
            progress(size)
            return@withContext
        }
        if (size > 0 && dest.exists() && dest.length() > size) dest.delete()
        try {
            fetch(session, fp, dest, progress)
        } catch (e: SyncException) {
            if (e.status != 416 || !dest.exists()) throw e
            Recorder.log("SYNC", "${fp.take(8)}: the PC can't resume from ${dest.length()} B (416): starting this song over")
            dest.delete()
            fetch(session, fp, dest, progress)
        }
    }

    private fun fetch(session: String, fp: String, dest: File, progress: (Long) -> Unit) {
        val have = if (dest.exists()) dest.length() else 0L
        val c = open("/v1/files/$fp?s=$session")
        c.readTimeout = 120_000
        if (have > 0) c.setRequestProperty("Range", "bytes=$have-")
        check(c)
        val append = have > 0 && c.responseCode == 206
        val flow = Recorder.open("download ${fp.take(8)} (had ${have} B)", c.contentLengthLong)
        try {
            java.io.FileOutputStream(dest, append).buffered(256 * 1024).use { out -> copy(c.inputStream, out) { n -> flow?.add(n); progress(n) } }
            flow?.close("ok")
        } catch (e: Exception) {
            flow?.close("FAILED: ${e.javaClass.simpleName}: ${e.message}"); throw e
        }
    }

    /** Uploads a song, resuming where the PC's copy stopped. */
    suspend fun upload(session: String, fp: String, size: Long, source: () -> InputStream, progress: (Long) -> Unit) = withContext(Dispatchers.IO) {
        val offset = json(open("/v1/upload/$fp")).optLong("offset")
        if (offset >= size && size > 0) return@withContext
        val c = open("/v1/upload/$fp?s=$session&offset=$offset", "PUT")
        c.doOutput = true
        c.setFixedLengthStreamingMode(size - offset)
        c.setRequestProperty("Content-Type", "application/octet-stream")
        c.readTimeout = 120_000
        val flow = Recorder.open("upload ${fp.take(8)} from $offset", size - offset)
        try {
            source().buffered(256 * 1024).use { ins ->
                var skip = offset
                while (skip > 0) { val n = ins.skip(skip); if (n <= 0) throw SyncException("Couldn't resume the upload"); skip -= n }
                c.outputStream.use { out -> copy(ins, out) { n -> flow?.add(n); progress(n) } }
            }
            check(c)
            flow?.close("ok")
        } catch (e: Exception) {
            flow?.close("FAILED: ${e.javaClass.simpleName}: ${e.message}"); throw e
        }
    }

    suspend fun finish(session: String, plays: Map<String, PlayCount>): Map<String, PlayCount> = withContext(Dispatchers.IO) {
        val p = JSONObject()
        plays.forEach { (fp, v) -> p.put(fp, JSONObject().put("plays", v.plays).put("lastPlayed", v.lastPlayed)) }
        val r = post("/v1/sync/finish", JSONObject().put("session", session).put("plays", p))
        val out = HashMap<String, PlayCount>()
        r.optJSONObject("plays")?.let { j -> j.keys().forEach { k -> j.getJSONObject(k).let { out[k] = PlayCount(it.optInt("plays"), it.optLong("lastPlayed")) } } }
        out
    }

    suspend fun art(id: String): ByteArray? = withContext(Dispatchers.IO) {
        runCatching { check(open("/v1/art/$id")).inputStream.use { it.readBytes() } }.getOrNull()
    }

    private fun copy(ins: InputStream, out: java.io.OutputStream, progress: (Long) -> Unit) {
        val buf = ByteArray(256 * 1024)
        while (true) {
            val n = ins.read(buf)
            if (n < 0) break
            out.write(buf, 0, n)
            progress(n.toLong())
        }
    }

    companion object {
        /**
         * Finds PCs: broadcasts the probe on every network (Wi-Fi, USB tethering…) and also
         * tries 127.0.0.1, which reaches the PC when it set up `adb reverse` over a cable.
         */
        suspend fun discover(timeoutMs: Int = 1500): List<PcHello> = withContext(Dispatchers.IO) {
            // every answer, so the fastest link to each PC can be picked
            val answers = ArrayList<PcHello>()
            runCatching {
                DatagramSocket().use { s ->
                    s.broadcast = true
                    s.soTimeout = 250
                    val probe = SyncProtocol.PROBE.toByteArray()
                    val targets = buildSet {
                        add(InetAddress.getByName("255.255.255.255"))
                        NetworkInterface.getNetworkInterfaces()?.toList().orEmpty().filter { it.isUp && !it.isLoopback }
                            .flatMap { it.interfaceAddresses }.mapNotNull { it.broadcast }.forEach { add(it) }
                    }
                    val deadline = System.currentTimeMillis() + timeoutMs
                    var sentAt = 0L
                    val buf = ByteArray(1024)
                    while (System.currentTimeMillis() < deadline) {
                        if (System.currentTimeMillis() - sentAt > 500) {
                            targets.forEach { runCatching { s.send(DatagramPacket(probe, probe.size, it, SyncProtocol.DISCOVERY_PORT)) } }
                            sentAt = System.currentTimeMillis()
                        }
                        try {
                            val p = DatagramPacket(buf, buf.size)
                            s.receive(p)
                            val j = JSONObject(String(p.data, 0, p.length))
                            if (j.optString("app") == "kororythm") {
                                val ip = p.address.hostAddress ?: continue
                                answers += PcHello.parse(j, ip).copy(link = Link.of(ip))
                            }
                        } catch (_: SocketTimeoutException) {
                        } catch (_: org.json.JSONException) {
                        }
                    }
                }
            }
            runCatching { // a USB cable with adb reverse set by the PC
                val c = SyncClient("127.0.0.1", SyncProtocol.PORT, null)
                c.connectTimeoutMs = 700
                val h = c.hello()
                c.seenFp?.let { fp -> answers += h.copy(host = "127.0.0.1", fp = fp, link = Link.USB_ADB) }
            }
            answers.groupBy { it.fp }.values.map { same -> same.minBy { it.link.ordinal } }
        }
    }
}
