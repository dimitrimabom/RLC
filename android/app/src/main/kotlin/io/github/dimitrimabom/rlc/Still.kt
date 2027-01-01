package io.github.dimitrimabom.rlc

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.PixelFormat
import android.media.ImageReader
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import org.videolan.libvlc.LibVLC
import org.videolan.libvlc.Media
import org.videolan.libvlc.MediaPlayer
import java.io.File
import java.util.Locale

/** Une image tirée d'une vidéo par VLC, pour les fichiers dont Android ne sait pas faire d'aperçu. */
class Still(private val c: Context) {
    private var vlc: LibVLC? = null
    private val hand by lazy { Handler(HandlerThread("apercu").apply { start() }.looper) }

    /** Bloquant : jamais sur le fil de l'écran. [stop] rend la main si une vidéo veut le disque. */
    @Synchronized fun take(t: Track, side: Int, stop: () -> Boolean): Bitmap? {
        val v = vlc ?: LibVLC(c, arrayListOf("--no-audio", "--no-spu", "--text-renderer=none")).also { vlc = it }
        val w = side; val h = side * 9 / 16
        val room = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 3)
        var best: Bitmap? = null; var seen = 0
        val lock = Any()
        room.setOnImageAvailableListener({ r ->
            runCatching {
                r.acquireLatestImage()?.use { i ->
                    val p = i.planes[0]
                    val b = Bitmap.createBitmap(p.rowStride / p.pixelStride, h, Bitmap.Config.ARGB_8888).apply { copyPixelsFromBuffer(p.buffer) }
                    synchronized(lock) { best = b; seen++ }
                }
            }
        }, hand)
        val player = MediaPlayer(v)
        try {
            player.vlcVout.apply { setVideoSurface(room.surface, null); setWindowSize(w, h); attachViews() }
            val m = Media(v, Uri.fromFile(File(t.path)))
            m.setHWDecoderEnabled(false, false)
            for (o in listOf(":no-audio", ":no-spu", ":no-sub-autodetect-file", ":input-fast-seek", ":avcodec-threads=2", String.format(Locale.ROOT, ":start-time=%.3f", minOf(t.length / 10, 10_000L) / 1000.0))) m.addOption(o)
            player.media = m
            m.release()
            player.play()
            val t0 = SystemClock.elapsedRealtime()
            // une première image noire n'apprend rien : on laisse passer les suivantes un instant
            while (SystemClock.elapsedRealtime() - t0 < 12_000 && !stop() && !synchronized(lock) { seen >= 2 && (seen >= 60 || !black(best!!)) }) Thread.sleep(30)
            if (stop()) return null
            val b = synchronized(lock) { best } ?: return null
            val k = player.currentVideoTrack
            return trim(b, w, h, if (k != null && k.width > 0 && k.height > 0) k.width.toFloat() * (if (k.sarNum > 0 && k.sarDen > 0) k.sarNum.toFloat() / k.sarDen else 1f) / k.height else 0f)
        } catch (e: Exception) { return null } finally { runCatching { player.stop(); player.vlcVout.detachViews(); player.release() }; room.close() }
    }
    private fun black(b: Bitmap): Boolean { for (y in 1..7) for (x in 1..7) { val p = b.getPixel(b.width * x / 8, b.height * y / 8); if (Color.red(p) + Color.green(p) + Color.blue(p) > 60) return false }; return true }
    /** Sans les bandes que VLC ajoute pour remplir. */
    private fun trim(b: Bitmap, w: Int, h: Int, ratio: Float): Bitmap {
        if (ratio <= 0) return Bitmap.createBitmap(b, 0, 0, w, h)
        val iw = minOf(w.toFloat(), h * ratio).toInt().coerceIn(1, w); val ih = minOf(h.toFloat(), w / ratio).toInt().coerceIn(1, h)
        return Bitmap.createBitmap(b, (w - iw) / 2, (h - ih) / 2, iw, ih)
    }
    @Synchronized fun close() { vlc?.release(); vlc = null }
}
