package io.github.dimitrimabom.rlc

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.view.View

/** Un interrupteur. Il ne se touche pas lui-même : toute la ligne répond. */
@SuppressLint("ViewConstructor")
class Toggle(c: Context, private val on: Boolean, private val k: Float) : View(c) {
    private val p = Paint(Paint.ANTI_ALIAS_FLAG)
    override fun onDraw(g: Canvas) {
        val d = resources.displayMetrics.density * k; val h = height.toFloat(); val r = h / 2
        p.color = if (on) ACCENT else OFF; g.drawRoundRect(0f, 0f, width.toFloat(), h, r, r, p)
        p.color = if (on) INK else 0xFFF2F2F2.toInt(); g.drawCircle(if (on) width - r else r, r, 7 * d, p)
    }
}
/** Une couleur de thème : le trait clair dit laquelle est prise, le trait du thème laquelle est visée. */
@SuppressLint("ViewConstructor")
class Swatch(c: Context, private val hue: Int, private val on: Boolean) : View(c) {
    private val p = Paint(Paint.ANTI_ALIAS_FLAG); private val at = RectF()
    init { isFocusable = true; isClickable = true; if (android.os.Build.VERSION.SDK_INT >= 26) defaultFocusHighlightEnabled = false; setOnFocusChangeListener { _, _ -> invalidate() } }
    override fun onDraw(g: Canvas) {
        val d = resources.displayMetrics.density; val s = minOf(width - 8 * d, height - 8 * d, 25 * d) / 2
        at.set(width / 2f - s, height / 2f - s, width / 2f + s, height / 2f + s)
        p.style = Paint.Style.FILL; p.color = hue; g.drawRoundRect(at, 4 * d, 4 * d, p)
        if (!on && !isFocused) return
        at.inset(-2.6f * d, -2.6f * d); p.style = Paint.Style.STROKE; p.strokeWidth = (if (isFocused) 2.5f else 1.5f) * d; p.color = if (isFocused) TINT else TITLE; g.drawRoundRect(at, 6 * d, 6 * d, p)
    }
}
/** La barre du téléchargement. */
class Gauge(c: Context) : View(c) {
    var value = 0f; set(v) { field = v; invalidate() }
    private val p = Paint(Paint.ANTI_ALIAS_FLAG)
    override fun onDraw(g: Canvas) { val r = height / 2f; p.color = HOLLOW; g.drawRoundRect(0f, 0f, width.toFloat(), height.toFloat(), r, r, p); p.color = ACCENT; g.drawRoundRect(0f, 0f, maxOf(height.toFloat(), width * value.coerceIn(0f, 1f)), height.toFloat(), r, r, p) }
}
/** La flèche du saut, avec le nombre de secondes choisi. */
class Leap(private val arrow: Drawable, private val n: String, f: Typeface) : Drawable() {
    private val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = f; textAlign = Paint.Align.CENTER; color = -1 }
    override fun draw(g: Canvas) { val k = bounds.width() / 24f; arrow.bounds = bounds; arrow.draw(g); p.textSize = 10.4f * k; g.drawText(n, bounds.left + 12.6f * k, bounds.top + 19.2f * k, p) }
    override fun getIntrinsicWidth() = arrow.intrinsicWidth
    override fun getIntrinsicHeight() = arrow.intrinsicHeight
    override fun setAlpha(a: Int) { arrow.alpha = a; p.alpha = a }
    override fun setColorFilter(f: ColorFilter?) { arrow.colorFilter = f; p.colorFilter = f }
    @Deprecated("Deprecated in Java") override fun getOpacity() = android.graphics.PixelFormat.TRANSLUCENT
}
