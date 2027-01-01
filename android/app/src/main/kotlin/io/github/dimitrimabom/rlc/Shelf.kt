package io.github.dimitrimabom.rlc

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.drawable.ColorDrawable
import android.os.StatFs
import android.text.Editable
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.InputMethodManager
import android.widget.AdapterView
import android.widget.BaseAdapter
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.GridView
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.util.Locale


/** La bibliothèque : ce que l'appareil contient, sans PC. Une colonne d'icônes sur une télé, des onglets sur un téléphone. */
@SuppressLint("ViewConstructor", "SetTextI18n")
class Shelf(private val a: MainActivity) {
    private val lib get() = a.lib
    private val tv = a.tv
    val view = FrameLayout(a).apply { setBackgroundColor(GROUND); isClickable = true; isFocusable = false }
    private val body = FrameLayout(a)
    private val rail = LinearLayout(a)
    private val tabs = ArrayList<ImageView>(); private val names = ArrayList<TextView>()
    private var mini: LinearLayout? = null
    private var top = a.dp(12); private var low = a.dp(14)

    private var tab = 0
    private val pages = ArrayDeque<() -> Unit>()      // ce qui est ouvert par-dessus l'onglet
    private var grid: GridView? = null
    private var asked = false

    private val icons = listOf(R.drawable.ic_nav_home to R.drawable.ic_nav_home_on, R.drawable.ic_nav_videos to R.drawable.ic_nav_videos_on, R.drawable.ic_nav_songs to R.drawable.ic_nav_songs_on, R.drawable.ic_nav_folder to R.drawable.ic_nav_folder_on, R.drawable.ic_nav_search to R.drawable.ic_nav_search_on, R.drawable.ic_nav_settings to R.drawable.ic_nav_settings_on)
    private val titles = listOf("Accueil", "Vidéos", "Musique", "Parcourir", "Recherche", "Réglages")
    private val shown = if (tv) (0..5).toList() else listOf(0, 1, 2, 3, 5)      // téléphone : la recherche est la loupe en haut

    private fun dp(v: Number) = a.dp(v)
    private fun text(t: String, size: Float, color: Int = TEXT, bold: Boolean = false) = a.text(t, size, color, bold)
    private fun TextView.one() = with(a) { one() }
    private fun box(gap: Int) = LinearLayout(a).apply { orientation = LinearLayout.VERTICAL; gap(gap) }
    private fun LinearLayout.gap(g: Int) = apply { dividerDrawable = android.graphics.drawable.GradientDrawable().apply { setSize(dp(g), dp(g)); setColor(0) }; showDividers = LinearLayout.SHOW_DIVIDER_MIDDLE }
    private fun wide(h: Int = WRAP_CONTENT) = LinearLayout.LayoutParams(MATCH_PARENT, h)
    private fun rest() = LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f)
    private fun image(id: Int, color: Int? = GREY) = ImageView(a).apply { setImageResource(id); color?.let { setColorFilter(it) } }
    private fun square(s: Number) = LinearLayout.LayoutParams(dp(s), dp(s))

    init {
        view.addView(body, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        if (tv) {
            rail.apply { orientation = LinearLayout.VERTICAL; gravity = Gravity.CENTER_HORIZONTAL; setBackgroundColor(RAIL); setPadding(0, dp(27), 0, dp(27)); gap(9); clipChildren = false; clipToPadding = false }
            rail.addView(ImageView(a).apply { setImageResource(R.drawable.mark); setColorFilter(TINT) }, square(27))
            rail.addView(View(a), LinearLayout.LayoutParams(1, dp(17)))
            for (i in shown) rail.addView(ImageView(a).apply { scaleType = ImageView.ScaleType.CENTER; contentDescription = titles[i]; isFocusable = true; isClickable = true; a.lit(this, 0, 6); setOnClickListener { go(i) }; tabs += this }, square(36))
            view.addView(rail, FrameLayout.LayoutParams(dp(68), MATCH_PARENT))
            (body.layoutParams as FrameLayout.LayoutParams).leftMargin = dp(68)
        } else {
            val foot = LinearLayout(a).apply { orientation = LinearLayout.VERTICAL }
            mini = a.across().apply { background = a.round(PICK, 10); clipToOutline = true; visibility = View.GONE; setOnClickListener { a.unfold() } }
            foot.addView(mini, wide().apply { setMargins(dp(8), 0, dp(8), dp(8)) })
            rail.apply { setBackgroundColor(BAR); setPadding(dp(8), dp(6), dp(8), low) }
            for (i in shown) {
                val c = LinearLayout(a).apply { orientation = LinearLayout.VERTICAL; gravity = Gravity.CENTER; setPadding(0, dp(4), 0, 0); setOnClickListener { go(i) } }
                c.addView(ImageView(a).also { tabs += it }, square(24)); c.addView(text(titles[i], 13f, SOFT).one().also { names += it }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(4) })
                rail.addView(c, rest())
            }
            foot.addView(rail, wide())
            view.addView(foot, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM))
            @Suppress("DEPRECATION") view.setOnApplyWindowInsetsListener { _, i ->
                val t = maxOf(dp(12), i.systemWindowInsetTop + dp(8)); val l = maxOf(dp(14), i.systemWindowInsetBottom)
                if (t != top && i.systemWindowInsetTop > 0 || l != low) { top = t; low = l; rail.setPadding(dp(8), dp(6), dp(8), low); body.getChildAt(0)?.setPadding(dp(20), top, dp(20), 0) }
                i
            }
            view.addOnLayoutChangeListener { _, l, _, r, _, ol, _, or, _ -> if (r - l != or - ol && or != ol) view.post { refresh() } }      // téléphone tourné : autant de colonnes qu'il en tient
        }
    }

    // ---- aller d'une page à l'autre

    private fun go(i: Int) { tab = i; last = ""; if (!tv) set = -1 else if (set == 7) set = 6; pages.clear(); place = 0; settle(); high = 0; across.clear(); chosen = null; way = 0; build() }
    private fun push(p: () -> Unit) { places.addLast(grid?.selectedItemPosition?.coerceAtLeast(grid?.firstVisiblePosition ?: 0) ?: 0); pages.addLast(p); place = 0; way = 1; build() }
    private val places = ArrayDeque<Int>(); private var place = 0
    /** Retour : d'abord la page, puis l'accueil ; faux quand il n'y a plus rien derrière. */
    fun back(): Boolean {
        if (tv && tab == 5 && set == 7 && pages.isEmpty()) { set = 6; last = "deep"; build(); return true }
        if (pages.isNotEmpty()) { pages.removeLast(); if (!tv && pages.isEmpty()) set = -1; place = places.removeLastOrNull() ?: 0; way = -1; build(); return true }
        if (tab != 0) { go(0); return true }
        return false
    }
    fun refresh() { if (view.visibility != View.VISIBLE) return; place = grid?.selectedItemPosition?.takeIf { it >= 0 } ?: grid?.firstVisiblePosition ?: 0; build() }
    /** Juste avant d'ouvrir le lecteur : où on en était. */
    fun leave() { place = grid?.let { it.selectedItemPosition.takeIf { p -> p >= 0 } ?: it.firstVisiblePosition } ?: 0 }
    fun again() { build() }
    /** Un réglage ou la mise à jour a changé ailleurs. */
    fun stale() { if (view.visibility == View.VISIBLE && tab == 5 && (tv || pages.isNotEmpty())) build() }
    fun restore(o: Shelf) { tab = o.tab; set = o.set; last = o.last; if (!tv && tab == 5 && set >= 0) pages.addLast(opened(set)); if (view.visibility == View.VISIBLE) build() }
    /** Télé : tant que personne n'a touché à la télécommande, le choix reste sur la première carte, même si des bandes arrivent après. */
    var moved = false
    /** On revient dans RLC : l'accueil repart de ce qu'on regardait en dernier. */
    fun enter() { if (!tv || tab != 0 || pages.isNotEmpty() || view.visibility != View.VISIBLE) return; moved = false; build() }
    fun focus() { if (tv) (grid ?: first)?.requestFocus() }

    /** Télé : à gauche de la page, on arrive toujours sur l'onglet ouvert ; à droite des onglets, au début de la page. */
    fun steer(k: Int): Boolean {
        val f = view.findFocus() ?: return if (tv) { focus(); true } else false
        if (!tv) return false
        val inside = f.parent === rail
        if (k == android.view.KeyEvent.KEYCODE_DPAD_RIGHT && inside) { focus(); return true }
        val way = when (k) { android.view.KeyEvent.KEYCODE_DPAD_LEFT -> View.FOCUS_LEFT; android.view.KeyEvent.KEYCODE_DPAD_UP -> View.FOCUS_UP; android.view.KeyEvent.KEYCODE_DPAD_DOWN -> View.FOCUS_DOWN; else -> return false }
        if (inside || f.focusSearch(way)?.parent !== rail) return false
        // en bas de la page, « bas » ne doit pas partir vers les onglets
        if (way == View.FOCUS_LEFT) tabs[shown.indexOf(tab)].requestFocus()
        return true
    }

    private var first: View? = null; private var air = 30
    /** Garde une marge autour de ce qui est choisi : le trait et le début de la suite restent visibles. */
    private inner class Across : HorizontalScrollView(a) {
        init { isHorizontalScrollBarEnabled = false; isFocusable = false }
        override fun computeScrollDeltaToGetChildRectOnScreen(r: android.graphics.Rect): Int { if (tv) r.inset(-dp(40), 0); return super.computeScrollDeltaToGetChildRectOnScreen(r) }
    }
    private inner class Down : ScrollView(a) {
        init { isVerticalScrollBarEnabled = false; isFocusable = false }
        override fun computeScrollDeltaToGetChildRectOnScreen(r: android.graphics.Rect): Int { if (tv) r.inset(0, -dp(air)); return super.computeScrollDeltaToGetChildRectOnScreen(r) }
    }
    private var way: Int? = null      // d'où arrive la page : la droite en entrant, la gauche en revenant ; rien si elle se remet seulement à jour
    private fun build() {
        settle(); air = 30
        body.removeAllViews(); grid = null; first = null
        shown.forEachIndexed { k, i -> val on = i == tab; tabs[k].setImageDrawable(Sized(a.getDrawable(if (on) icons[i].second else icons[i].first)!!, dp(if (tv) 19 else 24))); tabs[k].colorFilter = Skin.duo(); if (tv) a.lit(tabs[k], if (on) PICK else 0, 6) else names[k].setTextColor(if (on) TINT else SOFT) }
        val page = pages.lastOrNull()
        if (!lib.allowed() && !asked && tab != 5) welcome() else if (page != null) page() else when (tab) { 0 -> home(); 1 -> videos(); 2 -> songs(); 3 -> places(); 4 -> search(); else -> settings() }
        (body.getChildAt(0) as? LinearLayout)?.let { p -> for (i in 0 until p.childCount) free(p.getChildAt(i)) }
        tick(); grid?.setSelection(place)
        way?.let { w -> body.getChildAt(0)?.run { alpha = 0f; translationX = dp(if (tv) 24 else 48).toFloat() * w; animate().alpha(1f).translationX(0f).setDuration(220).setInterpolator(android.view.animation.DecelerateInterpolator(1.6f)) } }
        way = null
        if (tv) view.post { if (view.visibility == View.VISIBLE && a.media0()) focus() }
    }
    /** Le trait du choix déborde des boutons : rien ne le coupe, sauf le bord de ce qui défile. */
    private fun free(v: View) { if (v !is ViewGroup || v is GridView) return; v.clipToPadding = false; if (v !is ScrollView) v.clipChildren = false; for (i in 0 until v.childCount) free(v.getChildAt(i)) }
    private fun airy(v: View) = v.apply { val m = dp(7); setPadding(m, m, m, m); (layoutParams as LinearLayout.LayoutParams).setMargins(-m, -m, -m, -m) }
    /** Une page : son titre, ce qu'on peut faire à droite, puis son contenu. */
    private fun page(title: String, vararg right: View, back: Boolean = false): LinearLayout {
        val p = box(16).apply { clipToPadding = false }
        if (tv) p.setPadding(dp(30), dp(27), dp(48), 0) else p.setPadding(dp(20), top, dp(20), 0)
        val head = a.across().apply { minimumHeight = dp(if (tv) 26 else 44) }
        if (back && !tv) head.addView(a.flat(R.drawable.ic_arrow_left) { back() }, square(44).apply { marginStart = -dp(12) })
        head.addView(text(title, if (tv) 20f else if (back) 21f else 25f, bold = true).one(), rest())
        for (v in right) head.addView(v)
        p.addView(head, wide()); head.minimumHeight += dp(14); airy(head)
        body.addView(p, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        return p
    }
    /** Le contenu défile sous les onglets et le petit lecteur. */
    private fun scroll(p: LinearLayout, gap: Int = 16): LinearLayout {
        val c = box(gap).apply { setPadding(dp(8), dp(4), if (tv) dp(48) else dp(8), if (tv) dp(30) else foot()) }
        p.addView(Down().apply { addView(c) }, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { setMargins(-dp(8), -dp(4), if (tv) -dp(48) else -dp(8), 0) })
        return c
    }
    private fun foot() = dp(76 + 80) + low
    private fun head(t: String) = text(t, if (tv) 17f else 19f, TITLE, true)
    private fun tool(icon: Int, name: String, act: () -> Unit): View = if (!tv) a.flat(icon, size = 24) { act() }.apply { setColorFilter(GREY); contentDescription = name; layoutParams = square(44) } else a.across().apply {
        isFocusable = true; isClickable = true; setPadding(dp(8), dp(5), dp(8), dp(5)); a.lit(this, 0, 5); setOnClickListener { act() }
        addView(image(icon, if (icon == R.drawable.ic_shuffle_right) TINT else SOFT), square(16)); addView(text(name, 12f, SOFT), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(7) })
    }
    private fun loupe() = if (tv) arrayOf() else arrayOf(tool(R.drawable.ic_search, "Rechercher") { push { search() } })
    private fun chips(l: List<String>, at: Int, pick: (Int) -> Unit) = HorizontalScrollView(a).apply {
        isHorizontalScrollBarEnabled = false; isFocusable = false; clipChildren = false; clipToPadding = false
        val r = LinearLayout(a).gap(8); r.clipChildren = false; r.clipToPadding = false
        l.forEachIndexed { i, t -> r.addView(text(t, if (tv) 12f else 14f, if (i == at) TINT else SOFT).apply { setPadding(dp(if (tv) 12 else 14), dp(if (tv) 6 else 9), dp(if (tv) 12 else 14), dp(if (tv) 6 else 9)); isFocusable = true; isClickable = true; a.lit(this, if (i == at) DIM else BAR, if (tv) 5 else 8); setOnClickListener { place = 0; pick(i); way = 0; build() } }) }
        addView(r)
    }
    private fun nothing(p: LinearLayout, t: String) = p.addView(text(t, if (tv) 14f else 16f, SOFT).apply { setLineSpacing(0f, 1.4f) })

    // ---- les cartes et les lignes

    /** Une image aux coins ronds, son trait de choix autour, et l'avancée de la vidéo dessous. */
    private inner class Frame(private val ratio: Float, private val r: Float) : FrameLayout(a) {
        val pic = ImageView(a).apply { background = a.round(PICK, r); clipToOutline = true; scaleType = ImageView.ScaleType.CENTER_CROP }
        var on = false; set(v) { if (field != v) { field = v; invalidate() } }
        var part = -1f
        private val p = Paint(Paint.ANTI_ALIAS_FLAG); private val at = RectF(); private val d = resources.displayMetrics.density
        init { addView(pic, LayoutParams(MATCH_PARENT, MATCH_PARENT)); clipChildren = false; clipToPadding = false; setWillNotDraw(false) }
        override fun onMeasure(w: Int, h: Int) = super.onMeasure(w, MeasureSpec.makeMeasureSpec((MeasureSpec.getSize(w) * ratio).toInt(), MeasureSpec.EXACTLY))
        override fun dispatchDraw(g: Canvas) {
            super.dispatchDraw(g)
            if (part >= 0) {
                val (m, h) = (if (tv) 7 * d else 12 * d) to (if (tv) 3.5f * d else 5 * d)
                at.set(m, height - m - h, width - m, height - m); p.style = Paint.Style.FILL; p.color = HOLLOW; g.drawRoundRect(at, 1.5f * d, 1.5f * d, p)
                at.right = at.left + at.width() * part.coerceIn(0f, 1f); p.color = ACCENT; g.drawRoundRect(at, 1.5f * d, 1.5f * d, p)
            }
            if (on) { at.set(0f, 0f, width.toFloat(), height.toFloat()); at.inset(-3.75f * d, -3.75f * d); p.style = Paint.Style.STROKE; p.strokeWidth = 2.5f * d; p.color = TINT; g.drawRoundRect(at, (r + 3.75f) * d, (r + 3.75f) * d, p) }
        }
    }
    private class Tile(val title: String, val sub: String, val track: Track?, val icon: Int = 0, val part: Float = -1f, val more: (() -> Unit)? = null, val go: () -> Unit)
    private fun lasts(ms: Long): String { val m = ms / 60000; return if (ms < 60000) "${ms / 1000} s" else if (m < 60) "$m min" else "${m / 60} h ${String.format(Locale.ROOT, "%02d", m % 60)}" }
    private fun source(t: Track) = lib.drive(t)?.takeIf { !it.inner }?.name ?: if (tv) "Cette télé" else t.folder.substringAfterLast('/')
    private fun tile(l: List<Track>, i: Int, sub: String? = null): Tile { val t = l[i]; return Tile(t.title, sub ?: if (t.audio) t.artist else lasts(t.length), t, 0, if (t.audio) -1f else lib.part(t), { actions(l, i) }) { a.play(l, i) } }

    private fun cell(wide: Boolean): LinearLayout = LinearLayout(a).apply {
        orientation = LinearLayout.VERTICAL; clipChildren = false; clipToPadding = false
        addView(Frame(if (wide) 9 / 16f else 1f, if (tv) 7f else 10f), wide())
        addView(text("", if (tv) if (wide) 14f else 13f else 15f, TITLE, true).one(), wide().apply { topMargin = dp(if (tv) 9 else 8) })
        addView(text("", if (tv) 12f else 13f, SOFT).one(), wide().apply { topMargin = dp(2) })
    }
    private fun fill(v: LinearLayout, t: Tile) {
        val f = v.getChildAt(0) as Frame
        f.part = t.part; f.invalidate(); t.track?.let { lib.into(it, f.pic) }
        (v.getChildAt(1) as TextView).text = t.title; (v.getChildAt(2) as TextView).text = t.sub
    }
    private fun lit(v: View, on: Boolean) {
        if (v !is LinearLayout) return
        val f = v.getChildAt(0)
        if (f is Frame && v.orientation == LinearLayout.VERTICAL) { f.on = on; (v.getChildAt(1) as TextView).setTextColor(if (on) TEXT else TITLE) }
        else if (tv) v.background = if (on) Ring(a.resources.displayMetrics.density, LIFT, 6) else a.round(BAR, 6)
    }
    /** Une carte seule, pour les pages qui en montrent peu. */
    private fun card(t: Tile, w: Int): View = cell(t.track?.audio != true).apply {
        fill(this, t); isFocusable = true; isClickable = true; if (android.os.Build.VERSION.SDK_INT >= 26) defaultFocusHighlightEnabled = false
        setOnFocusChangeListener { _, f -> lit(this, f) }; setOnClickListener { t.go() }; t.more?.let { m -> setOnLongClickListener { m(); true } }
        layoutParams = LinearLayout.LayoutParams(w, WRAP_CONTENT)
    }
    /** Une ligne : image ou icône, titre, détail ; à droite le détail sur une télé, trois points ou une flèche sur un téléphone. */
    private fun line(): LinearLayout = a.across().apply {
        if (tv) { setPadding(dp(12), 0, dp(16), 0); minimumHeight = dp(44) }
        addView(ImageView(a).apply { scaleType = ImageView.ScaleType.CENTER_CROP; clipToOutline = true })
        val c = LinearLayout(a).apply { orientation = if (tv) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL; gravity = Gravity.CENTER_VERTICAL }
        c.addView(text("", if (tv) 14f else 16f, TITLE, true).one(), if (tv) rest() else wide())
        c.addView(text("", if (tv) 12f else 14f, SOFT).one(), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { if (tv) marginStart = dp(16) else topMargin = dp(3) })
        addView(c, rest().apply { setMargins(dp(if (tv) 13 else 14), 0, dp(if (tv) 10 else 0), 0) })
        addView(ImageView(a).apply { scaleType = ImageView.ScaleType.CENTER })
    }
    private fun pour(v: LinearLayout, t: Tile, card: Boolean = false) {
        val p = v.getChildAt(0) as ImageView; val c = v.getChildAt(1) as LinearLayout; val e = v.getChildAt(2) as ImageView
        val (w, h) = if (t.track == null) (if (tv) 22 else 26).let { it to it } else if (t.track.audio) (if (tv) 32 else 52).let { it to it } else if (tv) 57 to 32 else 112 to 63
        p.layoutParams = LinearLayout.LayoutParams(dp(w), dp(h))
        if (t.track != null) { p.clearColorFilter(); p.background = a.round(PICK, if (tv) 4 else 8); lib.into(t.track, p) } else { p.tag = 0L; p.background = null; p.setImageResource(t.icon); p.setColorFilter(if (t.icon == R.drawable.ic_usb) TINT else GREY) }
        (c.getChildAt(0) as TextView).text = t.title; (c.getChildAt(1) as TextView).apply { text = t.sub; visibility = if (t.sub.isEmpty()) View.GONE else View.VISIBLE }
        val dots = t.more != null && !tv
        e.layoutParams = LinearLayout.LayoutParams(dp(if (dots) 44 else if (tv && t.track != null) 0 else 22), dp(if (dots) 44 else 22))
        e.setImageDrawable(if (tv && t.track != null) null else Sized(a.getDrawable(if (dots) R.drawable.ic_more else R.drawable.ic_chevron_right)!!, dp(if (dots) 24 else if (tv) 16 else 22))); e.setColorFilter(GREY)
        e.setOnClickListener(if (dots) View.OnClickListener { t.more?.invoke() } else null); e.isClickable = dots
        if (!tv && card) { v.background = a.round(BAR, 10); v.setPadding(dp(14), dp(8), dp(14), dp(8)); v.minimumHeight = dp(60) }
    }
    private fun button(t: Tile): View = line().apply {
        pour(this, t, true); isFocusable = true; isClickable = true
        if (tv) { a.lit(this, BAR, 6); minimumHeight = dp(48) }
        setOnClickListener { t.go() }; t.more?.let { m -> setOnLongClickListener { m(); true } }
        layoutParams = wide()
    }
    private fun row(t: Tile): View = button(t).apply { if (!tv) { background = null; setPadding(0, 0, 0, 0) } }

    /** Une grille ou une liste, même longue : seules les cases visibles existent. [cols] vaut 1 pour des lignes. */
    private fun fillGrid(p: LinearLayout, l: List<Tile>, cols: Int, wide: Boolean) {
        val room = dp(8)
        val g = object : GridView(a) { override fun onFocusChanged(on: Boolean, way: Int, from: android.graphics.Rect?) { super.onFocusChanged(on, way, from); mark(this) } }
        g.apply {
            numColumns = cols; stretchMode = GridView.STRETCH_COLUMN_WIDTH; isVerticalScrollBarEnabled = false; selector = ColorDrawable(0); clipToPadding = false; clipChildren = false
            if (android.os.Build.VERSION.SDK_INT >= 26) defaultFocusHighlightEnabled = false
            setPadding(room, room, room, if (tv) dp(30) else foot())
            horizontalSpacing = dp(if (tv) 19 else 14); verticalSpacing = dp(if (cols == 1) if (tv) 7 else 14 else if (tv) 19 else 18)
            adapter = object : BaseAdapter() {
                override fun getCount() = l.size
                override fun getItem(i: Int) = l[i]
                override fun getItemId(i: Int) = i.toLong()
                override fun getView(i: Int, old: View?, up: ViewGroup): View {
                    val v = old as? LinearLayout ?: if (cols == 1) line() else cell(wide)
                    if (cols == 1) pour(v, l[i]) else fill(v, l[i])
                    lit(v, hasFocus() && i == selectedItemPosition)
                    return v
                }
            }
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener { override fun onItemSelected(x: AdapterView<*>?, v: View?, i: Int, id: Long) = mark(g); override fun onNothingSelected(x: AdapterView<*>?) = mark(g) }
            setOnItemClickListener { _, _, i, _ -> l[i].go() }
            setOnItemLongClickListener { _, _, i, _ -> l[i].more?.invoke(); l[i].more != null }
        }
        grid = g
        p.addView(g, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { setMargins(-room, -room, -room, 0) })
    }
    private fun mark(g: GridView) { for (k in 0 until g.childCount) lit(g.getChildAt(k), g.hasFocus() && g.firstVisiblePosition + k == g.selectedItemPosition) }
    private fun cols(phone: Int, big: Int) = if (tv) big else { val w = (view.width.takeIf { it > 0 } ?: a.resources.displayMetrics.widthPixels) / a.resources.displayMetrics.density; if (phone == 1) 1 else maxOf(phone, (w / 190).toInt()) }

    // ---- les pages

    private fun welcome() {
        val p = LinearLayout(a).apply { orientation = LinearLayout.VERTICAL; gravity = if (tv) Gravity.CENTER_VERTICAL else Gravity.BOTTOM; setPadding(dp(if (tv) 40 else 24), dp(24), dp(if (tv) 55 else 24), if (tv) dp(24) else dp(100) + low) }.gap(14)
        p.addView(ImageView(a).apply { setImageResource(R.drawable.mark) }, square(if (tv) 44 else 46))
        p.addView(text("Bienvenue dans RLC", if (tv) 30f else 28f, bold = true))
        p.addView(text(if (tv) "RLC lit tes vidéos et ta musique depuis cette télé ou une clé USB. Autorise l’accès aux fichiers pour commencer." else "RLC lit les vidéos et la musique de ce téléphone. Autorise l’accès aux fichiers pour les voir ici.", if (tv) 15f else 16f, SOFT).apply { setLineSpacing(0f, 1.4f); maxWidth = dp(if (tv) 380 else 600) })
        val yes = a.button("Autoriser l’accès", true) { a.requestPermissions(lib.missing(), 1) }; val no = a.button("Plus tard", false) { asked = true; build() }
        if (tv) p.addView(a.across().apply { gap(14); addView(yes); addView(no) }, wide().apply { topMargin = dp(10) })
        else { for (b in listOf(yes, no)) b.gravity = Gravity.CENTER; p.addView(yes, wide(dp(54)).apply { topMargin = dp(14) }); p.addView(no, wide(dp(48))) }
        first = yes
        body.addView(p, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }
    fun answered() { asked = !lib.allowed(); lib.load(); build() }

    private fun left(t: Track): Tile { val s = lib.seen(t)!!; return Tile(t.title, "Reste ${lasts(s.len - s.at)}" + if (tv || lib.drive(t)?.inner == false) " · ${source(t)}" else "", t, 0, lib.part(t), { actions(listOf(t), 0) }) { among(t, a::play1) } }
    /** Une vidéo est suivie de celles de son dossier, dans l'ordre des noms. */
    private fun mates(t: Track) = lib.videos.filter { it.folder == t.folder }.sortedWith(byName)
    /** Cette vidéo parmi celles de son dossier ; seule si la liste ne la connaît plus, jamais une autre à sa place. */
    private fun among(t: Track, f: (List<Track>, Int) -> Unit) { val l = mates(t); val i = l.indexOf(t); if (i >= 0) f(l, i) else f(listOf(t), 0) }
    private val byName = compareBy<Track> { t -> Regex("\\d+").replace(Track.flat(t.title)) { it.value.padStart(8, '0') } }

    /** L'accueil : une bande par chose à retrouver. Celles qui n'ont rien à montrer n'y sont pas. */
    private fun home() {
        val side = if (tv) 30 else 20
        val p = if (tv) box(0).apply { clipToPadding = false; setPadding(dp(side), 0, 0, 0); body.addView(this, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT)) }
        else page("RLC", *loupe()).also { (it.getChildAt(0) as LinearLayout).addView(ImageView(a).apply { setImageResource(R.drawable.mark) }, 0, square(28).apply { marginEnd = dp(10) }) }
        val c = box(if (tv) 22 else 14).apply { setPadding(dp(side), dp(if (tv) 27 else 0), 0, if (tv) dp(30) else foot()) }
        val d = Down().apply { addView(c) }; halt = d; air = 52
        p.addView(d, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { setMargins(-dp(side), if (tv) 0 else -dp(10), if (tv) 0 else -dp(side), 0) })

        fun strip(l: List<View>) = Across().apply { addView(LinearLayout(a).gap(if (tv) 14 else 12).apply { setPadding(dp(side), dp(if (tv) 5 else 0), dp(if (tv) 48 else side), dp(2)); for (v in l) addView(v) }) }
        fun band(name: String, l: List<Tile>, w: Int, all: (() -> Unit)? = null) {
            if (l.isEmpty()) return
            val b = box(if (tv) 4 else 0)
            if (tv || all == null) b.addView(head(name).apply { if (!tv) { gravity = Gravity.CENTER_VERTICAL; minHeight = dp(42) } }, wide())
            else b.addView(a.across().apply { addView(head(name).one(), rest()); addView(text("Tout voir", 14f, TINT).apply { gravity = Gravity.CENTER; setPadding(dp(16), 0, dp(side), 0); isClickable = true; contentDescription = "Tout voir : $name"; setOnClickListener { push(all) } }, LinearLayout.LayoutParams(WRAP_CONTENT, dp(42))) }, wide())
            b.addView(strip(l.map { t -> card(t, dp(w)).apply { tag = "$name ${t.track?.path}"; if (first == null) first = this; if (tag == chosen) again = this } }).apply { tag = name }, wide().apply { marginStart = -dp(side) })
            c.addView(b, wide())
        }
        fun block(icon: Int, name: String, sub: String, f: () -> Unit) = a.across().apply {
            a.lit(this, BAR, if (tv) 7 else 10); isFocusable = true; isClickable = true; setPadding(dp(14), 0, dp(12), 0); setOnClickListener { f() }
            addView(image(icon, TINT), square(if (tv) 23 else 24))
            addView(box(2).apply { addView(text(name, if (tv) 13f else 15f, TITLE, true).one()); addView(text(sub, if (tv) 11.5f else 13f, SOFT).one()) }, rest().apply { marginStart = dp(if (tv) 12 else 10) })
            tag = name; if (first == null) first = this; if (tag == chosen) again = this
        }
        val most = if (tv) 10 else 12
        val go = lib.started(); val heard = lib.heard(); val seen = lib.watched(); val new = lib.videos; val songs = lib.songs; val liked = lib.likes()
        val albums = songs.groupBy { it.albumId }.values.map { l -> l.sortedWith(compareBy({ it.no }, { it.file })) }

        band("Reprendre", go.take(most).map(::left), if (tv) 270 else 262)
        band("Écoutés récemment", heard.take(most).let { l -> l.indices.map { tile(l, it) } }, 116) { val l = lib.heard(); fillGrid(page("Écoutés récemment", back = true), l.indices.map { tile(l, it) }, 1, false) }
        if (songs.isNotEmpty() || liked.isNotEmpty()) {
            val l = ArrayList<View>()
            if (songs.isNotEmpty()) l += block(R.drawable.ic_shuffle_right, "Tout mélanger", "${songs.size} musique" + if (songs.size > 1) "s" else "") { a.play(lib.songs, 0, mix = true) }
            l += block(R.drawable.ic_favorite, "Favoris", if (liked.isEmpty()) "Aucun" else "${liked.size} élément" + if (liked.size > 1) "s" else "") { push { favorites() } }
            c.addView(LinearLayout(a).gap(if (tv) 14 else 12).apply { for (v in l) addView(v, if (tv) LinearLayout.LayoutParams(dp(190), dp(55)) else LinearLayout.LayoutParams(0, dp(60), 1f)) }, wide().apply { if (!tv) setMargins(0, dp(8), dp(side), 0) })
        }
        band("Vidéos vues récemment", seen.take(most).map { film(it, day(lib.seen(it)!!.time)) }, if (tv) 208 else 168) { fillGrid(page("Vidéos vues récemment", back = true), lib.watched().map { film(it, day(lib.seen(it)!!.time)) }, 1, true) }
        band("Vidéos ajoutées récemment", new.take(most).map { film(it) }, if (tv) 208 else 168) { fillGrid(page("Vidéos ajoutées récemment", back = true), lib.videos.map { film(it) }, 1, true) }
        fun discs() = albums.map { o -> Tile(o[0].album, titles(o.size), o[0]) { push { album(o[0].album, o) } } }
        band("Albums ajoutés récemment", discs().take(most), 116) { fillGrid(page("Albums ajoutés récemment", back = true), discs(), cols(2, 5), false) }
        if (new.isEmpty() && songs.isEmpty()) nothing(c, empty("vidéo"))
        if (tv) {
            val b = box(4); b.addView(head("Sources"))
            val l = lib.volumes.map { v -> block(if (v.inner) R.drawable.ic_tv else R.drawable.ic_usb, if (v.inner) "Cette télé" else v.name, count(v.path)) { push { folder(v.name, v.path) } } } +
                block(R.drawable.ic_laptop, "Mes appareils", a.room?.let { "Avec ${it.offer.from}" } ?: "Lire avec le PC") { push { devices() } }
            for (v in l) v.layoutParams = LinearLayout.LayoutParams(dp(200), dp(60))
            b.addView(strip(l).apply { tag = "Sources" }, wide().apply { marginStart = -dp(side) }); c.addView(b, wide())
        }
        // au retour d'une page ou du lecteur, on retrouve sa place
        again?.let { first = it }; again = null
        val y = high; val xs = HashMap(across)
        d.post { d.scrollTo(0, y); for ((n, x) in xs) d.findViewWithTag<View>(n)?.let { if (it is HorizontalScrollView) it.scrollTo(x, 0) } }
    }
    private var halt: ScrollView? = null; private var high = 0; private val across = HashMap<String, Int>()
    private var chosen: Any? = null; private var again: View? = null
    private fun settle() {
        val d = halt ?: return; halt = null
        high = d.scrollY; across.clear(); chosen = if (moved || !tv) d.findFocus()?.tag else null
        if (tv && !moved) { high = 0; across.clear(); return }
        val c = d.getChildAt(0) as LinearLayout
        for (i in 0 until c.childCount) (c.getChildAt(i) as? LinearLayout)?.let { b -> (b.getChildAt(b.childCount - 1) as? HorizontalScrollView)?.let { across[it.tag as String] = it.scrollX } }
    }
    private fun film(t: Track, sub: String = "${lasts(t.length)} · ${source(t)}") = Tile(t.title, sub, t, 0, lib.part(t), { among(t, ::actions) }) { among(t, a::play1) }
    private fun day(time: Long): String {
        val days = { t: Long -> java.util.Calendar.getInstance().run { timeInMillis = t; set(java.util.Calendar.HOUR_OF_DAY, 12); set(java.util.Calendar.MINUTE, 0); timeInMillis / 3_600_000 + 1 } / 24 }
        val n = days(System.currentTimeMillis()) - days(time)
        return if (n <= 0) "Aujourd’hui" else if (n == 1L) "Hier" else java.text.SimpleDateFormat(if (n < 7) "EEEE" else "d MMMM", Locale.FRENCH).format(java.util.Date(time)).replaceFirstChar { it.uppercase() }
    }
    private fun favorites() {
        val p = page("Favoris", back = true); val v = lib.likes().filter { !it.audio }; val s = lib.likes().filter { it.audio }
        if (v.isEmpty() && s.isEmpty()) nothing(p, "Aucun favori. Reste appuyé sur une vidéo ou une musique pour l’ajouter.") else fillGrid(p, v.indices.map { tile(v, it) } + s.indices.map { tile(s, it) }, 1, true)
    }
    private fun empty(what: String) = if (!lib.loaded) "Lecture des fichiers…" else if (!lib.allowed()) "RLC n’a pas accès aux fichiers. Tu peux l’autoriser dans Réglages, Bibliothèque." else if (tv) "Aucune $what sur cette télé.\nBranche une clé USB, ou lance une lecture depuis RLC sur ton PC." else "Aucune $what sur ce téléphone."
    private fun count(path: String): String { val v = lib.videos.count { it.path.startsWith("$path/") }; val s = lib.songs.count { it.path.startsWith("$path/") }; return listOfNotNull(if (v > 0) "$v vidéo" + (if (v > 1) "s" else "") else null, if (s > 0) "$s musique" + (if (s > 1) "s" else "") else null).joinToString(" · ").ifEmpty { "Rien à lire" } }

    private var vf = 0
    private fun videos() {
        val order = listOf("ajout récent", "nom", "durée")
        val p = page("Vidéos", *loupe(), tool(R.drawable.ic_sort, "Trier : ${order[lib.sort]}") { lib.sort = (lib.sort + 1) % 3; if (!tv) a.tell("Tri : ${order[lib.sort]}"); build() })
        p.addView(chips(listOf("Toutes", "Non vues", "Favoris", "Dossiers"), vf) { vf = it }, wide()); airy(p.getChildAt(1))
        if (vf == 3) {
            val d = lib.videos.groupBy { it.folder }.toList().sortedBy { Track.flat(it.first.substringAfterLast('/')) }
            return if (d.isEmpty()) nothing(p, empty("vidéo")) else fillGrid(p, d.map { (f, l) -> Tile(f.substringAfterLast('/').let { if (it == "0") "Stockage interne" else it }, "${l.size} vidéo" + if (l.size > 1) "s" else "", null, R.drawable.ic_folder) { push { folder(f.substringAfterLast('/'), f) } } }, 1, true)
        }
        val l = lib.videos.filter { vf == 0 || vf == 1 && lib.seen(it) == null || vf == 2 && lib.liked(it) }.let { v -> when (lib.sort) { 1 -> v.sortedWith(byName); 2 -> v.sortedByDescending { it.length }; else -> v } }
        if (l.isEmpty()) nothing(p, if (vf == 2) "Aucun favori. Reste appuyé sur une vidéo pour l’ajouter." else if (vf == 1 && lib.videos.isNotEmpty()) "Tout a été vu." else empty("vidéo")) else fillGrid(p, l.indices.map { tile(l, it) }, cols(2, 4), true)
    }
    private var sf = 0
    private fun songs() {
        val p = page("Musique", *loupe(), tool(R.drawable.ic_shuffle_right, "Lecture aléatoire") { a.play(lib.songs, 0, mix = true) })
        p.addView(chips(listOf("Albums", "Artistes", "Titres", "Favoris"), sf) { sf = it }, wide()); airy(p.getChildAt(1))
        val s = lib.songs
        if (s.isEmpty()) return nothing(p, empty("musique"))
        when (sf) {
            0 -> fillGrid(p, s.groupBy { it.albumId }.values.sortedBy { Track.flat(it[0].album) }.map { l -> val o = l.sortedWith(compareBy({ it.no }, { it.file })); Tile(o[0].album, titles(o.size), o[0]) { push { album(o[0].album, o) } } }, cols(2, 5), false)
            1 -> fillGrid(p, s.groupBy { it.artist }.toList().sortedBy { Track.flat(it.first) }.map { (n, l) -> val o = l.sortedWith(compareBy({ Track.flat(it.album) }, { it.no }, { it.file })); Tile(n, titles(l.size), null, R.drawable.ic_artist) { push { album(n, o) } } }, 1, false)
            else -> { val l = s.filter { sf == 2 || lib.liked(it) }.sortedBy { Track.flat(it.title) }; if (l.isEmpty()) nothing(p, "Aucun favori. Reste appuyé sur un titre pour l’ajouter.") else fillGrid(p, l.indices.map { tile(l, it, if (tv) "${l[it].artist}   ${a.short(l[it].length)}" else null) }, 1, false) }
        }
    }
    private fun titles(n: Int) = "$n titre" + if (n > 1) "s" else ""
    private fun album(name: String, l: List<Track>) {
        val p = page(name, tool(R.drawable.ic_shuffle_right, "Lecture aléatoire") { a.play(l, 0, mix = true) }, back = true)
        fillGrid(p, l.indices.map { tile(l, it, if (tv) a.short(l[it].length) else "${l[it].artist} · ${a.short(l[it].length)}") }, 1, false)
    }
    private fun places() {
        val c = scroll(page("Parcourir"))
        c.addView(head(if (tv) "Sur cette télé" else "Ce téléphone"))
        val s = box(if (tv) 9 else 8); c.addView(s, wide())
        for (v in lib.volumes) s.addView(button(Tile(v.name, listOfNotNull(if (tv && !v.inner) null else free(v.path), if (v.inner) null else count(v.path)).joinToString(" · "), null, if (!v.inner) R.drawable.ic_usb else if (tv) R.drawable.ic_tv else R.drawable.ic_phone) { push { folder(v.name, v.path) } }).also { if (first == null) first = it })
        if (!tv) for ((f, l) in lib.videos.groupBy { it.folder }.toList().sortedByDescending { it.second.size }.take(5)) s.addView(button(Tile(f.substringAfterLast('/').let { if (it == "0") "Stockage interne" else it }, "${l.size} vidéo" + if (l.size > 1) "s" else "", null, R.drawable.ic_folder) { push { folder(f.substringAfterLast('/'), f) } }))
        c.addView(head("Mes appareils"))
        c.addView(button(Tile("Lire avec le PC", a.room?.let { "Connecté à ${it.offer.from}" } ?: "", null, R.drawable.ic_laptop) { push { devices() } }))
    }
    private fun free(p: String) = runCatching { StatFs(p).availableBytes }.getOrNull()?.let { "${weigh(it)} libres" }
    private fun weigh(b: Long) = if (b >= 1L shl 30) String.format(Locale.FRANCE, "%.1f Go", b / 1073741824f).replace(",0", "") else "${b shr 20} Mo"
    /** Un dossier ne montre que ce qui se lit : les dossiers qui en contiennent, puis les fichiers. */
    private fun folder(name: String, path: String) {
        val p = page(name, back = true)
        val all = (lib.videos + lib.songs).filter { it.path.startsWith("$path/") }
        val (here, deep) = all.partition { it.folder == path }
        val dirs = deep.groupBy { it.path.drop(path.length + 1).substringBefore('/') }.keys.sortedBy { Track.flat(it) }
        val v = here.filter { !it.audio }.sortedWith(byName); val s = here.filter { it.audio }.sortedWith(compareBy({ it.no }, { it.file }))
        val l = dirs.map { d -> Tile(d, count("$path/$d"), null, R.drawable.ic_folder) { push { folder(d, "$path/$d") } } } + v.indices.map { tile(v, it) } + s.indices.map { tile(s, it) }
        if (l.isEmpty()) nothing(p, "Rien à lire ici.") else fillGrid(p, l, 1, true)
    }

    private var ask = ""; private var kind = 0
    private fun search() {
        val p = page("Recherche", back = !tv)
        val out: LinearLayout
        if (tv) {
            val r = LinearLayout(a).apply { clipChildren = false; clipToPadding = false }
            val side = box(12)
            val word = text(ask.ifEmpty { " " }, 16f, bold = true).one()
            side.addView(a.across().apply { background = a.round(BAR, 6).apply { setStroke(dp(1), EDGE) }; setPadding(dp(12), 0, dp(12), 0); addView(image(R.drawable.ic_search, TINT), square(19)); addView(word, rest().apply { marginStart = dp(9) }) }, wide(dp(42)))
            val keys = box(5); out = box(12).apply { setPadding(dp(8), dp(4), dp(8), dp(30)) }
            for (l in (('A'..'Z').map { it.toString() } + ('0'..'9').map { it.toString() }).chunked(6) + listOf(listOf("Espace", "Effacer"))) keys.addView(LinearLayout(a).gap(5).apply {
                clipChildren = false; clipToPadding = false
                for (k in l) addView(text(k, 14f, TITLE, true).apply { gravity = Gravity.CENTER; isFocusable = true; isClickable = true; a.lit(this, BAR, 5); if (first == null) first = this
                    setOnClickListener { ask = when (k) { "Espace" -> "$ask "; "Effacer" -> ask.dropLast(1); else -> ask + k.lowercase() }; word.text = ask.ifEmpty { " " }; results(out) } }, LinearLayout.LayoutParams(dp(if (k.length > 1) 127 else 39), dp(39)))
            })
            side.addView(keys)
            r.addView(side, LinearLayout.LayoutParams(dp(259), WRAP_CONTENT))
            r.addView(Down().apply { addView(out) }, LinearLayout.LayoutParams(0, MATCH_PARENT, 1f).apply { marginStart = dp(28) })
            p.addView(r, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f)); airy(r)
        } else {
            val f = EditText(a).apply {
                setText(ask); setSelection(ask.length); hint = "Titre, artiste, album"; setHintTextColor(SOFT); setTextColor(TEXT); textSize = 17f; background = null; setSingleLine(); typeface = a.font(false); setPadding(0, 0, 0, 0)
            }
            p.addView(a.across().apply { background = a.round(BAR, 10).apply { setStroke(dp(1), TINT) }; setPadding(dp(14), 0, dp(14), 0); addView(image(R.drawable.ic_search, TINT), square(24)); addView(f, rest().apply { marginStart = dp(12) }) }, wide(dp(50)))
            p.addView(chips(listOf("Tout", "Vidéos", "Musique"), kind) { kind = it })
            out = scroll(p, 14)
            f.addTextChangedListener(object : TextWatcher { override fun afterTextChanged(s: Editable?) { ask = s.toString(); results(out) }; override fun beforeTextChanged(s: CharSequence?, x: Int, y: Int, z: Int) {}; override fun onTextChanged(s: CharSequence?, x: Int, y: Int, z: Int) {} })
            if (ask.isEmpty()) f.post { f.requestFocus(); (a.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).showSoftInput(f, 0) }
        }
        results(out)
    }
    private fun results(out: LinearLayout) {
        out.removeAllViews()
        if (ask.isBlank()) return
        val v = if (kind == 2) listOf() else lib.find(ask, false).take(30); val s = if (kind == 1) listOf() else lib.find(ask, true).take(40)
        if (v.isEmpty() && s.isEmpty()) return nothing(out, "Rien ne correspond à « ${ask.trim()} ».")
        if (v.isNotEmpty()) {
            out.addView(text("Vidéos", if (tv) 15f else 17f, TITLE, true))
            if (tv) for (l in v.indices.chunked(2)) out.addView(LinearLayout(a).gap(18).apply { clipChildren = false; clipToPadding = false; for (i in l) addView(card(tile(v, i, "${lasts(v[i].length)} · ${source(v[i])}"), dp(220))) })
            else for (i in v.indices) out.addView(row(tile(v, i, "${lasts(v[i].length)} · ${source(v[i])}")))
        }
        if (s.isNotEmpty()) { out.addView(text("Musique", if (tv) 15f else 17f, TITLE, true)); for (i in s.indices) out.addView(row(tile(s, i))) }
        free(out)
    }

    /** Ce qu'on peut faire d'un fichier : appui long, ou les trois points. */
    private fun actions(l: List<Track>, i: Int) {
        val t = l[i]; val b = a.openSheet("actions", false)
        b.addView(a.across().apply {
            addView(ImageView(a).apply { background = a.round(PICK, 8); clipToOutline = true; scaleType = ImageView.ScaleType.CENTER_CROP; lib.into(t, this) }, LinearLayout.LayoutParams(dp(if (t.audio) 72 else 128), dp(72)))
            addView(box(5).apply { addView(text(t.title, 16f, bold = true).apply { maxLines = 2 }); addView(text((if (t.audio) t.artist else lasts(t.length)) + " · " + weigh(t.size), 14f, SOFT).one()) }, rest().apply { marginStart = dp(14) })
        }, wide().apply { bottomMargin = dp(10) })
        var one: View? = null
        fun act(icon: Int, name: String, blue: Boolean = false, f: () -> Unit) = b.addView(a.across().apply {
            isFocusable = true; isClickable = true; setPadding(dp(6), 0, dp(6), 0); a.lit(this, 0, 8); setOnClickListener { a.closeSheet(); f() }
            addView(image(icon, if (blue || icon == R.drawable.ic_favorite_active) TINT else TITLE), square(24)); addView(text(name, 16f, if (blue) TINT else TITLE), rest().apply { marginStart = dp(16) }); if (one == null) one = this
        }, wide(dp(if (tv) 44 else 52)))
        if (lib.resume(t) > 0) { act(R.drawable.ic_play, "Reprendre à ${a.short(lib.resume(t))}") { a.play(l, i) }; act(R.drawable.ic_repeat_right, "Lire depuis le début") { a.play(l, i, 0) } } else act(R.drawable.ic_play, "Lire") { a.play(l, i) }
        if (!tv) act(R.drawable.ic_send, "Lire sur la télé", true) { a.near(l, i) }
        act(R.drawable.ic_lists, "Ajouter à la file") { val was = a.local.on; if (was) { a.local.add(listOf(t)); a.tell("${t.title} ajouté à la file") } else a.play(listOf(t), 0) }
        act(if (lib.liked(t)) R.drawable.ic_favorite_active else R.drawable.ic_favorite, if (lib.liked(t)) "Retirer des favoris" else "Ajouter aux favoris") { lib.like(t); a.tell(if (lib.liked(t)) "Ajouté aux favoris" else "Retiré des favoris"); refresh() }
        act(R.drawable.ic_trash, "Supprimer") { a.erase(t) }
        b.addView(text(t.path, 13f, SOFT).apply { setPadding(dp(6), dp(8), dp(6), 0) })
        if (tv) { one?.isFocusableInTouchMode = true; one?.requestFocus() }
    }

    // ---- les réglages

    private var set = if (a.tv) 0 else -1
    private var last = ""      // le réglage qu'on vient de toucher : le choix y revient
    private val groups = listOf(R.drawable.ic_cursor to "Apparence", R.drawable.ic_play to "Lecture", R.drawable.ic_subtitles to "Son et sous-titres", R.drawable.ic_folder to "Bibliothèque", R.drawable.ic_laptop to "Mes appareils", R.drawable.ic_shield to "Confidentialité", R.drawable.mark to "À propos")
    private fun opened(i: Int): () -> Unit = { val c = scroll(page(if (i == 7) "Avancé" else groups[i].second, back = true), 8); panel(i, c) }
    private fun settings() {
        if (!tv) {
            val c = scroll(page("Réglages", *loupe()), 8)
            val subs = listOf("Thème et couleur", "Reprise, sauts, vitesse, minuterie", "Langues, taille, couleur", "Fichiers de ce téléphone", "Lire avec la télé ou le PC", "Effacer l’historique", "Version et mise à jour")
            groups.forEachIndexed { i, (ic, n) -> c.addView(a.row(n, subs[i], ic, hue = if (i == 4) null else if (i == 6) TINT else GREY) { set = i; push(opened(i)) }, wide()) }
            return
        }
        val p = page("Réglages")
        val r = LinearLayout(a).apply { clipChildren = false; clipToPadding = false }
        val side = box(5); val right = box(9).apply { setPadding(dp(8), dp(4), dp(8), dp(30)) }
        groups.forEachIndexed { i, (ic, n) -> side.addView(a.across().apply {
            val on = i == minOf(set, 6)
            isFocusable = true; isClickable = true; setPadding(dp(12), 0, dp(12), 0); a.lit(this, if (on) PICK else 0, 6); setOnClickListener { set = i; last = ""; build() }
            addView(image(ic, if (on || i == 6) TINT else GREY).apply { if (!on && i == 4) colorFilter = Skin.duo() }, square(18)); addView(text(n, 13.5f, if (on) TEXT else SOFT, true).one(), rest().apply { marginStart = dp(11) }); if (on) first = this
        }, wide(dp(39))) }
        r.addView(side, LinearLayout.LayoutParams(dp(200), WRAP_CONTENT))
        r.addView(Down().apply { addView(right) }, LinearLayout.LayoutParams(0, MATCH_PARENT, 1f).apply { marginStart = dp(24) })
        p.addView(r, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f)); airy(r)
        panel(set, right)
    }
    private fun choice(icon: Int, name: String, sub: String, on: Boolean, f: () -> Unit) = a.across().apply {
        isFocusable = true; isClickable = true; minimumHeight = dp(if (tv) 38 else 60); setPadding(dp(if (tv) 12 else 14), dp(if (tv) 5 else 8), dp(if (tv) 12 else 14), dp(if (tv) 5 else 8)); a.lit(this, if (on) LIFT else if (tv) PICK else BAR, if (tv) 6 else 10); setOnClickListener { f() }
        addView(image(icon, if (on) TINT else GREY), square(if (tv) 21 else 26))
        addView(box(2).apply { addView(text(name, if (tv) 13.5f else 16f, TITLE, true).one()); if (sub.isNotEmpty()) addView(text(sub, if (tv) 12f else 14f, SOFT).apply { maxLines = 2 }) }, rest().apply { marginStart = dp(if (tv) 10 else 14) })
        layoutParams = wide()
    }
    private fun plain(t: String) = text(t, if (tv) 13f else 15f, SOFT).apply { setLineSpacing(0f, 1.4f) }
    private fun version() = a.packageManager.getPackageInfo(a.packageName, 0).versionName ?: ""
    private fun panel(i: Int, c: LinearLayout) {
        fun put(id: String, v: View) { c.addView(v, wide()); if (tv && id == last) first = v }
        fun flip(id: String, name: String, on: Boolean, sub: String = "", f: () -> Unit) = put(id, a.row(name, on = on, sub = sub) { last = id; f(); build() })
        fun pick(id: String, name: String, l: List<String>, at: Int, f: (Int) -> Unit) = put(id, a.row(name, l.getOrElse(at) { l[0] }) { last = id; a.pickSheet(name, l, at) { f(it); build() } })
        fun gap() { if (tv) c.addView(View(a), LinearLayout.LayoutParams(1, dp(3))) }
        when (i) {
            0 -> {
                c.addView(head("Thème"))
                c.addView(a.seg(listOf(if (tv) "Comme la télé" else "Système", "Sombre", "Clair"), lib.theme) { lib.theme = it; last = "theme$it"; a.reskin() }.apply { clipChildren = false; if (tv) for (k in 0..2) if (last == "theme$k") first = getChildAt(k) }, wide())
                gap(); c.addView(head("Couleur"))
                c.addView(a.across().apply {
                    background = a.round(BAR, if (tv) 6 else 10); minimumHeight = dp(if (tv) 42 else 57); setPadding(dp(14), 0, dp(14), 0); gravity = if (tv) Gravity.CENTER_VERTICAL else Gravity.CENTER
                    if (tv) addView(text("Couleur du thème", 13.5f, TITLE, true), rest())
                    for (k in Skin.HUES.indices) addView(Swatch(a, Skin.HUES[k] or 0xFF000000.toInt(), k == lib.hue).apply { contentDescription = "Couleur ${k + 1}"; setOnClickListener { lib.hue = k; last = "hue$k"; a.reskin() }; if (tv && last == "hue$k") first = this }, if (tv) square(28) else LinearLayout.LayoutParams(0, dp(45), 1f))
                }, wide())
            }
            1 -> {
                c.addView(head("Vidéos"))
                flip("place", "Reprendre où je m’étais arrêté", lib.keepPlace) { lib.keepPlace = !lib.keepPlace }
                flip("chain", "Lancer la vidéo suivante", lib.chain) { lib.chain = !lib.chain }
                pick("jump", "Saut avant et arrière", MainActivity.JUMPS.map { "$it secondes" }, MainActivity.JUMPS.indexOf((lib.jump / 1000).toInt())) { lib.jump = MainActivity.JUMPS[it] * 1000L }
                pick("speed", "Vitesse au départ", MainActivity.SPEEDS.map { if (it == 1f) "Normale" else a.pace(it) }, MainActivity.SPEEDS.indexOf(lib.speed)) { lib.speed = MainActivity.SPEEDS[it] }
                pick("nap", "Minuterie de sommeil", MainActivity.NAPS.map(a::napName), MainActivity.NAPS.indexOf(a.rest)) { a.sleepIn(MainActivity.NAPS[it]) }
                gap(); c.addView(head("Musique"))
                if (tv) { val ok = Saver.allowed(a); flip("pill", "Titre affiché dans les autres applis", ok, if (ok) "" else "Android demande ton accord : active RLC dans la page qui s’ouvre") { a.overlay() } }
                else {
                    flip("saver", "Écran de veille musical", lib.saver, "La pochette quand le téléphone s’éteint") { lib.saver = !lib.saver }
                    if (lib.saver && !Saver.allowed(a)) put("over", a.row("L’afficher depuis une autre appli", "Android demande ton accord", R.drawable.ic_lock) { Saver.ask(a) })
                }
            }
            2 -> {
                val names = Subs.LANGS.map { it.second }; val codes = listOf("") + Subs.LANGS.map { it.first }
                c.addView(head("Son")); pick("aud", "Langue préférée", listOf("Celle du fichier") + names, codes.indexOf(lib.audLang)) { lib.audLang = codes[it] }
                gap(); c.addView(head("Sous-titres"))
                pick("sub", "Langue préférée", listOf("Aucun sous-titre") + names, codes.indexOf(lib.subLang)) { lib.subLang = codes[it] }
                pick("size", "Taille", listOf("Petite", "Moyenne", "Grande", "Très grande"), lib.subSize) { lib.subSize = it }
                pick("tone", "Couleur", listOf("Blanc", "Jaune", "Vert", "Cyan", "Gris"), lib.subHue) { lib.subHue = it }
                val h = dp(if (tv) 145 else 180)
                c.addView(FrameLayout(a).apply {
                    background = a.round(0xFF000000.toInt(), if (tv) 6 else 10); clipToOutline = true
                    addView(ImageView(a).apply { scaleType = ImageView.ScaleType.CENTER_CROP; setImageBitmap(sample) }, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
                    addView(SubText(a).apply { typeface = a.font(true); text = "Voilà à quoi ressemblent tes sous-titres."; val m = resources.displayMetrics; a.dressLines(this, minOf(m.widthPixels, m.heightPixels)) }, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM).apply { setMargins(dp(12), 0, dp(12), dp(16)) })
                }, wide(h))
            }
            3 -> {
                c.addView(head(if (tv) "Fichiers de la télé" else "Fichiers de ce téléphone"))
                if (lib.missing().isNotEmpty()) c.addView(choice(R.drawable.ic_lock, "Autoriser l’accès aux fichiers", "Sans lui, RLC ne voit rien ici", false) { if (lib.missing().any { a.shouldShowRequestPermissionRationale(it) } || !asked) a.requestPermissions(lib.missing(), 1) else a.startActivity(android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", a.packageName, null))) })
                for (v in lib.volumes) c.addView(choice(if (v.inner) if (tv) R.drawable.ic_tv else R.drawable.ic_phone else R.drawable.ic_usb, v.name, count(v.path), false) { push { folder(v.name, v.path) } })
            }
            4 -> devices(c)
            5 -> {
                c.addView(head("Historique"))
                flip("list", "Garder la liste des fichiers lus", lib.keepList) { lib.keepList = !lib.keepList }
                put("wipe", a.row(if (tv) "Effacer l’historique et les positions" else "Effacer l’historique", if (tv) "" else "RLC te demande confirmation avant", more = false) { last = "wipe"; a.wipeSheet() })
                if (tv) c.addView(text("RLC te demande confirmation avant d’effacer. Tes vidéos ne sont pas touchées.", 12f, SOFT))
            }
            6 -> about(c)
            else -> {
                if (tv) c.addView(a.across().apply { addView(image(R.drawable.ic_arrow_left), square(18)); addView(head("Avancé"), rest().apply { marginStart = dp(8) }) })
                c.addView(text("Tu n’as normalement rien à changer ici.", if (tv) 12f else 14f, SOFT)); gap()
                val p = a.getSharedPreferences("library", Context.MODE_PRIVATE); val m = p.getInt("mode", 0)
                fun mode(k: Int, ic: Int, n: String, s: String) { val v = a.row(n, icon = ic, mark = m == k, sub = s, hue = if (m == k) TINT else GREY) { if (k != m) { p.edit().putInt("mode", k).commit(); a.recreate() } }; c.addView(v, wide()); if (tv && m == k) first = v }
                c.addView(head("Mode d’affichage"))
                mode(0, R.drawable.ic_refresh, "Automatique", if (a.machine) "Télé détectée : le mode Télé est actif" else "Téléphone détecté")
                mode(1, R.drawable.ic_tv, "Télé", if (tv) "Grands boutons, commande avec les flèches" else "Commande avec les flèches")
                mode(2, R.drawable.ic_phone, "Téléphone et tablette", "Commande avec les doigts")
                gap(); c.addView(head("Bibliothèque"))
                c.addView(a.row("Relire les fichiers", icon = if (tv) null else R.drawable.ic_refresh, more = false, sub = if (tv) "" else "RLC suit déjà les changements tout seul") { lib.load(); a.tell("Fichiers relus") }, wide())
            }
        }
    }
    private val sample by lazy { Art.draw("Interview.mp4", false, 640) }
    private fun about(c: LinearLayout) {
        c.addView(a.across().apply {
            setPadding(0, dp(if (tv) 3 else 10), 0, dp(if (tv) 3 else 10)); addView(image(R.drawable.mark, TINT), square(if (tv) 38 else 48))
            addView(box(2).apply { addView(text("RLC ${version()}", if (tv) 17f else 20f, bold = true)); addView(text("Lecteur de vidéos et de musiques", if (tv) 12f else 14f, SOFT)) }, rest().apply { marginStart = dp(if (tv) 12 else 14) })
        })
        fun put(id: String, v: View) { c.addView(v, wide()); if (tv && id == last) first = v }
        when (Fresh.at) {
            Fresh.At.LOAD -> {
                fun mo(b: Long) = "%.1f".format(Locale.FRANCE, b / 1048576f)
                fun part() = if (Fresh.all > 0) Fresh.got.toFloat() / Fresh.all else 0f
                fun far() = if (tv) "${(part() * 100).toInt()} %" else "${mo(Fresh.got)} Mo sur ${mo(Fresh.all)} Mo"
                val said = text(far(), if (tv) 12.5f else 14f, SOFT); val line = Gauge(a).apply { value = part() }
                c.addView(box(if (tv) 10 else 12).apply {
                    background = a.round(BAR, if (tv) 6 else 10); setPadding(dp(14), dp(if (tv) 13 else 16), dp(14), dp(if (tv) 13 else 16))
                    addView(a.across().apply { addView(image(R.drawable.ic_refresh, TINT), square(if (tv) 18 else 26)); addView(text("RLC ${Fresh.version} trouvée" + if (tv) ", téléchargement" else "", if (tv) 13.5f else 16f, TITLE, true).one(), rest().apply { marginStart = dp(if (tv) 10 else 14) }); if (tv) addView(said) })
                    addView(line, wide(dp(if (tv) 7 else 10)))
                    if (!tv) addView(a.across().apply { addView(said, rest()); addView(text("Annuler", 14f, TINT, true).apply { isClickable = true; setPadding(dp(12), dp(6), 0, dp(6)); setOnClickListener { Fresh.stop() } }) })
                }, wide())
                if (tv) put("up", a.row("Annuler", more = false) { last = "up"; Fresh.stop() })
                Fresh.moved = { said.text = far(); line.value = part() }
            }
            Fresh.At.LOOK -> put("up", a.row("Mise à jour", "Recherche…", R.drawable.ic_refresh, more = false, hue = TINT) {})
            Fresh.At.READY -> put("up", a.row("RLC ${Fresh.version} est prête", "Installer", R.drawable.ic_refresh, hue = TINT) { last = "up"; a.freshBox() })
            else -> put("up", a.row("Mise à jour", if (tv) "Rechercher" else "Rechercher une nouvelle version", R.drawable.ic_refresh, hue = if (tv) TINT else GREY) { last = "up"; Fresh.start(a, version()) })
        }
        put("law", a.row("Licences", "libVLC, Chakra Petch") { last = "law"; a.noteSheet("Licences", "Moteur de lecture : libVLC, de VideoLAN (LGPL 2.1).\nPolice : Chakra Petch (SIL OFL 1.1).") })
        // ce qu'on ne touche presque jamais : un petit mot, tout en bas
        val deep = text("Avancé", if (tv) 12f else 14f, FAINT).apply { isFocusable = true; isClickable = true; setPadding(dp(11), dp(6), dp(11), dp(6)); a.lit(this, 0, 5); setOnClickListener { last = ""; if (tv) { set = 7; build() } else push(opened(7)) } }
        if (tv) c.addView(View(a), LinearLayout.LayoutParams(1, dp(86)))
        else { (c.parent as ScrollView).isFillViewport = true; c.setPadding(c.paddingLeft, c.paddingTop, c.paddingRight, low + dp(if (mini?.visibility == View.VISIBLE) 148 else 80)); c.addView(View(a), LinearLayout.LayoutParams(1, 0, 1f)) }
        c.addView(deep, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { if (!tv) gravity = Gravity.CENTER_HORIZONTAL })
        if (tv && last == "deep") first = deep
    }
    private fun devices() = devices(scroll(page("Mes appareils", back = true)))
    private fun devices(c: LinearLayout) {
        c.addView(plain("RLC marche très bien seul. Pour lire ici ce qui est sur ton PC, ouvre RLC sur le PC : clic droit sur une vidéo ou une musique, puis « Lire sur un autre appareil »."))
        a.room?.let { r -> c.addView(choice(R.drawable.ic_laptop, r.offer.from, "Connecté. Appuie pour arrêter", true) { a.leave(null) }.also { if (first == null) first = it }) }
        val k = a.known.all.filter { it.key != "crash" }
        for ((id, n) in k) if (id != a.room?.offer?.id) c.addView(choice(R.drawable.ic_laptop, "$n", "Peut lire ici sans demander. Appuie pour l’oublier", false) { a.known.edit().remove(id).apply(); a.tell("$n devra demander la prochaine fois"); build() }.also { if (first == null) first = it })
        c.addView(plain("Cet appareil s’appelle « ${a.name()} » sur le réseau" + (Link.address()?.let { ", à l’adresse $it." } ?: ". Il n’est pas connecté au Wi-Fi.")))
    }

    // ---- la musique qui continue

    private var miniId = 0L; private var resumeKey: ImageView? = null
    /** Quatre fois par seconde : le petit lecteur du téléphone, le bouton de la télé. */
    fun tick() {
        val t = a.heading()?.takeIf { it.audio || a.cast != null }
        if (tv) {
            if (t == null) { resumeKey?.let(rail::removeView); resumeKey = null; miniId = 0 }
            else {
                val k = resumeKey ?: ImageView(a).apply { scaleType = ImageView.ScaleType.CENTER_CROP; isFocusable = true; isClickable = true; clipToOutline = true; foreground = null; contentDescription = "Lecture en cours"; setOnClickListener { a.unfold() }; background = a.round(PICK, 6)
                    if (android.os.Build.VERSION.SDK_INT >= 26) defaultFocusHighlightEnabled = false
                    setOnFocusChangeListener { v, f -> v.foreground = if (f) android.graphics.drawable.GradientDrawable().apply { setStroke(dp(2.5), TINT); cornerRadius = dp(6).toFloat() } else null } }.also { resumeKey = it; rail.addView(it, square(36).apply { topMargin = dp(9) }); miniId = 0 }
                if (miniId != t.id) { miniId = t.id; lib.into(t, k) }
            }
            return
        }
        val m = mini ?: return
        if (t == null) { if (m.visibility != View.GONE) { m.visibility = View.GONE; miniId = 0 }; return }
        if (m.childCount == 0) {
            m.setPadding(dp(8), dp(8), dp(8), dp(8))
            m.addView(ImageView(a).apply { background = a.round(CARD, 6); clipToOutline = true; scaleType = ImageView.ScaleType.CENTER_CROP }, square(48))
            m.addView(box(2).apply { addView(text("", 15f, bold = true).one()); addView(text("", 13f, SOFT).one()); addView(SeekLine(a).apply { plain = true; tint = ACCENT }, wide(dp(6))) }, rest().apply { setMargins(dp(12), 0, dp(8), 0) })
            m.addView(a.flat(R.drawable.ic_pause, size = 28) { a.say(if (a.playing) "pause" else "play"); tick() }, square(48))
        }
        m.visibility = View.VISIBLE
        val c = m.getChildAt(1) as LinearLayout
        if (miniId != t.id) { miniId = t.id; lib.into(t, m.getChildAt(0) as ImageView); (c.getChildAt(0) as TextView).text = t.title }
        (c.getChildAt(1) as TextView).text = a.cast?.let { "Sur ${it.to.name}" } ?: a.told(); (c.getChildAt(2) as SeekLine).value = a.progress()
        (m.getChildAt(2) as ImageView).setImageDrawable(Sized(a.getDrawable(if (a.playing) R.drawable.ic_pause else R.drawable.ic_play)!!, dp(28)))
    }
}
