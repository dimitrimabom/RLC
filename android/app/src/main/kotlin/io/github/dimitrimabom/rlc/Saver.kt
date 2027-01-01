package io.github.dimitrimabom.rlc

import android.app.Activity
import android.app.KeyguardManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.text.TextUtils
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowManager
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** L'écran de veille musical : le téléphone s'éteint pendant une musique, sa pochette prend tout l'écran, par-dessus le verrouillage. */
class Saver : Activity() {
    private val ui = Handler(Looper.getMainLooper())
    private lateinit var root: FrameLayout; private lateinit var covers: FrameLayout
    private lateinit var hour: TextView; private lateinit var day: TextView; private lateinit var title: TextView; private lateinit var artist: TextView
    private lateinit var top: LinearLayout; private lateinit var keys: LinearLayout; private lateinit var play: ImageView
    private var look: Look? = null; private var next: Look? = null; private var since = 0L
    private var quiet = 0L; private var playing = true
    /** Dans une poche ou posé face contre table, l'écran s'éteint et ne réagit plus. */
    private val near by lazy { (getSystemService(Context.POWER_SERVICE) as PowerManager).run { if (isWakeLockLevelSupported(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK)) newWakeLock(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK, "rlc:veille").apply { setReferenceCounted(false) } else null } }
    private val opened = object : BroadcastReceiver() { override fun onReceive(c: Context?, i: Intent?) = finish() }

    override fun onCreate(b: Bundle?) {
        super.onCreate(b)
        val m = MainActivity.live ?: return finish()
        up = true
        if (Build.VERSION.SDK_INT >= 27) { setShowWhenLocked(true); setTurnScreenOn(true) } else @Suppress("DEPRECATION") window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (Build.VERSION.SDK_INT >= 28) window.attributes = window.attributes.apply { layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES }
        fun dp(v: Number) = m.dp(v)
        fun text(size: Float, color: Int, bold: Boolean) = TextView(this).apply { textSize = size; setTextColor(color); typeface = m.font(bold); gravity = Gravity.CENTER; maxLines = 1; ellipsize = TextUtils.TruncateAt.END }
        root = FrameLayout(this).apply { setBackgroundColor(Color.BLACK) }
        covers = FrameLayout(this).also { root.addView(it, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT)) }
        val pale = 0xA8FFFFFF.toInt()
        hour = text(64f, Color.WHITE, true).apply { includeFontPadding = false }; day = text(16f, pale, false)
        top = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; addView(hour); addView(day, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(10) }) }
        root.addView(top, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.TOP).apply { topMargin = dp(84) })
        title = text(23f, Color.WHITE, true); artist = text(15f, pale, false)
        val low = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; gravity = Gravity.CENTER_HORIZONTAL; addView(title); addView(artist, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(5) }) }
        play = m.key(R.drawable.ic_pause, true, 28, 10) { act(if (playing) "pause" else "play") }
        keys = LinearLayout(this).apply {
            gravity = Gravity.CENTER; visibility = View.INVISIBLE
            addView(m.flat(R.drawable.ic_previous, size = 28) { act("prev") }.apply { setColorFilter(Color.WHITE) }, LinearLayout.LayoutParams(dp(56), dp(48)))
            addView(play, LinearLayout.LayoutParams(dp(84), dp(54)).apply { setMargins(dp(22), 0, dp(22), 0) })
            addView(m.flat(R.drawable.ic_next, size = 28) { act("next") }.apply { setColorFilter(Color.WHITE) }, LinearLayout.LayoutParams(dp(56), dp(48)))
        }
        low.addView(keys, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(22) })
        // sous la pochette, qui est au milieu et presque aussi large que l'écran
        root.addView(low, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER_VERTICAL).apply { setMargins(dp(24), 0, dp(24), 0) })
        low.addOnLayoutChangeListener { v, _, _, _, _, _, _, _, _ -> v.translationY = root.width * 0.44f + dp(44) + v.height / 2f }
        root.addView(text(13f, 0x7AFFFFFF, false).apply { text = "Glisse vers le haut pour déverrouiller" }, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM).apply { bottomMargin = dp(28) })
        val hand = GestureDetector(this, object : GestureDetector.SimpleOnGestureListener() {
            override fun onDown(e: MotionEvent) = true
            override fun onSingleTapUp(e: MotionEvent): Boolean { if (keys.visibility == View.VISIBLE) keys(false) else keys(true); return true }
            override fun onFling(a: MotionEvent?, e: MotionEvent, x: Float, y: Float): Boolean { if (a != null && a.y - e.y > dp(80) && Math.abs(y) > Math.abs(x)) leave(); return true }
        })
        root.setOnTouchListener { _, e -> hand.onTouchEvent(e); true }
        setContentView(root)
        if (Build.VERSION.SDK_INT >= 30) window.insetsController?.let { it.systemBarsBehavior = android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE; it.hide(WindowInsets.Type.systemBars()) }
        else @Suppress("DEPRECATION") root.setSystemUiVisibility(View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY)
        registerReceiver(opened, IntentFilter(Intent.ACTION_USER_PRESENT))
        beat.run()
        root.alpha = 0f; root.animate().alpha(1f).setDuration(600)
    }
    override fun onStart() { super.onStart(); runCatching { near?.acquire() } }
    override fun onStop() { super.onStop(); runCatching { near?.release() } }
    override fun onDestroy() { super.onDestroy(); up = false; ui.removeCallbacksAndMessages(null); runCatching { unregisterReceiver(opened) } }
    @Deprecated("Deprecated in Java") override fun onBackPressed() = leave()

    /** Vers le déverrouillage habituel d'Android ; rien à déverrouiller, on s'efface. */
    private fun leave() {
        val k = getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        if (Build.VERSION.SDK_INT >= 26 && k.isKeyguardLocked) k.requestDismissKeyguard(this, object : KeyguardManager.KeyguardDismissCallback() { override fun onDismissSucceeded() = finish() }) else finish()
    }
    private fun act(k: String) { keys(true); Keep.act?.invoke(k); ui.postDelayed(::refresh, 80) }
    private val hush = Runnable { keys(false) }
    private fun keys(on: Boolean) {
        ui.removeCallbacks(hush); if (on) ui.postDelayed(hush, 5000)
        if (on) { keys.visibility = View.VISIBLE; keys.animate().alpha(1f).setDuration(200).withEndAction(null) } else keys.animate().alpha(0f).setDuration(200).withEndAction { keys.visibility = View.INVISIBLE }
    }

    private val beat = object : Runnable { override fun run() { refresh(); if (!isFinishing) ui.postDelayed(this, 250) } }
    private fun refresh() {
        val m = MainActivity.live; val t = m?.tune()
        if (m == null || t == null) return finish()
        val now = SystemClock.elapsedRealtime()
        if (m.playing != playing) { playing = m.playing; with(m) { play.pic(if (playing) R.drawable.ic_pause else R.drawable.ic_play, 28) }; covers.getChildAt(covers.childCount - 1)?.invalidate() }
        if (playing || m.waiting) quiet = now else if (now - quiet > 30_000) return finish()      // en pause : l'écran verrouillé normal revient
        val d = Date()
        val h = android.text.format.DateFormat.getTimeFormat(this).format(d)
        if (hour.text.toString() != h) {
            hour.text = h; day.text = SimpleDateFormat("EEEE d MMMM", Locale.FRENCH).format(d)
            top.translationX = ((d.minutes % 5) - 2) * 3f; top.translationY = ((d.minutes % 3) - 1) * 4f      // l'heure bouge un peu : rien ne marque l'écran
        }
        if (title.text.toString() != t.title) { for ((v, s) in listOf(title to t.title, artist to t.artist)) { if (v.text.isEmpty()) v.text = s else v.animate().alpha(0f).setDuration(250).withEndAction { v.text = s; v.animate().alpha(1f).setDuration(350) } }; if (title.text.isEmpty()) title.text = t.title }
        // la pochette arrive un instant après le titre : on attend la bonne, puis elle remplace l'autre en fondu
        val l = m.look
        if (l !== next) { next = l; since = now }
        if (l !== look && (l.art != null || l.rings[0] != null) && (look == null && l.art != null || now - since > 500)) {
            look = l
            val c = Cover(this).apply { alone = true; wide = 1.07f; this.look = l; pulse = m::pulse }
            covers.addView(c, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
            if (covers.childCount > 1) { c.alpha = 0f; c.animate().alpha(1f).setDuration(700).setInterpolator(DecelerateInterpolator()).withEndAction { while (covers.childCount > 1 && covers.getChildAt(0) !== c) covers.removeViewAt(0) } }
        }
    }

    companion object {
        var up = false; private set
        /** Le téléphone vient de s'éteindre. Un deuxième appui sur le bouton d'allumage l'éteint pour de bon. */
        fun show(c: Context) { if (!up) runCatching { c.startActivity(Intent(c, Saver::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)) } }
        /** Hors de RLC, Android ne laisse une appli s'afficher seule que si la personne l'a accepté. */
        fun allowed(c: Context) = android.provider.Settings.canDrawOverlays(c)
        fun ask(a: Activity) = listOf(android.net.Uri.parse("package:" + a.packageName), null).any { u -> runCatching { a.startActivity(Intent(android.provider.Settings.ACTION_MANAGE_OVERLAY_PERMISSION, u)) }.isSuccess }
    }
}
