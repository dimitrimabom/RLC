package io.github.dimitrimabom.rlc

import java.nio.ByteBuffer
import java.nio.channels.FileChannel

/**
 * Un fichier .ts n'a pas de table des images : posé au hasard, l'écran reste vide jusqu'à la prochaine image complète.
 * On cherche donc nous-mêmes la plus proche. Même travail que `app/src/ts.rs`, côté PC.
 */
class Ts private constructor(private val f: FileChannel, private val unit: Int, private val off: Int) {
    private val size = f.size()
    private var first = 0L
    /** Un morceau du fichier : la première heure qu'on y lit, et l'heure de chaque image complète. */
    private class Bit(val clock: Long?, val keys: List<Long>)

    private fun read(at: Long, n: Int): ByteArray {
        val b = ByteBuffer.allocate(n / unit * unit); var p = at / unit * unit      // sans déplacer la lecture de VLC, qui partage ce fichier
        while (b.hasRemaining()) { val k = f.read(b, p); if (k <= 0) break; p += k }
        return b.array().copyOf(b.position())
    }
    private fun scan(b: ByteArray): Bit {
        fun u(i: Int) = b[i].toInt() and 0xff
        var clock: Long? = null; var now: Long? = null; var early = 0; val keys = ArrayList<Long>()
        var s = off
        while (s + 188 <= b.size) {
            val p = s; s += unit
            if (u(p) != 0x47) continue
            val extra = u(p + 3) and 0x20 != 0
            val long = if (extra) u(p + 4) + 1 else 0
            val flags = if (extra && u(p + 4) > 0) u(p + 5) else 0
            if (flags and 0x10 != 0 && long >= 8) {
                val raw = (u(p + 6).toLong() shl 25 or (u(p + 7).toLong() shl 17) or (u(p + 8).toLong() shl 9) or (u(p + 9).toLong() shl 1) or (u(p + 10).toLong() shr 7)) / 90
                val c = Math.floorMod(raw - first, TURN)
                repeat(early) { keys += c }; early = 0
                now = c; if (clock == null) clock = c
            }
            val q = p + 4 + long; val end = p + 188
            if (u(p + 1) and 0x40 == 0 || u(p + 3) and 0x10 == 0 || q + 9 > end || u(q) != 0 || u(q + 1) != 0 || u(q + 2) != 1 || u(q + 3) and 0xf0 != 0xe0) continue
            // le début d'une image complète : annoncé par le fichier, ou reconnu à ses réglages (H.264, H.265, MPEG-2)
            var key = flags and 0x40 != 0
            var i = q + 9 + u(q + 8)
            while (!key && i + 5 <= end) { if (u(i) == 0 && u(i + 1) == 0 && u(i + 2) == 1) { val k = u(i + 3); key = k and 0x9f == 7 || k == 0xb3 || (k == 0x40 || k == 0x42) && u(i + 4) == 1 }; i++ }
            if (key) now?.let { keys += it } ?: early++
        }
        return Bit(clock, keys)
    }
    private fun clock(at: Long) = scan(read(at, STEP / 2)).clock
    private fun keys(at: Long) = scan(read(at, STEP)).keys

    /** Où se poser vraiment pour aller à [to]. [from] : où l'on est, pour qu'avancer avance toujours ; -1 si rien ne joue. */
    fun land(from: Long, to: Long): Long {
        if (to <= 0) return to
        var lo = 0L; var hi = size
        while (hi - lo > STEP / 2) { val mid = lo + (hi - lo) / 2; val c = clock(mid); if (c != null && c <= to) lo = mid else hi = mid }
        var before: Long? = null; var after: Long? = null
        for (i in 0 until 24) {
            for (c in keys(lo + i * STEP)) if (c <= to) before = c else if (after == null) after = c
            if (after != null || lo + (i + 1L) * STEP >= size) break
        }
        var at = lo; var n = 0
        while (before == null && at > 0 && n++ < 24) { at = (at - STEP).coerceAtLeast(0); before = keys(at).lastOrNull { it <= to } }
        val b = before ?: return to
        return if (from >= 0 && to > from && b <= from + 1000) after ?: to else b
    }
    companion object {
        private const val STEP = 1 shl 20
        private const val TURN = (1L shl 33) / 90      // l'horloge du fichier repart de zéro toutes les 26 heures
        /** Rien si ce n'est pas un .ts : on le reconnaît à son contenu, un fichier prêté n'a pas toujours de nom. */
        fun of(f: FileChannel): Ts? = runCatching {
            val b = ByteBuffer.allocate(192 * 4); while (b.hasRemaining()) if (f.read(b, b.position().toLong()) <= 0) return null
            val a = b.array(); val sync = 0x47.toByte()
            val t = if ((0..3).all { a[it * 188] == sync }) Ts(f, 188, 0) else if ((0..3).all { a[it * 192 + 4] == sync }) Ts(f, 192, 4) else return null
            t.apply { first = clock(0) ?: return null }
        }.getOrNull()
    }
}
