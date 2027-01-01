package io.github.dimitrimabom.rlc

import android.content.Context
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import kotlin.math.abs

/** Ce que les gestes commandent. `dx` et `dy` sont des parts de l'écran, `dy` positif vers le haut. */
interface Touched {
    fun free(): Boolean                       // faux : écran verrouillé, télécommande, rien d'ouvert
    fun tap()
    fun twice(side: Int)                      // -1 à gauche, 0 au milieu, 1 à droite
    fun hold(on: Boolean)                     // appui long, puis relâché
    fun slideStart(kind: Int)
    fun slide(kind: Int, d: Float)
    fun slideEnd(kind: Int, cancelled: Boolean)
    fun fill(on: Boolean)                     // pincement
}

/** Les gestes d'un lecteur sur téléphone. Un geste garde sa direction : un doigt qui dévie ne touche pas à l'autre réglage. */
class Touch(private val c: Context, private val to: Touched) : View.OnTouchListener {
    companion object { const val SEEK = 1; const val LIGHT = 2; const val SOUND = 3 }
    private var kind = 0; private var x0 = 0f; private var y0 = 0f
    private var held = false; private var pinched = false; private var edge = false
    private var lastTwice = 0L; private var lastSide = 0
    private var w = 1; private var h = 1
    private fun side(x: Float) = if (x < w * 0.36f) -1 else if (x > w * 0.64f) 1 else 0

    private val taps = GestureDetector(c, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent) = true
        override fun onSingleTapUp(e: MotionEvent): Boolean {      // après un double appui, chaque appui de plus compte encore
            if (to.free() && e.eventTime - lastTwice < 700 && side(e.x) == lastSide && lastSide != 0) { lastTwice = e.eventTime; to.twice(lastSide) }
            return true
        }
        override fun onSingleTapConfirmed(e: MotionEvent): Boolean { if (e.eventTime - lastTwice > 700) to.tap(); return true }
        override fun onDoubleTap(e: MotionEvent): Boolean {
            if (!to.free() || e.eventTime - lastTwice < 700) return true
            lastSide = side(e.x); lastTwice = if (lastSide == 0) 0 else e.eventTime
            to.twice(lastSide)
            return true
        }
        override fun onLongPress(e: MotionEvent) { if (to.free() && kind == 0 && !pinched && !edge) { held = true; to.hold(true) } }
    })
    private val pinch = ScaleGestureDetector(c, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        private var all = 1f
        override fun onScaleBegin(d: ScaleGestureDetector): Boolean { all = 1f; return to.free() && kind == 0 && !held }
        override fun onScale(d: ScaleGestureDetector): Boolean { all *= d.scaleFactor; if (abs(all - 1) > 0.12f) { if (!pinched) to.fill(all > 1); pinched = true }; return true }
    })

    override fun onTouch(v: View, e: MotionEvent): Boolean {
        w = v.width.coerceAtLeast(1); h = v.height.coerceAtLeast(1)
        val d = c.resources.displayMetrics.density
        if (e.actionMasked == MotionEvent.ACTION_DOWN) {
            kind = 0; held = false; pinched = false; x0 = e.x; y0 = e.y
            // les bords appartiennent à Android : retour, notifications, accueil
            edge = e.x < 28 * d || e.x > w - 28 * d || e.y < 28 * d || e.y > h - 28 * d
        }
        pinch.onTouchEvent(e)
        if (e.pointerCount == 1 || e.actionMasked != MotionEvent.ACTION_MOVE) taps.onTouchEvent(e)
        when (e.actionMasked) {
            MotionEvent.ACTION_POINTER_DOWN -> if (kind != 0) { to.slideEnd(kind, true); kind = -1 }
            MotionEvent.ACTION_MOVE -> if (e.pointerCount == 1 && !held && !pinched && !edge && kind >= 0 && to.free()) {
                val (dx, dy) = e.x - x0 to y0 - e.y
                if (kind == 0 && maxOf(abs(dx), abs(dy)) > 14 * d) {
                    kind = if (abs(dx) > abs(dy)) SEEK else if (x0 < w / 2f) LIGHT else SOUND
                    x0 = e.x; y0 = e.y
                    to.slideStart(kind)
                } else if (kind == SEEK) to.slide(SEEK, dx / w) else if (kind > 0) to.slide(kind, dy / (h * 0.75f))
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (held) { held = false; to.hold(false) }
                if (kind > 0) to.slideEnd(kind, e.actionMasked == MotionEvent.ACTION_CANCEL)
                kind = 0
            }
        }
        return true
    }
}
