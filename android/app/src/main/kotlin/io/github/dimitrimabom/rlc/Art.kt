package io.github.dimitrimabom.rlc

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/** Les dessins de RLC, calculés comme sur le PC (`app/src/art.rs`) : le même nom donne le même dessin partout. */
object Art {
    private val TONES = arrayOf(
        intArrayOf(0xFF38BDF8.toInt(), 0xFF6C8CFF.toInt(), 0xFFF052B3.toInt()), intArrayOf(0xFF38BDF8.toInt(), 0xFF18AAD3.toInt(), 0xFF19D3A2.toInt()),
        intArrayOf(0xFF6C8CFF.toInt(), 0xFF8E42FF.toInt(), 0xFF38BDF8.toInt()), intArrayOf(0xFFF052B3.toInt(), 0xFF8E42FF.toInt(), 0xFF38BDF8.toInt()),
        intArrayOf(0xFF19D3A2.toInt(), 0xFF38BDF8.toInt(), 0xFF185DD3.toInt()), intArrayOf(0xFF38BDF8.toInt(), 0xFF8E42FF.toInt(), 0xFFE15032.toInt()))
    private val GROUNDS = intArrayOf(0xFF0C1A30.toInt(), 0xFF0A1F2B.toInt(), 0xFF150F30.toInt(), 0xFF1C0F2C.toInt(), 0xFF0A2024.toInt(), 0xFF141230.toInt())

    private class Rng(name: String) {
        private var s = name.toByteArray().fold(0xcbf29ce484222325UL) { h, b -> (h xor (b.toInt() and 255).toULong()) * 0x100000001b3UL }
        fun next(): ULong { s += 0x9e3779b97f4a7c15UL; var z = s; z = (z xor (z shr 30)) * 0xbf58476d1ce4e5b9UL; z = (z xor (z shr 27)) * 0x94d049bb133111ebUL; return z xor (z shr 31) }
        fun range(a: Float, b: Float) = a + (b - a) * ((next() shr 40).toFloat() / (1 shl 24))
    }
    fun ground(name: String) = GROUNDS[(Rng(name).next() % 6UL).toInt()]

    /** Ruban d'ondes (vidéo) ou onde en cercle (audio). [e], de 0 à 1, ouvre le cercle avec le son. Sans [full], le fond reste transparent. */
    fun draw(name: String, audio: Boolean, wide: Int, e: Float = 0f, full: Boolean = true): Bitmap {
        val r = Rng(name); val tone = (r.next() % 6UL).toInt()
        val (w, h) = if (audio) 200f to 200f else 316f to 178f
        val b = Bitmap.createBitmap(wide, (wide * h / w).toInt(), Bitmap.Config.ARGB_8888)
        val g = Canvas(b); g.scale(wide / w, wide / w)
        if (full) g.drawColor(GROUNDS[tone])
        val tau = 2 * PI.toFloat()
        val p = r.range(0f, tau); val tw = r.range(0.8f, 1.7f)
        val f = r.range(1.1f, 2.1f); val a = h * r.range(0.24f, 0.34f); val c = r.range(0.35f, 0.65f) * w; val k = 3f + (r.next() % 4UL).toFloat()
        val ink = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; shader = LinearGradient(0f, 0f, w, h * 0.3f, TONES[tone], null, Shader.TileMode.CLAMP) }
        val n = if (audio) 26 else 30
        val path = Path()
        for (i in 0 until n) {
            val u = 2f * i / (n - 1) - 1; val v = 1 - abs(u)
            path.rewind()
            if (audio) {
                for (j in 0..180) { val q = tau * j / 180; val l = 52 + u * 17 * (1 + 0.35f * e) + 13 * (1 + 0.8f * e) * sin(k * q + p + u * tw) * (1 - 0.3f * abs(u)); val x = 100 + l * cos(q); val y = 100 + l * sin(q); if (j == 0) path.moveTo(x, y) else path.lineTo(x, y) }
                path.close()
            } else for (j in -2 until 73) { val x = w * j / 70; val y = h / 2 + exp(-((x - c) / (w * 0.55f)).pow(2)) * a * sin(tau * f * x / w + p + u * tw) * (1 - 0.4f * abs(u)) + u * h * 0.1f; if (j == -2) path.moveTo(x, y) else path.lineTo(x, y) }
            ink.strokeWidth = 0.7f + 0.65f * v; ink.alpha = ((0.25f + 0.65f * v) * 255).toInt()
            g.drawPath(path, ink)
        }
        if (audio && full) g.drawCircle(100f, 100f, 9f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = -1 })
        return b
    }

    /** Trois passages d'une moyenne glissante valent un flou gaussien. Quatre nombres par point. */
    private fun blur(px: FloatArray, w: Int, h: Int, sigma: Float) {
        val r = max(1, ((sqrt(4 * sigma * sigma + 1) - 1) / 2 + 0.5f).toInt())
        val line = FloatArray(max(w, h))
        repeat(3) {
            for (way in 0..1) {
                val (n, m) = if (way == 0) w to h else h to w
                for (o in 0 until m) for (c in 0..3) {
                    fun at(i: Int) = (if (way == 0) o * w + i else i * w + o) * 4 + c
                    for (i in 0 until n) line[i] = px[at(i)]
                    var sum = 0f
                    for (i in -r..r) sum += line[i.coerceIn(0, n - 1)]
                    for (i in 0 until n) { px[at(i)] = sum / (2 * r + 1); sum += line[min(i + r + 1, n - 1)] - line[max(i - r, 0)] }
                }
            }
        }
    }
    private fun fit(b: Bitmap, side: Int): Bitmap { val k = side.toFloat() / max(b.width, b.height); return Bitmap.createScaledBitmap(b, max(1, (b.width * k).toInt()), max(1, (b.height * k).toInt()), true) }

    /** La lumière autour de l'image : la même, floue et plus vive. */
    fun glow(b: Bitmap, gain: Float): Bitmap {
        val s = fit(b, 60); val px = FloatArray(100 * 100 * 4)
        val (x0, y0) = (100 - s.width) / 2 to (100 - s.height) / 2
        for (y in 0 until s.height) for (x in 0 until s.width) { val c = s.getPixel(x, y); val a = (c ushr 24) / 255f; val i = ((y + y0) * 100 + x + x0) * 4; px[i] = (c shr 16 and 255) * a; px[i + 1] = (c shr 8 and 255) * a; px[i + 2] = (c and 255) * a; px[i + 3] = a * 255 }
        blur(px, 100, 100, 8.6f)
        val out = IntArray(100 * 100) { i ->
            val a = min(px[i * 4 + 3] * gain, 255f)
            if (a < 1) 0 else { val m = (px[i * 4] + px[i * 4 + 1] + px[i * 4 + 2]) / 3; val v = { k: Int -> (((m + (px[i * 4 + k] - m) * 1.3f) * gain).coerceIn(0f, a) * 255 / a).toInt().coerceIn(0, 255) }; (a.toInt() shl 24) or (v(0) shl 16) or (v(1) shl 8) or v(2) }
        }
        return Bitmap.createBitmap(out, 100, 100, Bitmap.Config.ARGB_8888)
    }
    /** La pochette en grand derrière l'autre : floue et très sombre. */
    fun back(b: Bitmap): Bitmap {
        val s = fit(b, 200); val (w, h) = s.width to s.height
        val c = IntArray(w * h); s.getPixels(c, 0, w, 0, 0, w, h)
        val px = FloatArray(w * h * 4) { i -> (c[i / 4] shr intArrayOf(16, 8, 0, 24)[i % 4] and 255).toFloat() }
        blur(px, w, h, 3.5f)
        val z = java.util.Random(7)      // un grain léger évite les marches entre deux teintes
        return Bitmap.createBitmap(IntArray(w * h) { i -> val v = { k: Int -> (px[i * 4 + k] * 0.2f + z.nextFloat()).toInt().coerceIn(0, 255) }; (255 shl 24) or (v(0) shl 16) or (v(1) shl 8) or v(2) }, w, h, Bitmap.Config.ARGB_8888)
    }
}

/**
 * Écoute un morceau en avance, sans le jouer, pour en tirer la barre et ce qui fait battre le halo. Mêmes mesures que `app/src/pulse.rs`.
 * Rend deux fois : une première tranche dès que possible, puis tout. [go] devient faux quand le morceau n'intéresse plus.
 */
object Pulse {
    const val FPS = 30
    /** Où garder la mesure d'un morceau : un fichier remplacé par un autre se mesure à nouveau. */
    fun place(dir: java.io.File, t: Track) = java.io.File(dir, "ondes/" + Integer.toHexString(t.path.hashCode()) + "-" + t.size + "-" + t.length)
    /** La mesure déjà faite, s'il y en a une : de quoi faire battre le halo, et la barre. */
    fun kept(f: java.io.File): Pair<FloatArray, FloatArray>? = runCatching {
        if (!f.isFile) return null
        f.setLastModified(System.currentTimeMillis())
        java.io.DataInputStream(f.inputStream().buffered()).use { d ->
            val list = { val b = ByteArray(d.readInt()); d.readFully(b); FloatArray(b.size) { (b[it].toInt() and 255) / 255f } }
            list() to list()
        }
    }.getOrNull()
    private fun keep(f: java.io.File, beats: FloatArray, wave: FloatArray) = runCatching {
        val dir = f.parentFile!!; dir.mkdirs()
        val new = java.io.File.createTempFile("neuf", null, dir)
        java.io.DataOutputStream(new.outputStream().buffered()).use { d -> for (l in listOf(beats, wave)) { d.writeInt(l.size); d.write(ByteArray(l.size) { (l[it].coerceIn(0f, 1f) * 255).toInt().toByte() }) } }
        if (!new.renameTo(f)) new.delete()
        // environ 15 Ko par titre : on garde les 500 derniers écoutés
        dir.listFiles()?.takeIf { it.size > 500 }?.sortedBy { it.lastModified() }?.dropLast(500)?.forEach { it.delete() }
    }
    /** [out] reçoit d'abord de quoi faire battre le halo, sans la barre (null), puis tout ; une barre vide veut dire qu'il n'y en aura pas. */
    fun hear(source: (android.media.MediaExtractor) -> Unit, keep: java.io.File, go: () -> Boolean, out: (FloatArray, FloatArray?) -> Unit) {
        val x = android.media.MediaExtractor()
        var d: android.media.MediaCodec? = null; var done = false
        try {
            source(x)
            val t = (0 until x.trackCount).firstOrNull { x.getTrackFormat(it).getString(android.media.MediaFormat.KEY_MIME)?.startsWith("audio/") == true } ?: return
            x.selectTrack(t)
            val f = x.getTrackFormat(t)
            val c = android.media.MediaCodec.createDecoderByType(f.getString(android.media.MediaFormat.KEY_MIME)!!).also { d = it }
            c.configure(f, null, null, 0); c.start()
            var rate = f.getInteger(android.media.MediaFormat.KEY_SAMPLE_RATE); var ways = f.getInteger(android.media.MediaFormat.KEY_CHANNEL_COUNT); var float = false
            val low = ArrayList<Float>(8000); val rest = ArrayList<Float>(8000)
            var a = 0f; var b = 0f; var l = 0f; var h = 0f; var k = 0; var early = false
            val info = android.media.MediaCodec.BufferInfo(); var fed = false; var idle = 0; var whole = false
            while (go()) {
                if (!fed) { val i = c.dequeueInputBuffer(5000); if (i >= 0) { val n = x.readSampleData(c.getInputBuffer(i)!!, 0); if (n < 0) { c.queueInputBuffer(i, 0, 0, 0, android.media.MediaCodec.BUFFER_FLAG_END_OF_STREAM); fed = true } else { c.queueInputBuffer(i, 0, n, x.sampleTime, 0); x.advance() } } }
                val i = c.dequeueOutputBuffer(info, 5000)
                if (i == android.media.MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) { val o = c.outputFormat; rate = o.getInteger(android.media.MediaFormat.KEY_SAMPLE_RATE); ways = o.getInteger(android.media.MediaFormat.KEY_CHANNEL_COUNT); float = o.containsKey("pcm-encoding") && o.getInteger("pcm-encoding") == android.media.AudioFormat.ENCODING_PCM_FLOAT }
                if (i < 0) { if (fed && ++idle > 400) break; continue }
                idle = 0
                val p = c.getOutputBuffer(i)!!.order(java.nio.ByteOrder.nativeOrder())
                p.position(info.offset); p.limit(info.offset + info.size)
                val s = if (float) null else p.asShortBuffer(); val q = if (float) p.asFloatBuffer() else null
                val n = (s?.remaining() ?: q!!.remaining()) / ways
                val step = 1 - exp(-2 * PI.toFloat() * 130 / rate); val each = rate / FPS
                for (j in 0 until n) {
                    var v = 0f
                    for (w in 0 until ways) v += if (s != null) s.get(j * ways + w).toFloat() else q!!.get(j * ways + w) * 32768
                    v /= ways
                    a += (v - a) * step; b += (a - b) * step; l += b * b; h += (v - a) * (v - a)
                    if (++k >= each) { low.add(sqrt(l / k)); rest.add(sqrt(h / k)); l = 0f; h = 0f; k = 0 }
                }
                c.releaseOutputBuffer(i, false)
                if (!early && low.size > FPS * 40) { early = true; out(beats(low, rest), null) }
                if (info.flags and android.media.MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) { whole = true; break }
            }
            if (go() && low.isNotEmpty()) { done = true; val m = beats(low, rest); val w = wave(low, rest); if (whole) keep(keep, m, w); out(m, w) }
        } catch (_: Exception) {      // format que l'appareil ne sait pas décoder : la barre reste unie
        } finally { runCatching { d?.stop() }; runCatching { d?.release() }; x.release(); if (!done && go()) out(FloatArray(0), FloatArray(0)) }
    }
    private fun beats(low: List<Float>, rest: List<Float>): FloatArray {
        val top = { l: List<Float> -> l.sorted()[(l.size - 1) * 97 / 100] }
        val (x, y) = top(low) to top(rest)
        val tl = max(x, max(y * 0.25f, 1f)); val th = max(y, max(tl * 0.25f, 1f))
        var slow = 0f; var lo = 0f; var mid = 0f
        val out = FloatArray(low.size * 2)
        for (i in low.indices) {
            val l = min(low[i] / tl, 1f).pow(0.8f); val m = min(rest[i] / th, 1f).pow(0.8f)
            slow += (l - slow) * 0.05f
            val hit = (l * 0.45f + (l - slow) * 1.2f).coerceIn(0f, 1f)
            lo = if (hit > lo) lo + (hit - lo) * 0.75f else lo * 0.87f
            mid += (m - mid) * 0.3f
            out[i * 2] = lo; out[i * 2 + 1] = mid
        }
        return out
    }
    private fun wave(low: List<Float>, rest: List<Float>): FloatArray {
        val all = low.size; val n = min(400, all)
        val w = FloatArray(n) { i -> var m = 0f; for (j in i * all / n until (i + 1) * all / n) m = max(m, sqrt(low[j] * low[j] + rest[j] * rest[j])); m }
        val top = max(1f, w.max())
        return FloatArray(n) { (w[it] / top).pow(0.8f) }
    }
}
