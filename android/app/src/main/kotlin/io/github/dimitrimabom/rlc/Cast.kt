package io.github.dimitrimabom.rlc

import android.content.Context
import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.OutputStream
import java.io.RandomAccessFile
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.security.SecureRandom
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** Un appareil du Wi-Fi où RLC est ouvert. */
data class Near(val name: String, val host: String, val tv: Boolean)

/** Le Wi-Fi lui-même : un VPN actif sur le téléphone enverrait nos messages ailleurs. */
private fun wifi(c: Context): Network? = runCatching {
    val m = c.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    @Suppress("DEPRECATION") m.allNetworks.firstOrNull { n -> m.getNetworkCapabilities(n)?.let { (it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || it.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) && !it.hasTransport(NetworkCapabilities.TRANSPORT_VPN) } == true }
}.getOrNull()

object Finder {
    /** Appelle les appareils tant que [go] ; [out] arrive hors du fil de l'interface, plusieurs fois pour le même. */
    fun look(c: Context, go: () -> Boolean, out: (Near) -> Unit) = thread(isDaemon = true) {
        runCatching {
            DatagramSocket().use { u ->
                u.broadcast = true; u.soTimeout = 300
                runCatching { wifi(c)?.bindSocket(u) }
                val all = NetworkInterface.getNetworkInterfaces().toList().filter { it.isUp && !it.isLoopback }.flatMap { it.interfaceAddresses }
                val mine = all.mapNotNull { it.address?.hostAddress }
                val to = all.mapNotNull { it.broadcast } + InetAddress.getByName("255.255.255.255")
                val ask = "RLC?1".toByteArray(); val p = DatagramPacket(ByteArray(256), 256); var next = 0L
                while (go()) {
                    val t = System.currentTimeMillis()
                    if (t >= next) { next = t + 1500; for (a in to) runCatching { u.send(DatagramPacket(ask, ask.size, a, Link.PORT)) } }
                    p.length = 256
                    if (runCatching { u.receive(p) }.isFailure) continue
                    val s = String(p.data, 0, p.length); val h = p.address.hostAddress ?: continue
                    if (s.startsWith("RLC!1 ") && h !in mine) out(Near(s.drop(6).substringBefore('\t').take(40), h, s.endsWith("\ttv")))
                }
            }
        }
    }
}

/**
 * La lecture d'ici sur un autre appareil. Le téléphone tient la place du PC : même langage que `app/src/link.rs` et `cast.rs`.
 * Il prête le fichier en cours, derrière un mot secret et à cette seule adresse, et mène l'heure et la file.
 * Tout ce qui n'est pas réseau se passe sur le fil de l'écran.
 */
class Cast(private val c: Context, private val me: String, val to: Near, private val lib: Library, private val follow: Follow, private val local: Local, private val up: () -> Unit, private val left: (String) -> Unit) {
    private val ui = Handler(Looper.getMainLooper())
    private val key = secret()
    private val server = ServerSocket(0)
    private val work = Executors.newSingleThreadExecutor()      // les phrases partent dans l'ordre
    @Volatile private var closed = false
    @Volatile private var line: Socket? = null
    @Volatile private var lent: Lent? = null
    private var begun = false
    private var media: JSONObject? = null; private var queue: JSONObject? = null
    private var n = 0; private var hold = false; private var run = false; private var rate = 1.0
    private var theirs = false      // c'est l'autre appareil qui a demandé
    var volume = 100; private set
    var lamp = 100; private set      // la luminosité là-bas
    private val awake = (c.getSystemService(Context.POWER_SERVICE) as PowerManager).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "rlc:tele").apply { setReferenceCounted(false) }
    @Suppress("DEPRECATION") private val radio = (c.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "rlc:tele").apply { setReferenceCounted(false) }

    /** Le fichier en cours et ses images. */
    private class Lent(val word: String, val t: Track, val art: Bitmap?) {
        private val face by lazy { art ?: Art.draw(t.file, true, 560, 0f, false) }
        private val made = HashMap<String, ByteArray>()
        @Synchronized fun part(p: String): ByteArray? = made[p] ?: when {
            p == "" -> bytes(face, art != null)
            p == "glow" -> bytes(Art.glow(face, if (art != null) 1f else 2.2f), false)
            p == "back" && art != null -> bytes(Art.back(art), true)
            p.length == 2 && p[0] == 'r' && p[1].isDigit() && art == null -> bytes(Art.draw(t.file, true, 560, (p[1] - '0') / 9f, false), false)
            else -> null
        }?.also { made[p] = it }
    }

    // ---- se connecter

    fun open() {
        thread(isDaemon = true) { while (!closed) { val s = runCatching { server.accept() }.getOrNull() ?: continue; thread(isDaemon = true) { runCatching { s.use(::serve) } } } }
        thread(isDaemon = true) {
            val code = runCatching { invite() }.getOrDefault(0)
            val why = when (code) { 200 -> null; 403 -> "${to.name} a refusé"; 404 -> "Mets RLC à jour sur ${to.name}"; else -> "${to.name} ne répond pas" }
            ui.post { if (closed) return@post; if (why != null) end(why) else ui.postDelayed({ if (!begun) end("${to.name} ne répond pas") }, 12_000) }
        }
    }
    /** L'autre appareil peut poser la question à la personne : on attend jusqu'à 45 s. */
    private fun invite(): Int {
        val p = c.getSharedPreferences("me", Context.MODE_PRIVATE)
        val id = p.getString("id", null) ?: secret().also { p.edit().putString("id", it).apply() }
        val b = JSONObject().put("id", id).put("from", me).put("port", server.localPort).put("key", key).toString().toByteArray()
        return Socket().use { s ->
            runCatching { wifi(c)?.bindSocket(s) }
            s.connect(InetSocketAddress(to.host, Link.PORT), 3000); s.soTimeout = 45_000
            s.getOutputStream().apply { write("POST /join HTTP/1.1\r\nHost: ${to.host}\r\nContent-Type: application/json\r\nContent-Length: ${b.size}\r\nConnection: close\r\n\r\n".toByteArray()); write(b); flush() }
            Link.line(s.getInputStream()).split(' ').getOrNull(1)?.toIntOrNull() ?: 0
        }
    }
    /** Plus rien là-bas. [why] : personne ne l'a demandé ici. */
    private fun end(why: String) { if (closed) return; close(); left(why) }
    fun close() {
        if (closed) return
        closed = true; ui.removeCallbacks(tick)
        runCatching { awake.release() }; runCatching { radio.release() }
        work.execute { write("""{"k":"bye"}"""); Thread.sleep(200); runCatching { line?.close() }; runCatching { server.close() }; lent = null }
        work.shutdown()
    }

    // ---- ce qui part

    private fun write(s: String) { runCatching { line?.getOutputStream()?.write((s + "\n").toByteArray()) } }
    private fun send(j: JSONObject) { val s = j.toString(); runCatching { work.execute { write(s) } } }
    private fun clock(at: Long) = JSONObject().put("k", "clock").put("n", n).put("at", at).put("run", run && !hold).put("rate", rate).put("wait", hold && run)
    private val tick = object : Runnable { override fun run() { if (closed) return; if (n > 0) send(clock(follow.want())); ui.postDelayed(this, 1000) } }

    /** Une phrase de la lecture d'ici : l'autre appareil la reçoit, et ce téléphone entend ce qui est rendu. */
    fun pass(j: JSONObject): JSONObject? {
        when (j.optString("k")) {
            "media" -> {
                val t = local.now ?: return j
                n = j.getInt("n"); hold = true; run = true
                val word = secret()
                val m = JSONObject().put("k", "media").put("n", n).put("title", t.title).put("song", if (t.audio) t.title else "").put("artist", t.artist).put("audio", t.audio).put("len", t.length).put("at", j.optLong("at")).put("round", j.optBoolean("round")).put("see", true)
                    .put("ground", String.format(java.util.Locale.ROOT, "#%06x", Art.ground(t.file) and 0xffffff)).put("port", server.localPort).put("path", "/$word/v.${t.file.substringAfterLast('.', "").filter { it.isLetterOrDigit() && it.code < 128 }}").put("art", "/$word/art")
                media = m
                runCatching { work.execute { val a = if (t.audio) lib.sleeve(t, 700) else null; lent = Lent(word, t, a); val s = synchronized(m) { m.put("ring", a == null).toString() }; write(s) } }
                return j.put("see", false)
            }
            "clock" -> {
                if (j.has("run")) run = j.getBoolean("run")
                rate = j.optDouble("rate", 1.0)
                val x = clock(j.optLong("at")); if (j.has("len")) { x.put("len", j.getLong("len")); media?.let { m -> synchronized(m) { m.put("len", j.getLong("len")) } } }
                send(x); return x
            }
            "queue" -> { queue = j; send(j) }
            "vol" -> { volume = j.optInt("v", 100).coerceIn(0, 100); send(j) }
            "found" -> if (theirs) { send(j); return null }
            "note" -> if (theirs) send(j)
        }
        return j
    }
    fun light(v: Int) { if (v == lamp) return; lamp = v; send(JSONObject().put("k", "light").put("v", v)) }
    /** La forme du son, une fois mesurée ici : l'autre appareil n'a pas à refaire le travail. */
    fun wave(of: Int, beats: FloatArray, wave: FloatArray) {
        val m = media ?: return
        if (of != n || wave.isEmpty()) return
        val l = JSONArray(); for (v in wave) l.put((v * 100).toInt())
        val b = String(CharArray(beats.size) { '0' + (beats[it].coerceIn(0f, 1f) * 60).toInt() })
        synchronized(m) { m.put("wave", l).put("beat", b).put("fps", Pulse.FPS) }
        send(JSONObject().put("k", "wave").put("n", n).put("list", l).put("beat", b).put("fps", Pulse.FPS))
    }

    // ---- ce qui arrive

    /** La ligne vient de s'ouvrir, ou de se rouvrir après une coupure. */
    private fun opened() {
        if (closed) return
        send(JSONObject().put("k", "hi").put("from", me).put("you", to.host).put("phone", true))
        send(JSONObject().put("k", "vol").put("v", volume)); screens()
        if (lamp < 100) send(JSONObject().put("k", "light").put("v", lamp))
        if (!begun) { begun = true; awake.acquire(); radio.acquire(); ui.postDelayed(tick, 1000); return up() }
        val m = media ?: return
        hold = true
        runCatching { val at = follow.want(); work.execute { write(synchronized(m) { m.put("at", at).toString() }) } }
        queue?.let(::send); local.clock()
    }
    private fun screens() = send(JSONObject().put("k", "screens").put("scan", false).put("list", JSONArray().put(JSONObject().put("id", to.host).put("name", to.name).put("tv", to.tv).put("on", true).put("ask", false).put("vol", volume))))
    private fun said(j: JSONObject) {
        if (closed) return
        val same = j.optInt("n") == n
        when (j.optString("k")) {
            "here", "hi", "see", "join" -> {}
            "ready" -> if (same && hold) { hold = false; local.clock() }
            "wait" -> if (same && !hold) { hold = true; local.clock() }
            "end" -> if (same) local.ended()
            "len" -> if (same) local.length(j.optLong("v"))
            "scan" -> screens()
            "stop", "home" -> end("${to.name} a arrêté la lecture")
            else -> { theirs = true; try { local.hear(j) } finally { theirs = false } }
        }
    }

    // ---- prêter

    private fun serve(s: Socket) {
        s.soTimeout = 60_000
        if (s.inetAddress.hostAddress != to.host) return
        val i = BufferedInputStream(s.getInputStream()); val o = s.getOutputStream()
        while (!closed) {
            val first = Link.line(i).split(' ')
            if (first.size < 2) return
            var want: String? = null
            while (true) { val l = Link.line(i); if (l.isEmpty()) break; if (l.startsWith("range:", true)) want = l.substringAfter(':').trim() }
            val p = first[1].trim('/').split('/')
            val get = first[0] == "GET"
            if (get && p == listOf(key, "sync")) return listen(s, i, o)
            if (get && p.size == 3 && p[0] == key && p[1] == "thumb") return image(o, p[2].toLongOrNull()?.let(lib::small)?.let { bytes(it, true) })
            val x = lent?.takeIf { it.word == p[0] }
            if (get && x != null && p.getOrNull(1) == "art") return image(o, x.part(p.getOrElse(2) { "" }))
            if (x == null || p.size != 2 || !p[1].startsWith("v.") || !(get || first[0] == "HEAD")) return image(o, null)
            if (!file(x.t, want, get, o)) return
        }
    }
    private fun image(o: OutputStream, b: ByteArray?) { o.write("HTTP/1.1 ${if (b == null) "404 Not Found" else "200 OK"}\r\nContent-Length: ${b?.size ?: 0}\r\nConnection: close\r\n\r\n".toByteArray()); b?.let(o::write); o.flush() }
    /** Le fichier, ou le morceau demandé. Faux : la connexion est à refaire. */
    private fun file(t: Track, want: String?, body: Boolean, o: OutputStream): Boolean {
        val f = runCatching { t.link?.let { android.os.ParcelFileDescriptor.AutoCloseInputStream(c.contentResolver.openFileDescriptor(it, "r")).channel } ?: RandomAccessFile(t.path, "r").channel }.getOrNull() ?: run { image(o, null); return false }
        f.use {
            val size = f.size()
            val r = want?.let { range(it, size) }
            if (want != null && r == null) { o.write("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */$size\r\nContent-Length: 0\r\n\r\n".toByteArray()); return true }
            val (a, b) = r ?: (0L to size - 1)
            o.write(("HTTP/1.1 ${if (r != null) "206 Partial Content" else "200 OK"}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: ${b - a + 1}\r\n" + (if (r != null) "Content-Range: bytes $a-$b/$size\r\n" else "") + "\r\n").toByteArray())
            if (!body) return true
            f.position(a)
            var rest = b - a + 1; val buf = ByteArray(1 shl 17)
            while (rest > 0 && !closed) { val k = f.read(java.nio.ByteBuffer.wrap(buf, 0, minOf(rest, buf.size.toLong()).toInt())); if (k <= 0) return false; o.write(buf, 0, k); rest -= k }
            return rest == 0L
        }
    }
    /** La ligne : une phrase JSON par ligne, dans les deux sens. L'appareil parle toutes les 3 s, un silence est une panne. */
    private fun listen(s: Socket, i: BufferedInputStream, o: OutputStream) {
        s.tcpNoDelay = true; s.soTimeout = 12_000
        o.write("HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n".toByteArray()); o.flush()
        line = s; ui.post(::opened)
        val r = i.bufferedReader()
        try { while (!closed) { val l = r.readLine() ?: break; val j = runCatching { JSONObject(l) }.getOrNull() ?: continue; ui.post { said(j) } } } catch (_: java.io.IOException) {}
        if (line === s) { line = null; ui.postDelayed({ if (line == null) end("Connexion perdue avec ${to.name}") }, 10_000) }
    }

    companion object {
        private fun secret() = ByteArray(16).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
        private fun bytes(b: Bitmap, photo: Boolean): ByteArray = ByteArrayOutputStream().also { b.compress(if (photo) Bitmap.CompressFormat.JPEG else Bitmap.CompressFormat.PNG, 88, it) }.toByteArray()
        /** « bytes=10- », « bytes=10-20 » ou « bytes=-5 » : premier et dernier octets. */
        fun range(h: String, size: Long): Pair<Long, Long>? {
            val x = h.removePrefix("bytes=").split('-', limit = 2)
            if (!h.startsWith("bytes=") || x.size != 2 || size <= 0) return null
            val a = if (x[0].isEmpty()) (size - (x[1].toLongOrNull() ?: return null)).coerceAtLeast(0) else x[0].toLongOrNull() ?: return null
            val b = if (x[0].isEmpty() || x[1].isEmpty()) size - 1 else minOf(x[1].toLongOrNull() ?: return null, size - 1)
            return if (a <= b) a to b else null
        }
    }
}
