package io.github.dimitrimabom.rlc

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PixelFormat
import android.net.Uri
import android.os.Binder
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import android.text.TextUtils
import android.transition.ChangeBounds
import android.transition.Fade
import android.transition.TransitionManager
import android.transition.TransitionSet
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout

/** Télé, hors de RLC : la musique en cours dans un coin. Le titre quelques secondes, puis juste la pochette. On ne peut ni la choisir ni la toucher : elle ne gêne pas l'autre appli. */
class Pill(private val m: MainActivity) {
    private val wm = m.applicationContext.getSystemService(Context.WINDOW_SERVICE) as WindowManager
    private var root: FrameLayout? = null
    private lateinit var row: LinearLayout; private lateinit var art: ImageView; private lateinit var name: View; private lateinit var bars: Bars
    private var told = ""; private var until = 0L; private var shown: Bitmap? = null

    fun show(title: String, pic: Bitmap?, ground: Int) {
        if (root == null && !open()) return
        if (title != told) { told = title; until = SystemClock.elapsedRealtime() + 6000; soft(); (name as android.widget.TextView).text = title; size(38); name.visibility = View.VISIBLE }
        else if (name.visibility == View.VISIBLE && SystemClock.elapsedRealtime() > until) { soft(); size(32); name.visibility = View.GONE }
        if (pic !== shown) { shown = pic; art.setImageBitmap(pic); art.background = m.round(ground, 7) }
        if (row.visibility != View.VISIBLE) { soft(); row.visibility = View.VISIBLE }
    }
    fun hide() { val r = root ?: return; root = null; told = ""; shown = null; r.animate().alpha(0f).setDuration(200).withEndAction { runCatching { wm.removeView(r) } } }
    /** RLC se ferme : plus le temps d'un fondu. */
    fun drop() { root?.let { runCatching { wm.removeViewImmediate(it) } }; root = null }

    private fun soft() { root?.let { TransitionManager.beginDelayedTransition(it, TransitionSet().addTransition(ChangeBounds()).addTransition(Fade()).setOrdering(TransitionSet.ORDERING_TOGETHER).setDuration(260)) } }
    private fun size(s: Int) { art.layoutParams = LinearLayout.LayoutParams(m.dp(s), m.dp(s)) }
    private fun open(): Boolean {
        val dp = m::dp
        art = ImageView(m).apply { scaleType = ImageView.ScaleType.CENTER_CROP; clipToOutline = true; background = m.round(DIM, 7) }
        name = m.text("", 15f, Color.WHITE, true).apply { maxLines = 1; ellipsize = TextUtils.TruncateAt.END; maxWidth = dp(260) }
        bars = Bars()
        row = m.across().apply {
            background = m.round(0xE6161616.toInt(), 12); setPadding(dp(7), dp(7), dp(13), dp(7)); visibility = View.INVISIBLE
            addView(art, LinearLayout.LayoutParams(dp(38), dp(38)))
            addView(name, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(11) })
            addView(bars, LinearLayout.LayoutParams(dp(21), dp(15)).apply { marginStart = dp(10) })
        }
        val r = FrameLayout(m).apply { addView(row, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.END or Gravity.TOP)) }
        val kind = if (Build.VERSION.SDK_INT >= 26) WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY else @Suppress("DEPRECATION") WindowManager.LayoutParams.TYPE_PHONE
        val at = WindowManager.LayoutParams(dp(380), dp(60), kind, WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED, PixelFormat.TRANSLUCENT)
            .apply { gravity = Gravity.TOP or Gravity.END; x = dp(32); y = dp(28); title = "RLC" }
        return runCatching { wm.addView(r, at); root = r }.isSuccess
    }

    /** Quatre traits qui bougent avec la musique. */
    private inner class Bars : View(m) {
        private val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ACCENT }; private val heard = FloatArray(2); private val tall = FloatArray(4) { 0.2f }
        override fun onDraw(g: Canvas) {
            val on = m.pulse(heard); val d = resources.displayMetrics.density; val t = SystemClock.uptimeMillis() / 1000.0
            for (i in 0..3) {
                val to = if (on) (0.18f + (if (i % 2 == 0) heard[0] else heard[1]) * (0.6f + 0.35f * Math.sin(t * (5 + i) + i * 1.7).toFloat())).coerceIn(0.15f, 1f) else 0.15f
                tall[i] += (to - tall[i]) * 0.45f
                g.drawRect(i * 6 * d, height * (1 - tall[i]), i * 6 * d + 3 * d, height.toFloat(), p)
            }
            postInvalidateDelayed(60)
        }
    }
}

/** Ce qui joue, pour Sunset Launcher : il affiche sa propre carte sur l'accueil. Réservé aux applis signées comme RLC. */
class Now : ContentProvider() {
    override fun onCreate() = true
    override fun call(method: String, arg: String?, extras: Bundle?): Bundle? {
        val who = Binder.getCallingUid()
        if (who != Process.myUid() && context!!.packageManager.checkSignatures(who, Process.myUid()) != android.content.pm.PackageManager.SIGNATURE_MATCH) throw SecurityException("RLC")
        when (method) {
            "now" -> return state?.let { Bundle(it) } ?: Bundle()
            "shown" -> home = arg == "1"
            "play", "pause", "next", "prev" -> Handler(Looper.getMainLooper()).post { if (state != null) Keep.act?.invoke(method) }
        }
        return Bundle()
    }
    override fun query(u: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?) = null
    override fun getType(u: Uri) = null
    override fun insert(u: Uri, v: ContentValues?) = null
    override fun delete(u: Uri, s: String?, a: Array<out String>?) = 0
    override fun update(u: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0

    companion object {
        val at: Uri = Uri.parse("content://io.github.dimitrimabom.rlc.now")
        /** L'accueil est à l'écran et montre déjà la carte. */
        @Volatile var home = false
        @Volatile private var state: Bundle? = null
        private var was = ""; private var pic: Bitmap? = null; private var small: Bitmap? = null
        fun tell(c: Context, title: String, artist: String, playing: Boolean, art: Bitmap?, ground: Int, pos: Long, len: Long) {
            if (art !== pic) { pic = art; small = art?.let { val k = 228f / maxOf(it.width, it.height, 228); Bitmap.createScaledBitmap(it, (it.width * k).toInt().coerceAtLeast(1), (it.height * k).toInt().coerceAtLeast(1), true) } }
            state = Bundle().apply { putString("title", title); putString("artist", artist); putBoolean("playing", playing); putInt("ground", ground); putLong("at", pos); putLong("stamp", SystemClock.elapsedRealtime()); putLong("len", len); small?.let { putParcelable("art", it) } }
            val s = "$title\n$artist\n$playing\n${System.identityHashCode(art)}"
            if (s != was) { was = s; c.contentResolver.notifyChange(at, null) }
        }
        fun clear(c: Context) { if (state == null) return; state = null; was = ""; pic = null; small = null; c.contentResolver.notifyChange(at, null) }
    }
}
