package io.github.dimitrimabom.rlc

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.media.MediaExtractor
import android.media.MediaFormat
import android.os.Handler
import android.os.Looper
import android.widget.TextView
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.util.TreeMap
import java.util.concurrent.Executors
import java.util.zip.Inflater

class Cue(val from: Long, val to: Long, val text: String)

/** Le texte des sous-titres, cerné de noir. */
class SubText(c: Context) : TextView(c) {
    init { gravity = android.view.Gravity.CENTER; setLineSpacing(0f, 1.1f); includeFontPadding = false }
    private var edge = false
    override fun invalidate() { if (!edge) super.invalidate() }
    override fun onDraw(g: Canvas) {
        val c = currentTextColor
        edge = true
        paint.style = Paint.Style.STROKE; paint.strokeWidth = textSize * 0.16f; paint.strokeJoin = Paint.Join.ROUND; setTextColor(Color.BLACK); super.onDraw(g)
        paint.style = Paint.Style.FILL; setTextColor(c); super.onDraw(g)
        edge = false
    }
}

/**
 * Les sous-titres en texte, lus et dessinés ici : VLC parcourrait toutes les polices de l'appareil à la première image,
 * et une télé peut y passer près d'une minute. Les sous-titres en images, eux, restent à VLC.
 */
class Subs(private val c: Context, private val now: () -> Long, private val show: (String) -> Unit, private val note: (String) -> Unit) {
    private val work = Executors.newSingleThreadExecutor { Thread(it, "sous-titres").apply { isDaemon = true; priority = Thread.MIN_PRIORITY } }
    private val ui = Handler(Looper.getMainLooper())
    @Volatile private var turn = 0
    private val cues = TreeMap<Long, Cue>()           // ne se touche que sur le fil de l'écran
    private var book: Mkv? = null                     // ne se touche que sur `work`
    private var file: java.io.Closeable? = null
    private var more = false; private var busy = false; private var read0 = 0L; private var read1 = -1L
    private var said = ""

    fun open(t: Track, lang: String) {
        shut()
        if (lang.isEmpty()) return
        val mine = turn
        work.execute {
            val all = runCatching { beside(t, lang) ?: inside(t, lang) }.onFailure { note("sous-titres : ${it.javaClass.simpleName}") }.getOrNull()
            val long = book != null
            ui.post { if (mine == turn) { all?.forEach(::put); more = long; if (long || !all.isNullOrEmpty()) { note("sous-titres : ${if (long) "dans le fichier" else "${all?.size} phrases"}"); ui.post(beat) } } }
        }
    }
    fun shut() {
        turn++; ui.removeCallbacks(beat); cues.clear(); more = false; busy = false; read0 = 0; read1 = -1
        if (said.isNotEmpty()) { said = ""; show("") }
        work.execute { book = null; runCatching { file?.close() }; file = null }
    }
    fun close() { shut(); work.shutdown() }
    private fun put(q: Cue) { val o = cues[q.from]; cues[q.from] = if (o == null || o.text == q.text) q else Cue(q.from, maxOf(o.to, q.to), o.text + "\n" + q.text) }

    private val beat = object : Runnable {
        override fun run() {
            val t = now()
            val on = cues.headMap(t, true).descendingMap().values.asSequence().take(6).filter { t < it.to }.map { it.text }.toList().reversed().joinToString("\n")
            if (on != said) { said = on; show(on) }
            if (more && !busy) { if (t < read0 || t > read1) fetch(t, true) else if (read1 - t < 30_000) fetch(read1, false) }
            ui.postDelayed(this, 80)
        }
    }
    /** La suite du fichier, une minute à la fois. */
    private fun fetch(t: Long, jump: Boolean) {
        busy = true; val mine = turn
        work.execute {
            val l = ArrayList<Cue>()
            val end = runCatching { book?.run { if (jump) seek(t); read(t + 60_000, l) } }.getOrNull()
            ui.post {
                if (mine != turn) return@post
                busy = false
                if (end == null) { more = false; return@post }
                if (jump) { cues.clear(); read0 = (t - 10_000).coerceAtLeast(0) }
                read1 = if (end < 0) Long.MAX_VALUE / 2 else end
                l.forEach(::put)
            }
        }
    }

    // ---- où les trouver

    private fun same(a: String?, lang: String) = a != null && CODES[lang]?.any { a.lowercase().substringBefore('-') == it } == true
    /** Un fichier posé à côté de la vidéo, quand Android le laisse voir. */
    private fun beside(t: Track, lang: String): List<Cue>? {
        if (t.link != null) return null
        val name = File(t.path).nameWithoutExtension
        val l = File(t.path).parentFile?.listFiles { f -> f.extension.lowercase() in KINDS && f.name.startsWith(name, true) } ?: return null
        fun tag(f: File) = f.nameWithoutExtension.drop(name.length).trim('.', '_', '-', ' ')
        val f = l.firstOrNull { same(tag(it), lang) } ?: l.firstOrNull { tag(it).isEmpty() } ?: return null
        if (f.length() > 20_000_000) return null
        return parse(words(f.readBytes()))
    }
    private fun inside(t: Track, lang: String): List<Cue>? {
        val s = if (t.link != null) c.contentResolver.openAssetFileDescriptor(t.link, "r")!!.createInputStream() else FileInputStream(t.path)
        val m = Mkv.of(s.channel) { same(it, lang) }
        if (m != null) { file = s; book = m; return null }
        s.close()
        val x = MediaExtractor()
        try {
            if (t.link != null) x.setDataSource(c, t.link, null) else x.setDataSource(t.path)
            val k = (0 until x.trackCount).firstOrNull { val f = x.getTrackFormat(it); f.getString(MediaFormat.KEY_MIME) == "text/3gpp-tt" && same(f.getString(MediaFormat.KEY_LANGUAGE), lang) } ?: return null
            x.selectTrack(k)
            val b = ByteBuffer.allocate(65536); val l = ArrayList<Pair<Long, String>>()
            while (l.size < 50_000) {
                b.clear(); val n = x.readSampleData(b, 0); if (n < 0) break
                val size = if (n >= 2) (b.get(0).toInt() and 255 shl 8) or (b.get(1).toInt() and 255) else 0
                l.add(x.sampleTime / 1000 to if (size in 1..n - 2) String(b.array(), 2, size, Charsets.UTF_8) else "")
                x.advance()
            }
            return l.mapIndexedNotNull { i, (at, s1) -> clean(s1).takeIf { it.isNotEmpty() }?.let { Cue(at, l.getOrNull(i + 1)?.first ?: (at + 5000), it) } }
        } finally { x.release() }
    }

    companion object {
        val LANGS = listOf("fr" to "Français", "en" to "Anglais", "es" to "Espagnol", "de" to "Allemand", "it" to "Italien", "pt" to "Portugais", "ja" to "Japonais", "ar" to "Arabe")
        val CODES = mapOf("fr" to listOf("fre", "fra", "fr"), "en" to listOf("eng", "en"), "es" to listOf("spa", "es"), "de" to listOf("ger", "deu", "de"), "it" to listOf("ita", "it"), "pt" to listOf("por", "pt"), "ja" to listOf("jpn", "ja"), "ar" to listOf("ara", "ar"))
        private val KINDS = listOf("srt", "vtt", "ass", "ssa")
        private val CLOCK = Regex("(?:(\\d+):)?(\\d+):(\\d+)[.,](\\d{1,3})")
        private fun at(s: String) = CLOCK.find(s)?.destructured?.let { (h, m, x, f) -> ((h.toLongOrNull() ?: 0) * 3600 + m.toLong() * 60 + x.toLong()) * 1000 + f.padEnd(3, '0').toLong() }
        fun clean(s: String) = s.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ").replace(Regex("\\{[^}]*\\}|</?[a-zA-Z][^>]*>"), "").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("\r", "").trim()
        /** Une ligne de dialogue ASS : le texte vient après [n] virgules. Un dessin n'est pas du texte. */
        fun said(s: String, n: Int) = s.split(",", limit = n + 1).getOrNull(n)?.takeIf { !Regex("\\\\p[1-9]").containsMatchIn(it) }?.let(::clean) ?: ""
        fun words(b: ByteArray): String {
            if (b.size > 1 && b[0] == 0xFF.toByte() && b[1] == 0xFE.toByte()) return String(b, Charsets.UTF_16LE).drop(1)
            if (b.size > 1 && b[0] == 0xFE.toByte() && b[1] == 0xFF.toByte()) return String(b, Charsets.UTF_16BE).drop(1)
            return runCatching { Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(b)).toString().removePrefix("\uFEFF") }.getOrElse { String(b, charset("windows-1252")) }
        }
        fun parse(s: String): List<Cue> {
            if (s.contains("[Events]", true)) return s.lineSequence().filter { it.startsWith("Dialogue:", true) }.mapNotNull { l ->
                val p = l.split(",", limit = 4); if (p.size < 4) return@mapNotNull null
                val a = at(p[1]) ?: return@mapNotNull null; val b = at(p[2]) ?: return@mapNotNull null
                said(l, 9).takeIf { it.isNotEmpty() }?.let { Cue(a, b, it) } }.toList()
            return s.replace("\r", "").split(Regex("\n\\s*\n")).mapNotNull { b ->
                val l = b.lines(); val k = l.indexOfFirst { "-->" in it }; if (k < 0) return@mapNotNull null
                val (x, y) = l[k].split("-->", limit = 2); val a = at(x) ?: return@mapNotNull null; val z = at(y) ?: return@mapNotNull null
                clean(l.drop(k + 1).joinToString("\n")).takeIf { it.isNotEmpty() }?.let { Cue(a, z, it) } }
        }
    }
}

/** Une vidéo .mkv ou .webm : seule la piste de sous-titres voulue est lue, l'image et le son sont sautés. */
class Mkv private constructor(private val f: FileChannel) {
    private val size = f.size()
    private var scale = 1_000_000L; private var first = 0L; private var track = -1L; private var ass = false
    private var zip = false; private var head = ByteArray(0)
    private var pos = 0L; private var clock = 0L
    // une petite fenêtre : les en-têtes se suivent de près, les images sont grosses
    private val box = ByteBuffer.allocate(16384); private var at0 = 0L; private var has = 0
    private fun byte(p: Long): Int {
        if (p < at0 || p >= at0 + has) { box.clear(); has = f.read(box, p).coerceAtLeast(0); at0 = p; if (has == 0) throw java.io.EOFException() }
        return box.get((p - at0).toInt()).toInt() and 255
    }
    private fun bytes(p: Long, n: Int): ByteArray { val b = ByteBuffer.allocate(n); var k = p; while (b.hasRemaining()) { val r = f.read(b, k); if (r <= 0) throw java.io.EOFException(); k += r }; return b.array() }
    private fun num(p: Long, n: Int): Long { var v = 0L; for (i in 0 until n) v = (v shl 8) or byte(p + i).toLong(); return v }
    /** Un morceau : son nom, où il commence, où il finit ; fin à -1 quand le fichier ne le dit pas. */
    private class Bit(val id: Long, val at: Long, val end: Long)
    private fun size(p: Long): Pair<Int, Long> { val b = byte(p); if (b == 0) throw java.io.IOException(); val n = Integer.numberOfLeadingZeros(b) - 23; var v = (b and ((1 shl (8 - n)) - 1)).toLong(); var full = v == ((1 shl (8 - n)) - 1).toLong(); for (i in 1 until n) { val x = byte(p + i); if (x != 255) full = false; v = (v shl 8) or x.toLong() }; return n to if (full) -1 else v }
    private fun bit(p: Long): Bit { val b = byte(p); if (b < 16) throw java.io.IOException(); val n = Integer.numberOfLeadingZeros(b) - 23; val (k, s) = size(p + n); return Bit(num(p, n), p + n + k, if (s < 0) -1 else p + n + k + s) }
    private inline fun each(b: Bit, f: (Bit) -> Unit) { var p = b.at; while (p < b.end) { val x = bit(p); f(x); if (x.end < 0) return; p = x.end } }
    private fun Bit.int() = num(at, (end - at).toInt().coerceIn(0, 8))
    private fun Bit.str() = String(bytes(at, (end - at).toInt().coerceIn(0, 256))).trimEnd('\u0000')

    private fun begin(want: (String) -> Boolean): Boolean {
        if (size < 64 || num(0, 4) != 0x1A45DFA3L) return false
        val seg = bit(bit(0).end); if (seg.id != 0x18538067L) return false
        var p = seg.at
        while (p < size) {
            val b = bit(p)
            when (b.id) {
                0x1549A966L -> each(b) { if (it.id == 0x2AD7B1L) scale = it.int() }
                0x1654AE6BL -> each(b) { if (it.id == 0xAEL && track < 0) entry(it, want) }
                0x1F43B675L -> { first = p; pos = p; return track >= 0 }
            }
            if (b.end < 0) return false
            p = b.end
        }
        return false
    }
    private fun entry(e: Bit, want: (String) -> Boolean) {
        var n = -1L; var kind = 0L; var codec = ""; var lang = "eng"; var bcp = ""; var z = false; var h = ByteArray(0); var odd = false
        each(e) { x -> when (x.id) {
            0xD7L -> n = x.int(); 0x83L -> kind = x.int(); 0x86L -> codec = x.str(); 0x22B59CL -> lang = x.str(); 0x22B59DL -> bcp = x.str()
            0x6D80L -> each(x) { y -> if (y.id == 0x6240L) each(y) { c -> if (c.id == 0x5035L) odd = true else if (c.id == 0x5034L) { var a = 0L; var s = ByteArray(0); each(c) { if (it.id == 0x4254L) a = it.int() else if (it.id == 0x4255L) s = bytes(it.at, (it.end - it.at).toInt().coerceIn(0, 1024)) }; if (a == 0L) z = true else if (a == 3L) h = s else odd = true } } }
        } }
        val text = codec == "S_TEXT/UTF8" || codec == "S_TEXT/ASCII" || codec == "S_TEXT/WEBVTT"; val a = codec in listOf("S_TEXT/ASS", "S_TEXT/SSA", "S_ASS", "S_SSA")
        if (kind != 17L || odd || !(text || a) || !want(bcp.ifEmpty { lang })) return
        track = n; ass = a; zip = z; head = h
    }

    /** Se pose un peu avant [t], sans table : on coupe le fichier en deux jusqu'à s'en approcher. */
    fun seek(t: Long) {
        val want = (t - 10_000).coerceAtLeast(0)
        var lo = first; var hi = size
        while (hi - lo > 4_000_000) {
            val m = lo + (hi - lo) / 2; val c = cluster(m, hi)
            if (c == null || c.second > want) hi = m else lo = c.first
        }
        pos = lo
    }
    private fun cluster(from: Long, to: Long): Pair<Long, Long>? {
        var p = from; val end = minOf(to, from + 32_000_000)
        while (p < end) {
            val n = minOf(262_144L, size - p).toInt(); if (n < 16) return null
            val b = bytes(p, n)
            for (i in 0..n - 4) if (b[i] == 0x1F.toByte() && b[i + 1] == 0x43.toByte() && b[i + 2] == 0xB6.toByte() && b[i + 3] == 0x75.toByte())
                runCatching { time(bit(p + i)) }.getOrNull()?.let { return p + i to it }
            p += n - 3
        }
        return null
    }
    private fun time(c: Bit): Long? { var p = c.at; repeat(4) { val b = bit(p); if (b.id == 0xE7L) return b.int() * scale / 1_000_000; if (b.end < 0) return null; p = b.end }; return null }

    /** Lit jusqu'à [until]. Rend l'heure atteinte, ou -1 à la fin du fichier. */
    fun read(until: Long, out: MutableList<Cue>): Long {
        try {
            while (pos < size) {
                val b = bit(pos)
                when (b.id) {
                    0x1F43B675L -> { val t = time(b); if (t != null) { clock = t; if (t > until) return t }; pos = b.at; continue }      // on entre dedans
                    0xA3L -> block(b.at, b.end, -1, out)
                    0xA0L -> { var k: Bit? = null; var d = -1L; each(b) { if (it.id == 0xA1L) k = it else if (it.id == 0x9BL) d = it.int() * scale / 1_000_000 }; k?.let { block(it.at, it.end, d, out) } }
                }
                if (b.end < 0) return -1
                pos = b.end
            }
        } catch (_: java.io.IOException) {}
        return -1
    }
    private fun block(p: Long, end: Long, long: Long, out: MutableList<Cue>) {
        val (k, n) = size(p)
        if (n != track || end - p > 1_000_000) return
        val t = clock + num(p + k, 2).toShort() * scale / 1_000_000
        var b = bytes(p + k + 3, (end - p - k - 3).toInt())
        if (zip) b = Inflater().run { setInput(b); val o = ByteArrayOutputStream(); val w = ByteArray(8192); while (!finished()) { val r = inflate(w); if (r == 0) break; o.write(w, 0, r) }; end(); o.toByteArray() } else if (head.isNotEmpty()) b = head + b
        val s = String(b, Charsets.UTF_8).trimEnd('\u0000'); val x = if (ass) Subs.said(s, 8) else Subs.clean(s)
        if (x.isNotEmpty()) out.add(Cue(t, t + if (long > 0) long else 4000, x))
    }
    companion object { fun of(f: FileChannel, want: (String) -> Boolean): Mkv? = runCatching { Mkv(f).takeIf { it.begin(want) } }.getOrNull() }
}
