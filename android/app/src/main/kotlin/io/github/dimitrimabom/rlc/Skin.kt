package io.github.dimitrimabom.rlc

import android.content.Context
import android.content.res.Configuration
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import kotlin.math.pow

/** Les couleurs de RLC : sombre ou clair, et la couleur choisie. La lecture garde toujours son fond noir. */
object Skin {
    val HUES = intArrayOf(0x38BDF8, 0xD37918, 0xE15032, 0xC49E23, 0x19A234, 0x18AAD3, 0x185DD3, 0x8E42FF, 0xF052B3, 0xAFAFAF)
    private var clear = false
    var accent = solid(HUES[0]); private set
    private var ink = solid(0x0B78AD); private var pale = solid(0xC3E7FA); private var deep = solid(0x12445C)
    val light get() = clear && MainActivity.live?.shelved() != false

    private fun solid(c: Int) = c or 0xFF000000.toInt()
    private fun each(c: Int, f: (Int) -> Int) = solid((f(c shr 16 and 255) shl 16) or (f(c shr 8 and 255) shl 8) or f(c and 255))
    fun read(c: Context) {
        val p = c.getSharedPreferences("library", Context.MODE_PRIVATE)
        clear = when (p.getInt("theme", 1)) { 0 -> c.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_NO; 2 -> true; else -> false }
        val h = HUES.getOrElse(p.getInt("hue", 0)) { HUES[0] }
        accent = solid(h); deep = if (h == HUES[0]) solid(0x12445C) else each(h) { (it * 0.37f).toInt() }; pale = each(h) { (255 - (255 - it) * 0.3f).toInt() }
        // la couleur, foncée jusqu'à se lire sur du blanc
        fun lum(k: Float) = listOf(16 to 0.2126f, 8 to 0.7152f, 0 to 0.0722f).map { (n, w) -> ((h shr n and 255) * k / 255).pow(2.2f) * w }.sum()
        var k = 1f; while (lum(k) > 0.16f) k -= 0.02f
        ink = if (h == HUES[0]) solid(0x0B78AD) else each(h) { (it * k).toInt() }
    }
    fun tint() = if (light) ink else accent
    fun dim() = if (light) pale else deep
    /** Une icône à deux couleurs : son gris et son bleu deviennent ceux du thème. */
    fun duo(g: Int = GREY): ColorMatrixColorFilter {
        val t = TINT; val m = FloatArray(20)
        for ((r, n) in listOf(16, 8, 0).withIndex()) { val a = (g shr n and 255).toFloat(); val k = ((t shr n and 255) - a) / 192f; m[r * 5] = -k; m[r * 5 + 2] = k; m[r * 5 + 4] = a }
        m[18] = 1f
        return ColorMatrixColorFilter(ColorMatrix(m))
    }
}
private fun two(dark: Long, light: Long) = (if (Skin.light) light else dark).toInt()

/** La couleur du thème, en aplat. */
val ACCENT get() = Skin.accent
/** La même, lisible en texte, en icône ou en trait sur le fond du moment. */
val TINT get() = Skin.tint()
val DIM get() = Skin.dim()
val TEXT get() = two(0xFFFFFFFF, 0xFF0D1114)
val GROUND get() = two(0xFF0E0E0E, 0xFFEEF0F2)
val BAR get() = two(0xFF1B1B1B, 0xFFFFFFFF)
val CARD get() = two(0xFF262626, 0xFFFFFFFF)
val RAIL get() = two(0xFF151515, 0xFFFFFFFF)
val LIFT get() = two(0xFF2C2C2C, 0xFFD9DFE4)
val PICK get() = two(0xFF232323, 0xFFDFE4E8)
val PLAIN get() = two(0xFF333333, 0xFFDFE4E8)
val HOLLOW get() = two(0xFF050505, 0xFFC9D0D6)
val OFF get() = two(0xFF404040, 0xFFAAB3BA)
val SOFT get() = two(0xFFA9A9A9, 0xFF545C63)
val GREY get() = two(0xFF8F8F8F, 0xFF626A71)
val FAINT get() = two(0xFF848484, 0xFF5D656C)
val TITLE get() = two(0xFFD5D5D5, 0xFF22272B)
val EDGE get() = two(0xFF3A3A3A, 0xFFC8CFD5)
const val INK = 0xFF151515.toInt()
