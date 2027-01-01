package io.github.dimitrimabom.rlc

import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.InputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** L'invitation d'un PC à lire avec lui. */
data class Offer(val id: String, val from: String, val host: String, val port: Int, val key: String)

/**
 * Se fait trouver sur le Wi-Fi et reçoit les invitations. Même « langage » que `app/src/link.rs`, côté PC.
 * `answer` est appelé hors du fil de l'interface et peut attendre la réponse de la personne ; `joined` suit, une fois le PC prévenu.
 */
class Link(private val name: String, private val tv: Boolean, private val answer: (Offer) -> Boolean, private val joined: (Offer) -> Unit) {
    private var tcp: ServerSocket? = null
    private var udp: DatagramSocket? = null

    /** Rend faux si le port est déjà pris. */
    fun start(): Boolean = runCatching {
        val t = ServerSocket(PORT).also { tcp = it }
        val u = DatagramSocket(PORT).also { udp = it }
        thread(isDaemon = true) { while (!t.isClosed) { val s = runCatching { t.accept() }.getOrNull() ?: continue; thread(isDaemon = true) { runCatching { s.use(::serve) } } } }
        thread(isDaemon = true) {
            val p = DatagramPacket(ByteArray(64), 64)
            while (!u.isClosed) runCatching {
                p.length = 64
                u.receive(p)
                if (String(p.data, 0, p.length) == "RLC?1") { val b = "RLC!1 $name\t${if (tv) "tv" else "phone"}".toByteArray(); u.send(DatagramPacket(b, b.size, p.socketAddress)) }
            }
        }
    }.onFailure { stop() }.isSuccess

    fun stop() { tcp?.close(); udp?.close(); tcp = null; udp = null }

    private fun serve(s: Socket) {
        s.soTimeout = 10_000
        val i = BufferedInputStream(s.getInputStream())
        val first = line(i).split(' ')
        var size = 0
        while (true) { val l = line(i); if (l.isEmpty()) break; if (l.startsWith("content-length:", true)) size = l.substringAfter(':').trim().toIntOrNull() ?: 0 }
        var yes: Offer? = null
        val (code, body) = when {
            first.getOrNull(0) == "GET" && first.getOrNull(1) == "/hello" -> 200 to JSONObject().put("rlc", name).put("tv", tv)
            first.getOrNull(0) == "POST" && first.getOrNull(1) == "/join" && size in 1..16_384 -> {
                val o = offer(String(read(i, size)), s.inetAddress.hostAddress)
                if (o == null) 400 to JSONObject() else if (answer(o)) { yes = o; 200 to JSONObject() } else 403 to JSONObject()
            }
            else -> 404 to JSONObject()
        }
        val b = body.toString().toByteArray()
        s.getOutputStream().apply { write("HTTP/1.1 $code RLC\r\nContent-Type: application/json\r\nContent-Length: ${b.size}\r\nConnection: close\r\n\r\n".toByteArray()); write(b); flush() }
        yes?.let(joined)
    }

    /** On ne rappelle que l'appareil qui a invité, jamais une adresse écrite dans le message. */
    private fun offer(t: String, peer: String?): Offer? = runCatching {
        val j = JSONObject(t)
        val key = j.getString("key")
        val port = j.getInt("port")
        if (peer == null || port !in 1..65535 || !key.matches(Regex("[0-9a-f]{16,128}"))) null else Offer(j.getString("id"), j.getString("from").take(40), peer, port, key)
    }.getOrNull()

    private fun read(i: InputStream, n: Int): ByteArray { val b = ByteArray(n); var k = 0; while (k < n) { val r = i.read(b, k, n - k); if (r < 0) break; k += r }; return b.copyOf(k) }

    companion object {
        const val PORT = 8770
        fun line(i: InputStream): String { val b = StringBuilder(); while (b.length < 4096) { val c = i.read(); if (c < 0 || c == 10) break; if (c != 13) b.append(c.toChar()) }; return b.toString() }
        fun address(): String? = runCatching { NetworkInterface.getNetworkInterfaces().toList().filter { it.isUp && !it.isLoopback }.flatMap { it.inetAddresses.toList() }.firstOrNull { it is Inet4Address && it.isSiteLocalAddress }?.hostAddress }.getOrNull()
    }
}

/** La ligne ouverte avec le PC : une phrase JSON par ligne, dans les deux sens. `heard` et `lost` arrivent hors du fil de l'interface. */
class Room(val offer: Offer, private val heard: (JSONObject) -> Unit, private val lost: () -> Unit) {
    @Volatile private var closed = false
    @Volatile private var socket: Socket? = null
    private val out = Executors.newSingleThreadExecutor()

    fun open() {
        thread(isDaemon = true) {
            var good = System.currentTimeMillis()
            while (!closed && System.currentTimeMillis() - good < 9000) {      // le Wi-Fi peut hoqueter : on rappelle un moment
                runCatching {
                    Socket().use { s ->
                        s.connect(InetSocketAddress(offer.host, offer.port), 3000)
                        s.tcpNoDelay = true
                        s.soTimeout = 12_000
                        s.getOutputStream().write("GET /${offer.key}/sync HTTP/1.1\r\nHost: ${offer.host}\r\n\r\n".toByteArray())
                        val r = s.getInputStream().bufferedReader()
                        if (r.readLine()?.contains(" 200 ") != true) { closed = true; return@use }
                        while (!r.readLine().isNullOrEmpty()) Unit
                        socket = s
                        while (!closed) { val l = r.readLine() ?: break; good = System.currentTimeMillis(); runCatching { JSONObject(l) }.onSuccess(heard) }
                    }
                }
                socket = null
                if (!closed) Thread.sleep(400)
            }
            if (!closed) { closed = true }
            out.shutdown()
            lost()
        }
        thread(isDaemon = true) { while (!closed) { send(JSONObject().put("k", "here")); Thread.sleep(3000) } }
    }
    fun send(j: JSONObject) { runCatching { out.execute { runCatching { socket?.getOutputStream()?.write((j.toString() + "\n").toByteArray()) } } } }
    /** Laisse partir le dernier mot, puis raccroche. */
    fun close() { if (closed) return; closed = true; runCatching { out.execute { runCatching { socket?.close() } } } }
}
