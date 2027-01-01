package io.github.dimitrimabom.rlc

import android.app.Activity
import android.app.UiModeManager
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.StateListDrawable
import android.media.AudioManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.widget.BaseAdapter
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import org.videolan.libvlc.util.VLCVideoLayout
import java.net.HttpURLConnection
import java.net.URL
import java.util.Locale
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.min
import kotlin.math.max
import kotlin.math.roundToInt


data class Song(val title: String, val length: Long, val audio: Boolean, val id: Long = 0)
data class Screen(val id: String, val name: String, val tv: Boolean, val on: Boolean, val ask: Boolean, val vol: Int)

/** Lit les fichiers de l'appareil, ou suit la lecture menée par un PC : le même écran dans les deux cas. */
class MainActivity : Activity(), Touched {
    private val ui = Handler(Looper.getMainLooper())
    val tv by lazy { when (getSharedPreferences("library", MODE_PRIVATE).getInt("mode", 0)) { 1 -> true; 2 -> false; else -> machine } }
    val machine by lazy { (getSystemService(Context.UI_MODE_SERVICE) as UiModeManager).currentModeType == Configuration.UI_MODE_TYPE_TELEVISION || packageManager.hasSystemFeature("android.software.leanback") }
    private lateinit var follow: Follow
    private lateinit var root: FrameLayout
    private lateinit var video: VLCVideoLayout
    lateinit var lib: Library
    lateinit var local: Local
    private lateinit var shelf: Shelf
    private lateinit var lines: SubText; private lateinit var subs: Subs
    /** Dans la bibliothèque ; faux quand le lecteur est à l'écran. */
    fun shelved() = media == null || folded
    private var folded = false           // la lecture continue pendant qu'on parcourt la bibliothèque
    private lateinit var layer: FrameLayout       // les commandes, refaites quand on passe d'une vidéo à une musique
    private lateinit var sheet: FrameLayout
    private lateinit var dim: View                // la luminosité réglée depuis le téléphone
    private lateinit var told: TextView
    private lateinit var wait: TextView
    private lateinit var question: FrameLayout
    private var reply: ArrayBlockingQueue<Boolean>? = null
    private var link: Link? = null
    var room: Room? = null; private set
    var cast: Cast? = null; private set          // la lecture d'ici se fait là-bas
    private var calling: Cast? = null             // invité, pas encore là
    private var phoned = false                    // celui qui mène est un téléphone
    private var net: WifiManager.MulticastLock? = null
    private var attached = false

    // ce que le PC a dit
    private var media: JSONObject? = null
    private var blind = false             // simple télécommande
    private var songs = listOf<Song>(); private var from = 0; private var index = -1; private var count = 0
    private var shuffle = false; private var repeat = false
    private var screens = listOf<Screen>(); private var scanning = false
    private var self = ""                 // mon adresse, telle que le PC la voit
    private var mine = 100                // le volume d'ici
    private var wave: FloatArray? = null

    private fun note(@Suppress("UNUSED_PARAMETER") t: String) {}

    override fun onCreate(b: Bundle?) {
        super.onCreate(b)
        live = this
        if (tv) registerReceiver(off, android.content.IntentFilter(android.content.Intent.ACTION_SCREEN_OFF))
        if (!tv) registerReceiver(dark, android.content.IntentFilter(android.content.Intent.ACTION_SCREEN_OFF).apply { addAction(android.content.Intent.ACTION_DREAMING_STARTED); addAction(android.content.Intent.ACTION_DREAMING_STOPPED); addAction(android.content.Intent.ACTION_SCREEN_ON) })
        note("ouverture · RLC ${packageManager.getPackageInfo(packageName, 0).versionName} · Android ${Build.VERSION.RELEASE} · ${Build.SUPPORTED_ABIS.joinToString()}")
        if (!tv) volumeControlStream = AudioManager.STREAM_MUSIC
        follow = Follow(this, ::note, { say(it) }, { loading() }, { local.ended() }, { local.length(it) })
        lib = Library(this) { shelf.refresh() }
        follow.extra = { val a = Subs.CODES[lib.audLang]; val t = Subs.CODES[lib.subLang]; listOfNotNull(a?.let { ":audio-language=" + it.joinToString(",") }, if (t == null) ":no-spu" else ":sub-language=" + t.joinToString(",")) }
        local = Local(lib, follow, { j -> (if (cast == null) j else cast?.pass(j))?.let(::hear) }, ::focus)
        local.halt = { (rest == -1).also { if (it) { rest = 0; tell("Minuterie : fin de la lecture") } } }
        night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        Skin.read(this)
        build()
        Fresh.turned = ::fresh; Fresh.told = ::tell
        known().getString("neuf", null)?.let { v -> if (v == packageManager.getPackageInfo(packageName, 0).versionName) { known().edit().remove("neuf").apply(); ui.postDelayed({ tell("RLC $v est installé") }, 900) } }
        if (b == null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) { given = lent(intent); cold = given != null }
        ui.post(beat)
    }

    override fun onStart() {
        super.onStart()
        front = true; ui.removeCallbacks(outside); pill.hide(); if (tv && room != null) focus(false)
        if (!attached) { follow.player.attachViews(video, null, true, false); attached = true }
        net = (applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager)?.createMulticastLock("rlc")?.apply { acquire() }
        val l = Link(name(), tv, ::ask) { o -> ui.post { enter(o) } }
        link = l
        if (!l.start()) note("port deja pris")
        if (media0()) shelf.enter()
        lib.start()
    }

    override fun onStop() {
        super.onStop()
        link?.stop(); link = null
        net?.release(); net = null
        reply?.offer(false)
        lib.stop()
        note("quitte l'ecran")
        front = false
        // une musique continue, une vidéo s'arrête ; et rien ne joue sur une télé éteinte
        val stay = if (tv) audio() && (playing || waiting) && (getSystemService(Context.POWER_SERVICE) as android.os.PowerManager).isInteractive else local.on && (audio() || cast != null)
        if (!stay) leave(null) else if (tv) { note("continue dehors"); if (room != null) focus(true); card(); calmAt = SystemClock.elapsedRealtime(); outside.run() }
        follow.after { ui.post { if (attached && link == null) { follow.player.detachViews(); attached = false } } }      // une fois VLC arrêté
    }

    private var front = false            // RLC est à l'écran
    private var calmAt = 0L
    private val pill by lazy { Pill(this) }
    /** Télé, une autre appli est à l'écran : la pastille, et tout s'arrête après dix minutes de pause. */
    private val outside = object : Runnable {
        override fun run() {
            if (front || media == null) return pill.hide()
            val on = playing || waiting; val t = SystemClock.elapsedRealtime()
            if (on) calmAt = t else if (t - calmAt > 600_000) { pill.hide(); return leave(null) }
            if (on && !Now.home && Saver.allowed(this@MainActivity)) pill.show(tuneName(), halo.art ?: halo.rings[0], halo.ground) else if (t - calmAt > 1500 || Now.home) pill.hide()
            ui.postDelayed(this, 400)
        }
    }
    private fun tuneName() = local.now?.title ?: media?.let { m -> m.optString("song").ifEmpty { m.optString("title") } } ?: ""
    // ---- un fichier prêté par une autre appli (« Lire avec »)

    private var given: Track? = null      // reçu, à lire dès que l'écran est là
    private var guest = false             // il est à l'écran : en sortir ramène à l'autre appli
    private var cold = false              // RLC n'a été ouvert que pour lui
    private fun lent(i: Intent): Track? {
        val u = i.data?.takeIf { i.action == Intent.ACTION_VIEW && it.scheme == "content" } ?: return null
        var name = u.lastPathSegment?.substringAfterLast('/') ?: "Vidéo"; var size = 0L
        runCatching { contentResolver.query(u, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME, android.provider.OpenableColumns.SIZE), null, null, null)?.use { q ->
            if (q.moveToFirst()) { q.getColumnIndex(android.provider.OpenableColumns.DISPLAY_NAME).let { k -> if (k >= 0) q.getString(k)?.takeIf(String::isNotBlank)?.let { name = it } }; q.getColumnIndex(android.provider.OpenableColumns.SIZE).let { k -> if (k >= 0) size = q.getLong(k) } }
        } }
        val kind = i.type ?: runCatching { contentResolver.getType(u) }.getOrNull() ?: ""
        note("prete par une autre appli · $kind · ${size / 1_000_000} Mo")
        return Track(u.toString().hashCode().toLong() or Long.MIN_VALUE, "/pret/$u", name, 0, kind.startsWith("audio/"), 0, size, u, link = u)
    }
    override fun onResume() { super.onResume(); if (wanting) { wanting = false; if (Build.VERSION.SDK_INT >= 26 && packageManager.canRequestPackageInstalls()) Fresh.install(this) }; val t = given ?: return; given = null; closeSheet(); play(listOf(t), 0); guest = true }
    /** Retour à l'appli qui a prêté le fichier. Une musique continue ; une vidéo s'arrête en quittant l'écran. */
    private fun depart() {
        guest = false
        val stay = audio() && follow.playing
        if (!stay) { local.save(true); follow.quiet() }
        if (cold && !stay || !moveTaskToBack(true)) finish()
    }

    override fun onNewIntent(i: Intent) { super.onNewIntent(i); given = lent(i); if (given != null) return; guest = false; cold = false; if (i.getBooleanExtra("player", false) && folded) unfold() }
    private fun handy() { Keep.act = { a -> if (a.startsWith("seek ")) aimAt(a.drop(5).toLong(), false) else if (a == "next") skip(1) else if (a == "prev") skip(-1) else say(a) } }

    override fun onDestroy() { super.onDestroy(); front = true; subs.close(); Fresh.turned = {}; Fresh.moved = null; ui.removeCallbacks(outside); pill.drop(); Now.clear(this); if (live === this) live = null; runCatching { unregisterReceiver(dark) }; runCatching { unregisterReceiver(off) }; calling?.close(); cast?.close(); local.stop(); Keep.act = null; Keep.hide(this); runCatching { unregisterReceiver(unplugged) }; lib.close(); fetching.shutdownNow(); ui.removeCallbacksAndMessages(null); follow.release() }

    fun name(): String = Settings.Global.getString(contentResolver, "device_name")?.takeIf { it.isNotBlank() } ?: Build.MODEL
    val known get() = getSharedPreferences("link", MODE_PRIVATE)

    // ---- rejoindre un PC

    /** Hors du fil de l'interface. Un appareil déjà accepté passe sans question. */
    private fun ask(o: Offer): Boolean {
        note("invitation")
        return known.contains(o.id) || run {
            val q = ArrayBlockingQueue<Boolean>(1)
            ui.post { reply?.offer(false); reply = q; prompt(o) }
            val r = q.poll(40, TimeUnit.SECONDS) ?: false
            ui.post { if (reply === q) { reply = null; asking(false) } }
            if (r) known.edit().putString(o.id, o.from).apply()
            r
        }
    }
    private fun enter(o: Offer) {
        note("accepte")
        leave(null)
        if (link == null) return
        lateinit var r: Room
        r = Room(o, { j -> ui.post { if (room === r) hear(j) } }, { ui.post { if (room === r) { note("ligne perdue"); leave("Connexion perdue avec ${o.from}.") } } })
        room = r; handy()
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        r.open()
        say(JSONObject().put("k", "hi").put("tv", tv).put("name", name()))
        tell("Connecté à ${o.from}")
    }
    fun leave(why: String?) {
        room?.let { it.send(JSONObject().put("k", "stop")); it.close() }
        room = null; local.stop()
        idle()
        why?.let(::tell)
    }
    /** Plus rien à lire : retour à la bibliothèque. */
    private fun idle() {
        soft(); shade(100)
        cast?.let { it.close(); cast = null; local.away = false; mine = 100; follow.volume(100) }
        media = null; blind = false; folded = false; guest = false; alone = false; screens = listOf(); songs = listOf(); goal = -1
        subs.shut(); follow.shut(); lib.rest(false, false); Keep.hide(this); Now.clear(this)
        if (room == null) window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        locked = false; light(-1f); hud.visibility = View.GONE; follow.fill(false)
        layer.removeAllViews(); layer.visibility = View.GONE; closeSheet(); wait.visibility = View.GONE; told.visibility = View.GONE
        browse()
    }
    private fun browse() {
        if (shelf.view.visibility != View.VISIBLE) soft()
        layer.visibility = View.GONE; shelf.view.visibility = View.VISIBLE
        turned = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        if (!tv) { requestedOrientation = turned; bars(true) }
        shelf.again()
    }
    /** Range le lecteur : une musique continue, une vidéo garde sa place. */
    private fun fold() { if (!audio() && cast == null) { local.stop(); idle() } else { folded = true; alone(false); soft(); layer.glide(0f, dp(90).toFloat(), 200).withEndAction { layer.translationY = 0f }; browse() } }
    fun unfold() { if (media == null) return; folded = false; soft(); arrive = true; shelf.view.visibility = View.GONE; if (!tv) bars(false); dress() }
    /** L'heure et la batterie du téléphone : visibles dans la bibliothèque, cachées pendant la lecture. */
    private fun bars(on: Boolean) { if (Build.VERSION.SDK_INT >= 30) window.insetsController?.let { if (on && !tv) { it.show(WindowInsets.Type.systemBars()); val k = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS; it.setSystemBarsAppearance(if (Skin.light) k else 0, k) } else { it.systemBarsBehavior = android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE; it.hide(WindowInsets.Type.systemBars()) } } }
    fun play(l: List<Track>, at: Int, from: Long = -1, mix: Boolean = false) {
        if (l.isEmpty()) return
        shelf.leave()
        if (room != null) leave(null)
        folded = false
        handy()
        dressed = ""      // la bibliothèque a rendu sa liberté à l'écran : on le refait
        local.start(l, at, from, mix)
        if (tv && l[at.coerceIn(l.indices)].audio && !Saver.allowed(this) && !known().getBoolean("pastille", false)) { known().edit().putBoolean("pastille", true).apply(); ui.postDelayed({ if (local.on && front && sheet.visibility != View.VISIBLE) pillSheet() }, 1200) }
        if (!tv && l[at.coerceIn(l.indices)].audio && lib.saver && !Saver.allowed(this) && !known().getBoolean("veille", false)) { known().edit().putBoolean("veille", true).apply(); ui.postDelayed({ if (local.on && sheet.visibility != View.VISIBLE) saverSheet() }, 1200) }
    }
    fun play1(l: List<Track>, at: Int) = play(l, at)
    val playing get() = follow.playing
    private fun known() = getSharedPreferences("me", MODE_PRIVATE)
    private fun pillSheet() {
        val b = openSheet("saver", false)
        b.addView(text("La musique continue hors de RLC", 20f, bold = true))
        b.addView(text("Son titre peut s’afficher dans un coin des autres applis. Android demande ton accord : active RLC dans la page qui s’ouvre.", 15f, SOFT).apply { setLineSpacing(0f, 1.2f) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        val yes = button("Autoriser", true) { closeSheet(); overlay() }
        b.addView(across().apply { addView(yes); addView(button("Plus tard", false) { closeSheet() }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(18) }) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(20) })
        loose(b); yes.isFocusableInTouchMode = true; yes.requestFocus()
    }
    fun overlay() { if (!Saver.ask(this)) tell("Cette télé ne propose pas ce réglage") }
    private fun saverSheet() {
        val b = openSheet("saver", false)
        b.addView(text("Écran de veille musical", 20f, bold = true))
        b.addView(text("Quand le téléphone s’éteint pendant une musique, sa pochette s’affiche en grand. Pour que ça marche aussi depuis une autre appli, Android demande ton accord : active RLC dans la page qui s’ouvre.", 15f, SOFT).apply { setLineSpacing(0f, 1.2f) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        b.addView(across().apply { addView(button("Autoriser", true) { closeSheet(); Saver.ask(this@MainActivity) }); addView(button("Plus tard", false) { closeSheet() }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(12) }) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(20) })
    }
    /** La bibliothèque a la main : ni lecture à l'écran, ni question posée. */
    fun media0() = (media == null || folded) && sheet.visibility != View.VISIBLE && question.visibility != View.VISIBLE
    override fun onRequestPermissionsResult(code: Int, p: Array<out String>, r: IntArray) { super.onRequestPermissionsResult(code, p, r); if (code == 3) { if (r.firstOrNull() == PackageManager.PERMISSION_GRANTED) doomed?.let(::wipe) } else shelf.answered() }

    // ---- supprimer un fichier

    private var doomed: Track? = null
    /** Android pose lui-même la question et garde le fichier 30 jours dans sa corbeille ; avant Android 11, c'est à nous de demander. */
    fun erase(t: Track) {
        doomed = t
        if (Build.VERSION.SDK_INT >= 30) {
            runCatching { startIntentSenderForResult(android.provider.MediaStore.createTrashRequest(contentResolver, listOf(t.uri), true).intentSender, 3, null, 0, 0, 0) }.onFailure { tell("Cet appareil ne permet pas de supprimer ce fichier") }
            return
        }
        val b = openSheet("erase", false)
        b.addView(text("Supprimer « ${t.title} » ?", 18f, bold = true)); b.addView(text("Le fichier sera effacé définitivement de cet appareil.", 14f, SOFT), LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        val no = button("Annuler", false) { closeSheet() }
        val yes = button("Supprimer", true) { closeSheet(); if (Build.VERSION.SDK_INT < 29 && checkSelfPermission(android.Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED) requestPermissions(arrayOf(android.Manifest.permission.WRITE_EXTERNAL_STORAGE), 3) else wipe(t) }
        b.addView(across().apply { addView(no); addView(yes, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(12) }) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(20) })
        if (tv) no.requestFocus()
    }
    private fun wipe(t: Track) {
        try { if (contentResolver.delete(t.uri, null, null) > 0) erased(t) else tell("Le fichier n’a pas pu être supprimé") }
        catch (e: SecurityException) {
            if (Build.VERSION.SDK_INT >= 29 && e is android.app.RecoverableSecurityException) startIntentSenderForResult(e.userAction.actionIntent.intentSender, 4, null, 0, 0, 0) else tell("Le fichier n’a pas pu être supprimé")
        }
    }
    private fun erased(t: Track) { doomed = null; local.gone(t); lib.forget(t); tell(if (t.audio) "Musique supprimée" else "Vidéo supprimée") }
    @Deprecated("Deprecated in Java") override fun onActivityResult(code: Int, result: Int, data: Intent?) {
        @Suppress("DEPRECATION") super.onActivityResult(code, result, data)
        val t = doomed ?: return
        if (result != RESULT_OK) { doomed = null; return }
        if (code == 3) erased(t) else if (code == 4) wipe(t)
    }
    fun heading(): Track? = local.now
    fun progress() = if (length() > 0) now().toFloat() / length() else 0f
    fun told() = "${short(now())} sur ${short(length())}"

    // une autre appli prend le son, ou les écouteurs se débranchent : on se met en pause
    private val heard = AudioManager.OnAudioFocusChangeListener { if (it == AudioManager.AUDIOFOCUS_LOSS || it == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) { if (cast == null && (local.on || tv && room != null && !front) && follow.playing) say("pause") } }
    private val unplugged = object : android.content.BroadcastReceiver() { override fun onReceive(c: Context?, i: android.content.Intent?) { if (cast == null && local.on && follow.playing) say("pause") } }
    private var listening = false
    /** Le téléphone s'éteint pendant une musique : l'écran de veille musical prend la place. Branché, il ne s'éteint pas : il lance l'écran de veille d'Android, que celui-ci remplace. */
    private val dark = object : android.content.BroadcastReceiver() {
        override fun onReceive(c: Context?, i: android.content.Intent?) {
            ui.removeCallbacks(veil)
            if (i?.action == android.content.Intent.ACTION_SCREEN_OFF || i?.action == android.content.Intent.ACTION_DREAMING_STARTED) { asleep = SystemClock.elapsedRealtime(); ui.postDelayed(veil, 300) }
        }
    }
    /** La télé s'éteint : la musique lancée dehors aussi. */
    private val off = object : android.content.BroadcastReceiver() { override fun onReceive(c: Context?, i: android.content.Intent?) { if (!front && media != null) leave(null) } }
    private var asleep = 0L
    /** Jamais avant le verrouillage : rallumer l'écran trop tôt laisserait le téléphone ouvert sous la pochette. */
    private val veil = object : Runnable {
        override fun run() {
            if (!lib.saver || Saver.up || tune() == null || !(playing || waiting)) return
            val k = getSystemService(KEYGUARD_SERVICE) as android.app.KeyguardManager
            if (k.isKeyguardLocked || !k.isDeviceSecure) Saver.show(this@MainActivity)
            else if (SystemClock.elapsedRealtime() - asleep < 600_000) ui.postDelayed(this, 300)
        }
    }
    fun tune(): Track? = local.now?.takeIf { it.audio }
    val waiting get() = follow.held || goal >= 0
    val look get() = halo
    companion object {
        val SPEEDS = listOf(0.75f, 1f, 1.25f, 1.5f, 2f); val NAPS = listOf(0, 15, 30, 45, 60, -1); val JUMPS = listOf(5, 10, 15, 30, 60)
        val SIZES = listOf(0.8f, 1f, 1.3f, 1.65f); val HUES = intArrayOf(Color.WHITE, 0xFFFFE600.toInt(), 0xFF00FF00.toInt(), 0xFF00FFFF.toInt(), 0xFFB8B8B8.toInt())
        var live: MainActivity? = null; private set }
    @Suppress("DEPRECATION") private fun focus(on: Boolean) {
        if (on && cast == null) sound.requestAudioFocus(heard, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN) else sound.abandonAudioFocus(heard)
        if (on && !listening) { listening = true; registerReceiver(unplugged, android.content.IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)) }
    }
    /** Les commandes de la musique hors de RLC : notification, écran verrouillé, écouteurs. */
    private fun card() {
        val t = local.now; if (t == null && !(tv && room != null)) return
        if (!audio() && cast == null) { Keep.hide(this); Now.clear(this); return }
        val by = cast?.let { "Sur ${it.to.name}" } ?: t?.artist ?: media?.optString("artist") ?: ""
        Keep.show(this, tuneName(), by, halo.art, follow.playing, now(), length())
        if (tv) Now.tell(this, tuneName(), by, playing || waiting, halo.art ?: halo.rings[0], halo.ground, now(), length())
    }

    fun say(j: JSONObject) { room?.send(j) ?: local.hear(j) }
    fun say(k: String) = say(JSONObject().put("k", k))

    private fun hear(j: JSONObject) {
        when (j.optString("k")) {
            "hi" -> { self = j.optString("you"); phoned = j.optBoolean("phone") }
            "media" -> { open(j); if (local.on && cast == null && !audio()) local.now?.let { subs.open(it, lib.subLang) } else subs.shut() }
            "idle" -> { val g = guest; if (g && !audio()) depart() else { idle(); if (g) depart() } }
            "clock" -> {
                if (media == null || j.optInt("n") != media?.optInt("n")) return
                follow.clock(j)
                if (j.has("len")) media?.put("len", j.getLong("len"))
                val by = j.optString("by")
                if (j.has("news") && by != name()) news(by, j.getString("news"))
                face(); if (local.on || tv && room != null) card()
            }
            "queue" -> {
                val l = j.getJSONArray("list")
                songs = List(l.length()) { i -> l.getJSONArray(i).let { Song(it.getString(0), it.getLong(1), it.getBoolean(2), it.optLong(3)) } }
                val was = index
                from = j.optInt("from"); index = if (j.isNull("i")) -1 else j.optInt("i"); count = j.optInt("all"); shuffle = j.optBoolean("shuffle"); repeat = j.optBoolean("repeat")
                if (goal >= 0 && (index == goal || SystemClock.elapsedRealtime() - asked > 4000)) goal = -1
                queued(); if (was != index) toCurrent(); face()
                if (local.on && wave != null) ready()
            }
            "screens" -> {
                val l = j.getJSONArray("list")
                screens = List(l.length()) { i -> l.getJSONObject(i).let { Screen(it.getString("id"), it.getString("name"), it.optBoolean("tv"), it.optBoolean("on"), it.optBoolean("ask"), it.optInt("vol")) } }
                scanning = j.optBoolean("scan")
                if (sheet.tag == "screens") screenSheet()
                face()
            }
            "art" -> if (j.optInt("n") == media?.optInt("n")) media?.let { it.put("ring", false); picture(it, true) }
            "wave" -> if (j.optInt("n") == media?.optInt("n")) { wave = floats(j.getJSONArray("list")); if (goal < 0) sound(); beat(j.optString("beat"), j.optDouble("fps", 30.0)) }
            "vol" -> { mine = j.optInt("v", 100); follow.volume(mine); face() }
            "light" -> shade(j.optInt("v", 100))
            "note" -> tell(j.optString("t"))
            "found" -> { val l = j.getJSONArray("list"); found = List(l.length()) { i -> l.getJSONArray(i).let { Song(it.getString(0), it.getLong(1), it.getBoolean(2), it.optLong(3)) } }; foundRows?.notifyDataSetChanged() }
            "blind" -> { blind = true; if (folded) return; follow.shut(); rest(); media?.let { dress() } }
            "bye" -> { room?.close(); room = null; leave(null) }
        }
    }
    private fun floats(l: JSONArray) = FloatArray(l.length()) { l.optInt(it) / 100f }

    private fun open(m: JSONObject) {
        val again = media?.optInt("n") == m.optInt("n")
        media = m
        if (tv && !front && !audio()) return leave(null)      // une vidéo que personne ne voit
        if (!again) { wave = m.optJSONArray("wave")?.let(::floats); picture(m); beat(m.optString("beat"), m.optDouble("fps", 30.0)) }
        blind = !m.optBoolean("see", true)
        // une musique sur le téléphone laisse l'écran s'éteindre
        if (tv || !audio() && cast == null || room != null) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (!folded) { if (shelf.view.visibility == View.VISIBLE) { soft(); arrive = true }; shelf.view.visibility = View.GONE; if (!tv) bars(false) }
        if (blind) { follow.shut(); rest() } else follow.open(if (m.has("url")) m.getString("url") else "http://${room?.offer?.host}:${m.getInt("port")}${m.getString("path")}", m)
        // le même écran : on change le titre et l'image, la télécommande reste où elle est
        if (folded && !audio() && cast == null) unfold()
        else if (folded) shelf.tick()
        else if (kind() != dressed || layer.childCount == 0) { dress(); show(true) } else { closeName(); sound(); face(); if (!alone && !m.optBoolean("round")) show(false) }
        loading()
    }
    /** La barre d'une musique : un trait qui file tant que sa forme n'est pas mesurée en entier, puis la forme. */
    private fun sound() { bar?.let { it.song = audio(); it.wave = if (audio()) wave else null } }
    private var dressed = ""
    private fun kind() = "${audio()} $blind ${room != null} ${cast != null}"
    private var titled: TextView? = null
    private fun closeName() { val m = media ?: return; titled?.text = songs.getOrNull(goal - from)?.takeIf { goal >= 0 }?.title ?: if (audio()) song(m) else m.optString("title") }
    /** [swap] : la pochette arrive après coup ; le dessin reste jusqu'à ce qu'elle soit là. */
    private fun picture(m: JSONObject, swap: Boolean = false) {
        if (m.optBoolean("own")) return portrait(m.getInt("n"))
        val l = Look(runCatching { Color.parseColor(m.optString("ground")) }.getOrDefault(0xFF0B2A33.toInt()), m.optBoolean("ring"))
        if (!swap) { halo = l; cover?.look = l }
        if (!m.optBoolean("audio") || !m.has("art")) return
        val (u, n) = "http://${room?.offer?.host}:${m.getInt("port")}${m.getString("art")}" to m.getInt("n")
        // d'abord l'image, puis sa lumière, puis les dessins qui s'ouvrent avec le son
        val parts = listOf("", "/glow") + if (l.ring) (0..9).map { "/r$it" } else listOf("/back")
        thread(isDaemon = true) {
            for (p in parts) {
                if (media?.optInt("n") != n) return@thread
                val b = fetch(u + p) ?: continue
                ui.post { if (media?.optInt("n") != n) return@post; if (swap && p == "") { halo = l; cover?.look = l }; when { p == "" -> l.art = b; p == "/glow" -> l.glow = b; p == "/back" -> l.back = b; else -> l.rings[p.drop(2).toInt()] = b }; cover?.invalidate(); if (tv && (p == "" || p == "/r0")) card() }
            }
        }
    }
    /** Pour un fichier d'ici, tout est calculé sur place. */
    private fun portrait(n: Int) {
        val t = local.now ?: return
        beats = FloatArray(0)
        val l = Look(Art.ground(t.file), true); halo = l; cover?.look = l
        val waiting = readying?.takeIf { it.first == t.path }?.second
        if (waiting == null) readying = null      // un autre titre que prévu : la préparation en cours s'arrête
        if (!t.audio) return
        val same = { media?.optInt("n") == n }
        val place = Pulse.place(cacheDir, t)
        fun heard(b: FloatArray, w: FloatArray?) { ui.post { if (same()) { if (b.isNotEmpty()) beats = b; beatRate = Pulse.FPS.toFloat(); if (w != null) { wave = w; cast?.wave(n, b, w); if (goal < 0) sound(); ready() }; cover?.invalidate() } } }
        thread(isDaemon = true, priority = Thread.MIN_PRIORITY) {
            fun put(f: () -> Unit) { ui.post { if (same()) { f(); cover?.invalidate() } } }
            var known = Pulse.kept(place)?.also { heard(it.first, it.second) }
            val a = lib.sleeve(t, 700)
            if (a != null) {
                val k = Look(l.ground, false); k.art = a; put { halo = k; cover?.look = k; card() }
                val g = Art.glow(a, 1f); put { k.glow = g }; val b = Art.back(a); put { k.back = b }
            } else {
                val f = Art.draw(t.file, true, 560, 0f, false); put { l.rings[0] = f }
                val g = Art.glow(f, 2.2f); put { l.glow = g }
                for (i in 1..9) { if (!same()) return@thread; val b = Art.draw(t.file, true, 560, i / 9f, false); put { l.rings[i] = b } }
            }
            if (known != null) return@thread
            waiting?.join(); known = Pulse.kept(place)
            if (known != null) return@thread heard(known.first, known.second)
            android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_LESS_FAVORABLE)      // on l'attend à l'écran
            Pulse.hear(source(t), place, same, ::heard)
        }
    }
    private fun source(t: Track): (android.media.MediaExtractor) -> Unit = { x -> if (t.link != null) x.setDataSource(this, t.link, null) else x.setDataSource(t.path) }
    /** Le titre suivant se mesure pendant que celui-ci joue : sa barre sera là dès qu'il commence. */
    @Volatile private var readying: Pair<String, Thread>? = null
    private fun ready() {
        val t = local.next
        if (t == null || !t.audio) { readying = null; return }
        if (readying?.first == t.path) return
        val place = Pulse.place(cacheDir, t)
        val work = thread(start = false, isDaemon = true, priority = Thread.MIN_PRIORITY) { if (!place.isFile) Pulse.hear(source(t), place, { readying?.second === Thread.currentThread() }) { _, _ -> } }
        readying = t.path to work; work.start()
    }
    private fun fetch(u: String): Bitmap? = runCatching { (URL(u).openConnection() as HttpURLConnection).run { connectTimeout = 4000; readTimeout = 8000; inputStream.use(BitmapFactory::decodeStream) } }.getOrNull()
    private var halo = Look(0xFF0B2A33.toInt(), true)
    private var beats = FloatArray(0); private var beatRate = 30f
    private fun beat(s: String, fps: Double) { beats = FloatArray(s.length) { ((s[it] - '0') / 60f).coerceIn(0f, 1f) }; beatRate = fps.toFloat() }
    /** Force des basses et du reste, maintenant ; rien quand la lecture est arrêtée. */
    fun pulse(out: FloatArray): Boolean {
        val on = follow.playing && goal < 0 && (blind || follow.ready)
        val x = follow.want() / 1000f * beatRate; val i = x.toInt()
        if (!on || i < 0 || i * 2 + 3 >= beats.size) { out[0] = 0f; out[1] = 0f; return on }
        for (k in 0..1) out[k] = beats[i * 2 + k] + (beats[i * 2 + 2 + k] - beats[i * 2 + k]) * (x - i)
        return on
    }
    private val thumbs = android.util.LruCache<Long, Bitmap>(300)
    private val fetching = java.util.concurrent.Executors.newFixedThreadPool(2)
    private fun thumb(s: Song, v: ImageView) {
        if (room == null) return lib.into(s.id, v)
        v.tag = s.id
        val known = thumbs.get(s.id)
        if (known != null) { v.setImageBitmap(known); return }
        v.setImageDrawable(null)
        val o = room?.offer ?: return
        if (s.id == 0L) return
        fetching.execute { val b = if (v.tag == s.id && thumbs.get(s.id) == null) fetch("http://${o.host}:${o.port}/${o.key}/thumb/${s.id}") else null; ui.post { if (b != null) thumbs.put(s.id, b); if (v.tag == s.id) thumbs.get(s.id)?.let(v::setImageBitmap) } }
    }

    // ---- suivant, précédent : l'écran change tout de suite, le PC suit

    private var goal = -1; private var asked = 0L
    private val go = Runnable { if (goal >= 0) say(JSONObject().put("k", "pick").put("i", goal)) }
    private fun skip(d: Int) {
        val at = (if (goal >= 0) goal else index) + d
        val to = if (repeat && count > 0) Math.floorMod(at, count) else at
        if (index < 0 || songs.getOrNull(to - from) == null) { if (index < 0 || to in 0 until count) say(if (d > 0) "next" else "prev"); return }
        choose(to)
    }
    /** Le premier appui part aussitôt ; ceux qui le suivent de près n'en font qu'un, vers le dernier titre visé. */
    private fun choose(to: Int) {
        val t = SystemClock.elapsedRealtime(); val quick = t - asked < 700
        goal = to; asked = t; aim = -1
        follow.quiet()
        closeName(); bar?.wave = null; bar?.value = 0f
        ui.removeCallbacks(go); ui.postDelayed(go, if (quick) 280 else 0)
        ui.postDelayed({ if (goal >= 0 && SystemClock.elapsedRealtime() - asked >= 4000) { goal = -1; closeName(); sound(); queued(); face() } }, 4100)
        queued(); toCurrent(); face(); show(false)
    }
    private fun current() = (if (goal >= 0) goal else index) - from

    // ---- ce que disent les autres appareils

    private fun news(by: String, w: String) = tell("$by : " + when (w) { "play" -> "lecture"; "pause" -> "pause"; else -> (if (w.startsWith("-")) "− " else "+ ") + w.trimStart('-') + " s" })
    private val hush = Runnable { told.visibility = View.GONE }
    fun tell(t: String) { told.text = t; told.visibility = View.VISIBLE; ui.removeCallbacks(hush); ui.postDelayed(hush, 2600); if (audio().not()) show(false) }
    private var told10 = -1
    private val late = Runnable { if (!folded && follow.n > 0 && !follow.ready) wait.visibility = View.VISIBLE }
    private fun rest() { val f = follow.n > 0 && !audio(); lib.rest(follow.n > 0 && !follow.ready && !follow.failed && local.on, f) }
    private fun loading() {
        rest()
        val p = follow.percent.toInt()
        if (p / 10 != told10) { told10 = p / 10; if (!follow.ready) note("chargement $p") }
        wait.text = when { follow.failed -> if (local.now?.link != null) "RLC ne sait pas lire ce fichier.\nAppuie sur Retour pour revenir en arrière." else if (local.on) "Ce fichier ne peut pas être lu ici." else if (phoned) "Lecture impossible.\nVérifie que RLC est ouvert sur le téléphone." else "Lecture impossible.\nVérifie que RLC est ouvert sur le PC et que Windows l’autorise sur le réseau."; p < 1 -> "Ouverture…"; else -> "Chargement… $p %" }
        // une musique change sans panneau au milieu de l'écran : le titre suffit, sauf si ça dure
        ui.removeCallbacks(late)
        if ((audio() || local.on) && !follow.failed && follow.n > 0 && (!follow.ready || p < 100)) { if (wait.visibility != View.VISIBLE) ui.postDelayed(late, 1500); return }
        wait.visibility = if (!folded && follow.n > 0 && (follow.failed || !follow.ready || p < 100)) View.VISIBLE else View.GONE
    }

    // ---- commandes

    private fun audio() = media?.optBoolean("audio") == true
    private fun remote() = audio() || blind
    private var aim = -1L
    private val jump = Runnable { val t = aim; if (t >= 0) say(JSONObject().put("k", "seek").put("to", t)); ui.postDelayed({ if (aim == t) aim = -1 }, 700) }
    private fun length() = songs.getOrNull(goal - from)?.takeIf { goal >= 0 }?.length ?: media?.optLong("len") ?: 0
    private fun now() = (if (goal >= 0) 0 else if (aim >= 0) aim else follow.want()).coerceIn(0, length().coerceAtLeast(1))
    private fun aimAt(t: Long, bars: Boolean = true) { aim = t.coerceIn(0, (length() - 1000).coerceAtLeast(0)); ui.removeCallbacks(jump); ui.postDelayed(jump, 220); face(); if (bars) show(false) }      // des appuis qui se suivent font un seul saut
    private fun hop(ms: Long) = aimAt(now() + ms)
    /** L'icône du saut dit le nombre de secondes choisi dans les réglages. */
    private fun leap(v: ImageView, back: Boolean) { if (lib.jump != 15_000L) v.setImageDrawable(Sized(Leap(getDrawable(if (back) R.drawable.ic_leap_back else R.drawable.ic_leap_front)!!, "${lib.jump / 1000}", font(true)), dp(v.tag as Int))) }
    private fun toggle() { say(if (follow.playing || local.on && follow.held) "pause" else "play"); show(false) }
    /** Retour : un téléphone qui regarde devient télécommande si un autre appareil joue ; sinon on quitte. */
    private fun back() {
        if (locked) return lock(false)
        if (sheet.visibility == View.VISIBLE) return closeSheet()
        if (guest && follow.failed) return depart()
        // télé : d'abord l'image seule, puis on quitte
        if (tv && !remote() && layer.visibility == View.VISIBLE) { clear(); return }
        if (tv && remote() && queueOpen && !alone) return queueColumn(false)
        if (remote() && alone != tv) return alone(tv)
        if (!tv && !blind && !audio() && screens.count { it.on } > 1) return say(JSONObject().put("k", "see").put("on", false))
        if (guest && cast == null) depart() else if (local.on) fold() else leave(null)
    }

    override fun dispatchKeyEvent(e: KeyEvent): Boolean {
        val down = e.action == KeyEvent.ACTION_DOWN
        if (down && e.repeatCount == 0) note("touche ${KeyEvent.keyCodeToString(e.keyCode)}")
        if (question.visibility == View.VISIBLE) {
            // quoi qu'il arrive, un appui ne va jamais à ce qui est derrière la question
            if (e.keyCode != KeyEvent.KEYCODE_BACK && !question.hasFocus()) { if (down) (question.tag as? View)?.requestFocus(); return true }
            if (e.keyCode == KeyEvent.KEYCODE_BACK) { if (!down) reply(false); return true }
            return super.dispatchKeyEvent(e)
        }
        // la lecture est sur la télé : les touches de volume règlent la télé
        if (cast != null && (e.keyCode == KeyEvent.KEYCODE_VOLUME_UP || e.keyCode == KeyEvent.KEYCODE_VOLUME_DOWN)) {
            if (down) { val v = (mine + if (e.keyCode == KeyEvent.KEYCODE_VOLUME_UP) 5 else -5).coerceIn(0, 100); say(JSONObject().put("k", "vol").put("v", v)); sign(if (v > 0) R.drawable.ic_volume_high else R.drawable.ic_volume_mute, "$v %", v / 100f) }
            return true
        }
        val shelved = media == null || folded
        if (down && shelved && e.keyCode in KeyEvent.KEYCODE_DPAD_UP..KeyEvent.KEYCODE_DPAD_CENTER) shelf.moved = true
        if (e.keyCode == KeyEvent.KEYCODE_BACK || e.keyCode == KeyEvent.KEYCODE_ESCAPE) { if (!down) { if (sheet.visibility == View.VISIBLE) closeSheet() else if (!shelved) back() else if (!shelf.back()) { if (folded && (!tv || audio())) moveTaskToBack(true) else finish() } }; return true }
        if (media == null || folded && e.keyCode !in MEDIA) return super.dispatchKeyEvent(e) || down && media0() && e.keyCode in KeyEvent.KEYCODE_DPAD_UP..KeyEvent.KEYCODE_DPAD_RIGHT && shelf.steer(e.keyCode)
        when (e.keyCode) {
            KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE -> if (down && e.repeatCount == 0) toggle()
            KeyEvent.KEYCODE_MEDIA_PLAY -> if (down) say("play")
            KeyEvent.KEYCODE_MEDIA_PAUSE -> if (down) say("pause")
            KeyEvent.KEYCODE_MEDIA_STOP -> if (!down) { if (guest && !audio()) depart() else if (local.on) { local.stop(); idle() } else leave(null) }
            KeyEvent.KEYCODE_MEDIA_NEXT -> if (down) skip(1)
            KeyEvent.KEYCODE_MEDIA_PREVIOUS -> if (down) skip(-1)
            KeyEvent.KEYCODE_MEDIA_REWIND -> if (down) hop(-lib.jump)
            KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> if (down) hop(lib.jump)
            else -> {
                // une vidéo : la télécommande agit tout de suite ; haut ou bas mène aux boutons
                if (tv && !remote() && sheet.visibility != View.VISIBLE && !steering) when (e.keyCode) {
                    KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE -> { if (down && e.repeatCount == 0) toggle(); return true }
                    KeyEvent.KEYCODE_DPAD_LEFT -> { if (down) hop(-lib.jump); return true }
                    KeyEvent.KEYCODE_DPAD_RIGHT -> { if (down) hop(lib.jump); return true }
                    KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN -> { if (down && e.repeatCount == 0) { steering = true; show(false); playButton?.requestFocus() }; return true }
                }
                // la pochette seule : la première touche ramène les commandes, sans rien faire d'autre
                if (tv && alone && sheet.visibility != View.VISIBLE) { if (down && e.repeatCount == 0) show(false); return true }
                if (down) show(false)
                return super.dispatchKeyEvent(e)
            }
        }
        return true
    }

    // ---- l'écran de lecture

    private var steering = false          // les boutons ont la main
    private var playButton: ImageView? = null
    private var bar: SeekLine? = null
    private var clockNow: TextView? = null; private var clockAll: TextView? = null
    private var beside: TextView? = null; private var besideIcon: ImageView? = null
    private var line2: TextView? = null; private var coming: TextView? = null
    private var loud: TextView? = null; private var loudIcon: ImageView? = null; private var loudBar: SeekLine? = null
    private var cover: Cover? = null
    private var shuffleButton: ImageView? = null; private var repeatButton: ImageView? = null; private var loopButton: ImageView? = null
    private var queueRows: Rows? = null; private var queueList: ListView? = null
    private val hide: Runnable = Runnable {
        if (media == null || folded) return@Runnable
        if (sheet.visibility == View.VISIBLE || !follow.playing) again()
        else if (!remote()) { soft(); layer.visibility = View.GONE; steering = false } else if (tv) alone(true)
    }
    private fun again() { ui.removeCallbacks(hide); if (!remote() || tv) ui.postDelayed(hide, if (remote()) 7000 else 4500) }
    private var alone = false            // la pochette seule, sur tout l'écran
    private var queueOpen = false        // télé : la file à côté de la pochette
    private var chrome = listOf<View>(); private var column = listOf<View>()
    private fun alone(on: Boolean) {
        if (alone == on) return
        alone = on
        if (!remote() || cover == null) return
        reshape()
        cover?.alone = on
        for (v in chrome) v.visibility = if (on) View.GONE else View.VISIBLE
        for (v in column) v.visibility = if (on || !queueOpen) View.GONE else View.VISIBLE
        if (tv) { if (!on) playButton?.requestFocus() }
        else {
            val all = layer.getChildAt(0) as? LinearLayout ?: return
            if (on) all.setPadding(0, 0, 0, 0) else all.setPadding(dp(20), dp(40), dp(20), dp(28))
            cover?.layoutParams = if (on) FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT) else FrameLayout.LayoutParams(side(), side(), Gravity.CENTER)
            requestedOrientation = if (on) ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED else ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        }
    }
    private fun side() = minOf(dp(300), minOf(resources.displayMetrics.widthPixels, resources.displayMetrics.heightPixels) - dp(60))
    private fun queueColumn(on: Boolean) { reshape(); queueOpen = on; for (v in column) v.visibility = if (on) View.VISIBLE else View.GONE; if (on) queueList?.let { it.post { toCurrent(true); it.requestFocus() } } else playButton?.requestFocus(); again() }
    private fun show(first: Boolean) {
        if (media == null || folded) return
        if (first) steering = false
        if (layer.visibility != View.VISIBLE) soft()
        layer.visibility = View.VISIBLE
        if (tv && alone) alone(false)
        again()
    }
    // ---- la minuterie de sommeil et la vitesse

    var rest = 0; private set            // en minutes ; -1 : à la fin de la vidéo
    private var restAt = 0L
    fun sleepIn(m: Int) { rest = m; restAt = SystemClock.elapsedRealtime() + m * 60_000L }
    private fun nap() {
        if (rest <= 0 || SystemClock.elapsedRealtime() < restAt) return
        rest = 0
        if (media != null && (playing || waiting)) { say("pause"); if (local.on) local.save(true); tell("Minuterie : lecture arrêtée") }
        if (shelved()) shelf.stale()
    }
    fun paceSheet() {
        val box = openSheet("pace", false); (box.background as? GradientDrawable)?.setColor(if (tv) 0xF20E0E0E.toInt() else GROUND)
        val c = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; if (tv) setPadding(dp(8), dp(8), dp(8), dp(8)) }
        box.addView(android.widget.ScrollView(this).apply { isVerticalScrollBarEnabled = false; isFocusable = false; clipToPadding = false; addView(c) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        fun put(v: View, top: Int) = c.addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(top) })
        if (local.on && !audio()) { put(text("Vitesse", if (tv) 17f else 19f, bold = true), 0); put(seg(SPEEDS.map(::pace), SPEEDS.indexOf(local.rate)) { say(JSONObject().put("k", "rate").put("v", SPEEDS[it].toDouble())); closeSheet() }, 10) }
        put(text("Minuterie de sommeil", if (tv) 17f else 19f, bold = true), if (c.childCount > 0) 18 else 0)
        var at: View? = null
        for ((i, m) in NAPS.withIndex()) put(row(napName(m), mark = m == rest) { sleepIn(m); closeSheet(); if (m != 0) tell(if (m < 0) "RLC s’arrêtera à la fin de la vidéo" else "RLC s’arrêtera dans ${napName(m)}") }.also { if (m == rest) at = it }, if (i == 0) 10 else 7)
        put(text("À l’heure dite, la lecture s’arrête et ta place est gardée.", if (tv) 12f else 14f, SOFT).apply { setLineSpacing(0f, 1.3f) }, 10)
        loose(box); if (tv) at?.let { it.isFocusableInTouchMode = true; it.requestFocus() }
    }
    fun napName(m: Int) = when (m) { 0 -> "Jamais"; -1 -> "À la fin de la vidéo"; 60 -> "1 heure"; else -> "$m minutes" }
    fun pace(r: Float) = if (r % 1f == 0f) "${r.toInt()}" else "$r".replace('.', ',')

    // ---- les sous-titres

    fun dressLines(v: TextView, h: Int) { v.setTextColor(HUES[lib.subHue.coerceIn(HUES.indices)]); v.setTextSize(android.util.TypedValue.COMPLEX_UNIT_PX, maxOf(h * 0.04f, dp(15).toFloat()) * SIZES[lib.subSize.coerceIn(SIZES.indices)]) }
    private fun spoken(t: String) { lines.visibility = if (t.isEmpty()) View.GONE else View.VISIBLE; if (t.isNotEmpty()) { dressLines(lines, minOf(root.height, root.width * 9 / 16)); lines.text = t; lift() } }
    /** Au-dessus des commandes quand elles sont là ; téléphone debout, sous l'image. */
    private fun lift() {
        if (lines.visibility != View.VISIBLE) return
        val low = if (layer.visibility == View.VISIBLE && layer.childCount > 0) (0 until layer.childCount).map(layer::getChildAt).filter { (it.layoutParams as? FrameLayout.LayoutParams)?.gravity == Gravity.BOTTOM }.maxOfOrNull { it.height } ?: 0 else 0
        val under = ((root.height - root.width * 9 / 16) / 2).coerceAtLeast(0)
        lines.translationY = -maxOf(low, under).toFloat()
    }

    // ---- les lignes des réglages

    fun seg(l: List<String>, at: Int, pick: (Int) -> Unit) = across().apply {
        l.forEachIndexed { i, t -> addView(text(t, if (tv) 12.5f else 15f, if (i == at) TEXT else TITLE, true).one().apply { gravity = Gravity.CENTER; isFocusable = true; isClickable = true; lit(this, if (i == at) DIM else BAR, if (tv) 6 else 10); setOnClickListener { pick(i) } }, LinearLayout.LayoutParams(0, dp(if (tv) 38 else 48), 1f).apply { if (i > 0) marginStart = dp(if (tv) 7 else 8) }) }
    }
    /** Un réglage : son nom, sa valeur ou son interrupteur. Télé : la valeur à droite ; téléphone : dessous. */
    fun row(name: String, value: String = "", icon: Int? = null, on: Boolean? = null, mark: Boolean? = null, more: Boolean = on == null && mark == null, sub: String = "", hue: Int? = GREY, act: () -> Unit) = across().apply {
        isFocusable = true; isClickable = true; minimumHeight = dp(if (tv) 42 else 60); setPadding(dp(14), dp(if (tv) 5 else 8), dp(14), dp(if (tv) 5 else 8)); lit(this, BAR, if (tv) 6 else 10); setOnClickListener { act() }
        icon?.let { addView(ImageView(context).apply { setImageResource(it); colorFilter = if (hue == null) Skin.duo() else android.graphics.PorterDuffColorFilter(hue, android.graphics.PorterDuff.Mode.SRC_IN) }, LinearLayout.LayoutParams(dp(if (tv) 18 else 26), dp(if (tv) 18 else 26)).apply { marginEnd = dp(if (tv) 10 else 14) }) }
        val under = sub.ifEmpty { if (tv) "" else value }
        addView(LinearLayout(context).apply { orientation = LinearLayout.VERTICAL; addView(text(name, if (tv) 13.5f else 16f, TITLE, true).one()); if (under.isNotEmpty()) addView(text(under, if (tv) 12f else 14f, SOFT).apply { maxLines = 2 }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(2) }) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        if (tv && value.isNotEmpty()) addView(text(value, 12.5f, SOFT).one(), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(10) })
        if (on != null) addView(Toggle(context, on, if (tv) 1f else 1.44f), LinearLayout.LayoutParams(dp(if (tv) 35 else 50), dp(if (tv) 19 else 27)).apply { marginStart = dp(10) })
        else if (more || mark == true) addView(ImageView(context).apply { setImageResource(if (mark == true) R.drawable.ic_check else R.drawable.ic_chevron_right); setColorFilter(if (mark == true) TINT else GREY) }, LinearLayout.LayoutParams(dp(if (tv) 16 else 22), dp(if (tv) 16 else 22)).apply { marginStart = dp(7) })
    }
    fun pickSheet(title: String, l: List<String>, at: Int, pick: (Int) -> Unit) {
        val box = openSheet("choice", false); (box.background as? GradientDrawable)?.setColor(GROUND)
        box.addView(text(title, if (tv) 17f else 19f, bold = true))
        val c = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; if (tv) setPadding(dp(8), dp(4), dp(8), dp(8)) }
        box.addView(android.widget.ScrollView(this).apply { isVerticalScrollBarEnabled = false; isFocusable = false; clipToPadding = false; addView(c) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        var cur: View? = null
        l.forEachIndexed { i, t -> c.addView(row(t, mark = i == at) { closeSheet(); pick(i) }.also { if (i == at || cur == null) cur = it }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(if (tv) 7 else 8) }) }
        loose(box); if (tv) cur?.let { it.isFocusableInTouchMode = true; it.requestFocus() }
    }
    fun noteSheet(title: String, t: String) { val b = openSheet("notes", false); b.addView(text(title, 20f, bold = true)); b.addView(text(t, 15f, SOFT).apply { setLineSpacing(0f, 1.3f) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) }) }
    fun wipeSheet() {
        val b = openSheet("erase", false)
        b.addView(text("Effacer l’historique ?", 18f, bold = true)); b.addView(text("La liste de ce que tu as lu et l’endroit où tu t’es arrêté seront oubliés. Tes vidéos et tes musiques ne sont pas touchées.", 14f, SOFT).apply { setLineSpacing(0f, 1.3f) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        val no = button("Annuler", false) { closeSheet() }; val yes = button("Effacer", true) { closeSheet(); lib.wipe(); tell("Historique effacé") }
        b.addView(across().apply { addView(no); addView(yes, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(if (tv) 18 else 12) }) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(20) })
        loose(b); if (tv) { no.isFocusableInTouchMode = true; no.requestFocus() }
    }
    /** Les couleurs ont changé : la bibliothèque se refait, au même endroit. */
    fun reskin() {
        Skin.read(this)
        val o = shelf; val k = root.indexOfChild(o.view); val was = o.view.visibility
        root.removeViewAt(k); shelf = Shelf(this); shelf.view.visibility = was; root.addView(shelf.view, k); shelf.view.requestApplyInsets()
        shelf.restore(o); if (shelved()) bars(true)
    }

    // ---- la mise à jour

    private var offered = false; private var wanting = false
    private fun fresh() { if (shelved()) shelf.stale(); if (Fresh.at != Fresh.At.READY) offered = false else if (!offered && shelved() && front) freshBox() }
    fun freshBox() {
        offered = true
        val box = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; background = round(BAR, 9); setPadding(dp(28), dp(26), dp(28), dp(26)) }
        box.addView(ImageView(this).apply { setImageResource(R.drawable.mark); setColorFilter(TINT) }, LinearLayout.LayoutParams(dp(if (tv) 36 else 44), dp(if (tv) 36 else 44)))
        box.addView(text("RLC ${Fresh.version} est prête", 20f, bold = true), LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(12) })
        box.addView(text("Android va te demander de confirmer l’installation. Choisis « Installer » : tes vidéos en cours et tes réglages sont gardés.", if (tv) 13.5f else 15f, SOFT).apply { setLineSpacing(0f, 1.35f) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(10) })
        val yes = button("Continuer", true) { asking(false); renew() }
        box.addView(across().apply { addView(yes); addView(button("Plus tard", false) { asking(false) }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(if (tv) 18 else 12) }) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(20) })
        loose(box); question.removeAllViews()
        question.addView(box, FrameLayout.LayoutParams(minOf(dp(450), resources.displayMetrics.widthPixels - dp(40)), WRAP_CONTENT, Gravity.CENTER))
        question.tag = yes; asking(true)
        if (tv) { yes.isFocusableInTouchMode = true; yes.requestFocus(); yes.post { if (!question.hasFocus()) yes.requestFocus() } }
    }
    private fun renew() {
        if (Build.VERSION.SDK_INT < 26 || packageManager.canRequestPackageInstalls()) return Fresh.install(this)
        wanting = true; tell("Active RLC dans cette page, puis reviens")
        runCatching { startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, android.net.Uri.fromParts("package", packageName, null))) }.onFailure { wanting = false; tell("Autorise RLC à installer des applis, dans les réglages d’Android") }
    }

    private val beat = object : Runnable { override fun run() { nap(); lift(); if (media != null && layer.visibility == View.VISIBLE) clock(); if (local.on && follow.playing) local.save(); if (shelf.view.visibility == View.VISIBLE) shelf.tick(); ui.postDelayed(this, 250) } }
    private fun clock() {
        val l = length()
        val say = if (cast != null) ::brief else if (audio()) ::short else ::time
        clockNow?.text = say(now()); clockAll?.text = say(l)
        if (goal >= 0) bar?.value = 0f else if (l > 0 && bar?.held != true) bar?.value = now().toFloat() / l
    }
    private fun others() = screens.filter { it.on && it.id != self }
    /** Remet à jour ce qui change sans refaire l'écran. */
    private fun face() {
        if (media == null) return
        if (folded) return shelf.tick()
        clock()
        playButton?.let { it.pic(if (follow.playing || follow.held || goal >= 0) R.drawable.ic_pause else R.drawable.ic_play, it.tag as Int) }
        val o = others()
        val names = if (o.size > 2) "${o.size} appareils" else o.joinToString(" et ") { it.name }
        beside?.text = when { cast != null -> "Sur ${cast?.to?.name}"; local.on -> if (!tv && remote()) "Ce téléphone" else local.now?.let { t -> lib.drive(t)?.takeIf { !it.inner }?.name } ?: if (tv) "Cette télé" else "Ce téléphone"; !tv && remote() -> if (blind) names.ifEmpty { room?.offer?.from ?: "" } else if (o.isEmpty()) "Ce téléphone" else "Ce téléphone et $names"; o.isNotEmpty() -> if (tv) "Aussi sur $names" else "Avec $names"; else -> "Depuis ${room?.offer?.from}" }
        besideIcon?.setImageResource(if (cast != null) if (cast?.to?.tv == true) R.drawable.ic_tv else R.drawable.ic_phone else if (local.on) if (tv) R.drawable.ic_tv else R.drawable.ic_phone else if (o.isEmpty()) if (!tv && remote() && !blind) R.drawable.ic_phone else host() else if (o[0].tv) R.drawable.ic_tv else R.drawable.ic_phone)
        val here = current()
        line2?.text = (if (index < 0 || count < 2) "" else "Titre ${here + from + 1} sur $count" + (songs.getOrNull(here + 1)?.takeIf { !(tv && local.on) }?.let { " · ensuite ${it.title}" } ?: "")).let { x -> if (tv && local.on) listOfNotNull(local.now?.album, x.ifEmpty { null }?.lowercase()).joinToString(" · ") else x }
        if (cast != null) line2?.text = if (follow.held) "Chargement sur ${cast?.to?.name}…" else "Vient de ce téléphone"
        coming?.text = songs.getOrNull(here + 1)?.let { "Ensuite : ${it.title}" } ?: ""
        shuffleButton?.setColorFilter(if (shuffle) TINT else if (tv) TITLE else SOFT); repeatButton?.setColorFilter(if (repeat) TINT else if (tv) TITLE else SOFT); loopButton?.setColorFilter(if (local.loop) TINT else if (tv) TITLE else SOFT)
        val v = if (blind) o.firstOrNull()?.vol ?: 100 else mine
        loudIcon?.setImageResource(if (v > 0) R.drawable.ic_volume_high else R.drawable.ic_volume_mute)
        loud?.text = if (remote()) (if (blind) o.firstOrNull()?.let { "Volume de ${it.name}" } ?: "" else if (local.on) "Volume" else "Volume d’ici") else if (v > 0) "Son ici" else "Son coupé ici"
        if (loudBar?.held != true) loudBar?.value = v / 100f
    }

    private var arrive = false      // on vient de la bibliothèque
    private fun dress() {
        val m = media ?: return
        layer.animate().cancel(); layer.translationY = 0f
        if (arrive && remote()) { layer.translationY = dp(90).toFloat(); layer.glide(0f, 0f) }
        arrive = false
        layer.removeAllViews(); dressed = kind(); titled = null
        playButton = null; bar = null; clockNow = null; clockAll = null; beside = null; besideIcon = null; line2 = null; coming = null; chrome = listOf(); column = listOf(); alone = false; loud = null; loudIcon = null; loudBar = null; cover = null; shuffleButton = null; repeatButton = null; loopButton = null; queueRows = null; queueList = null
        if (!tv) requestedOrientation = if (remote()) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT else if (locked) ActivityInfo.SCREEN_ORIENTATION_LOCKED else turned
        when { !remote() -> if (tv) tvVideo(m) else phoneVideo(m); tv -> tvMusic(m); cast != null -> phoneAway(m); else -> phoneRemote(m) }
        bar?.let { sound(); it.moved = { v, end -> if (end) aimAt((v * length()).toLong()) else clockNow?.text = (v * length()).toLong().let { x -> if (cast != null) brief(x) else time(x) } }; if (tv) handle(it) }
        cover?.look = halo; cover?.pulse = ::pulse; closeName()
        layer.visibility = View.VISIBLE
        queued(); face(); show(true)
        loose(layer)
        playButton?.let { it.id = View.generateViewId(); bar?.nextFocusDownId = it.id }
        if (tv && remote()) { playButton?.isFocusableInTouchMode = true; playButton?.requestFocus() }
    }
    /** Les commandes s'effacent : l'image, ou la pochette, seule. */
    private fun clear() { if (remote()) alone(true) else { steering = false; soft(); layer.visibility = View.GONE } }
    /** La barre se choisit à la télécommande : gauche et droite avancent, de plus en plus vite si on reste appuyé ; OK met en pause ; haut rend tout l'écran à l'image. */
    private fun handle(b: SeekLine) {
        b.isFocusable = true
        lit(b, 0, 4)
        b.setOnKeyListener { _, k, e ->
            val way = when (k) { KeyEvent.KEYCODE_DPAD_LEFT -> -1; KeyEvent.KEYCODE_DPAD_RIGHT -> 1; else -> 0 }
            if (way != 0) { if (e.action == KeyEvent.ACTION_DOWN) hop(way * (if (audio()) 5_000L else lib.jump) * (if (e.repeatCount > 25) 6 else if (e.repeatCount > 8) 3 else 1)); true }
            else if (k == KeyEvent.KEYCODE_DPAD_CENTER || k == KeyEvent.KEYCODE_ENTER) { if (e.action == KeyEvent.ACTION_DOWN && e.repeatCount == 0) toggle(); true }
            else if (k == KeyEvent.KEYCODE_DPAD_UP) { if (e.action == KeyEvent.ACTION_DOWN && e.repeatCount == 0) clear(); true }
            else false
        }
    }
    /** Le trait du choix se dessine autour des boutons : rien ne doit le couper. */
    fun loose(v: View) { if (v is ViewGroup && v !is ListView && (0 until v.childCount).none { v.getChildAt(it) is ListView }) { v.clipChildren = false; v.clipToPadding = false; for (i in 0 until v.childCount) loose(v.getChildAt(i)) } }
    private fun song(m: JSONObject) = m.optString("song").ifEmpty { m.optString("title") }

    private fun tvVideo(m: JSONObject) {
        val foot = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(0xEB0E0E0E.toInt()); setPadding(dp(48), dp(19), dp(48), dp(30)); isClickable = true; isFocusable = false }
        val top = across()
        top.addView(text(m.optString("title"), 21f, bold = true).one().also { titled = it }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = dp(20) })
        top.addView(who())
        foot.addView(top)
        foot.addView(times(20), LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(14) })
        val row = across()
        listOf(key(R.drawable.ic_previous) { skip(-1) }, key(R.drawable.ic_backward_15_sec) { hop(-lib.jump) }.also { leap(it, true) }, key(R.drawable.ic_play, true) { toggle() }.also { playButton = it }, key(R.drawable.ic_forward_15_sec) { hop(lib.jump) }.also { leap(it, false) }, key(R.drawable.ic_next) { skip(1) }).forEach { row.addView(it, LinearLayout.LayoutParams(dp(42), dp(42)).apply { marginEnd = dp(9) }) }
        row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        if (local.on) row.addView(key(R.drawable.ic_repeat_right) { say("loop") }.apply { contentDescription = "Lire en boucle" }.also { loopButton = it }, LinearLayout.LayoutParams(dp(42), dp(42)).apply { marginEnd = dp(9) })
        row.addView(key(R.drawable.ic_nav_settings) { paceSheet() }.apply { contentDescription = "Vitesse et minuterie" }, LinearLayout.LayoutParams(dp(42), dp(42)).apply { marginEnd = dp(9) })
        row.addView(key(R.drawable.ic_lists) { queueSheet() }, LinearLayout.LayoutParams(dp(42), dp(42)).apply { marginEnd = dp(9) })
        if (!local.on) row.addView(chipButton("Lire sur…") { screenSheet() })
        foot.addView(row, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(14) })
        layer.addView(foot, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM))
    }

    /** La pochette occupe tout ; la file s'ouvre à côté à la demande, et les commandes s'effacent après un moment. */
    private fun tvMusic(m: JSONObject) {
        val all = LinearLayout(this).apply { setBackgroundColor(GROUND) }
        val left = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        cover = Cover(this).also { left.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f)) }
        val foot = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(dp(48), dp(17), dp(48), dp(28)); setBackgroundColor(GROUND) }
        val top = across()
        val names = across()
        names.addView(text(song(m), 21f, bold = true).one().also { titled = it }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { weight = 0f; width = WRAP_CONTENT })
        names.addView(text("", 14f, SOFT).one().also { line2 = it }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = dp(12) })
        top.addView(names, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = dp(20) })
        if (local.on) top.addView(text("", 13f, SOFT).one().also { coming = it; it.maxWidth = dp(260) }) else top.addView(who())
        foot.addView(top)
        foot.addView(times(24), LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(13) })
        val row = across()
        fun put(v: View) = row.addView(v, LinearLayout.LayoutParams(dp(42), dp(42)).apply { marginEnd = dp(9) })
        put(key(R.drawable.ic_previous) { skip(-1) }); put(key(R.drawable.ic_play, true) { toggle() }.also { playButton = it }); put(key(R.drawable.ic_next) { skip(1) })
        row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        shuffleButton = key(R.drawable.ic_shuffle_right) { say("shuffle") }.also(::put); repeatButton = key(R.drawable.ic_repeat_right) { say("repeat") }.also(::put)
        put(key(R.drawable.ic_lists) { queueColumn(!queueOpen) })
        if (!local.on) put(key(R.drawable.ic_send) { screenSheet() }.apply { clearColorFilter() })
        (row.getChildAt(row.childCount - 1).layoutParams as LinearLayout.LayoutParams).marginEnd = 0
        foot.addView(row, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(13) })
        left.addView(foot)
        all.addView(left, LinearLayout.LayoutParams(0, MATCH_PARENT, 1f))
        val right = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(BAR); setPadding(dp(17), dp(26), dp(17), 0) }
        right.addView(text("File d’attente", 20f, bold = true).apply { setPadding(dp(11), 0, 0, dp(7)) })
        right.addView(queueView(), LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        val edge = View(this).apply { setBackgroundColor(EDGE) }
        all.addView(edge, LinearLayout.LayoutParams(dp(1), MATCH_PARENT))
        all.addView(right, LinearLayout.LayoutParams(dp(339), MATCH_PARENT))
        chrome = listOf(foot); column = listOf(edge, right)
        for (v in column) v.visibility = if (queueOpen) View.VISIBLE else View.GONE
        layer.addView(all, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }

    /** Une vidéo s'ouvre dans le sens où le téléphone est tenu, et suit son réglage de rotation. Seul le bouton Pivoter la tourne. */
    private var turned = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    private fun upright() = resources.configuration.orientation != Configuration.ORIENTATION_LANDSCAPE
    private var night = Configuration.UI_MODE_NIGHT_UNDEFINED
    private fun turn() { turned = if (upright()) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_PORTRAIT; requestedOrientation = turned }
    override fun onConfigurationChanged(c: Configuration) { super.onConfigurationChanged(c); if (lib.theme == 0 && c.uiMode and Configuration.UI_MODE_NIGHT_MASK != night) { night = c.uiMode and Configuration.UI_MODE_NIGHT_MASK; reskin() }; if (!tv && media != null && !folded && !remote() && !locked) { val was = layer.visibility; dress(); if (was != View.VISIBLE) layer.visibility = was } }

    private fun phoneVideo(m: JSONObject) {
        val up = upright()
        val head = across().apply { setBackgroundColor(0xEB0E0E0E.toInt()); setPadding(dp(12), dp(if (up) 40 else 8), dp(20), dp(8)); isClickable = true }      // téléphone debout : sous l'appareil photo
        head.addView(flat(R.drawable.ic_arrow_left) { back() }, LinearLayout.LayoutParams(dp(44), dp(44)))
        head.addView(text(m.optString("title"), 17f, bold = true).one().also { titled = it }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = dp(8) })
        if (!up || !local.on) head.addView(who().also { if (up) beside?.maxWidth = dp(120) })
        head.addView(flat(R.drawable.ic_nav_settings) { paceSheet() }.apply { contentDescription = "Vitesse et minuterie" }, LinearLayout.LayoutParams(dp(44), dp(44)).apply { marginStart = dp(8) })
        head.addView(flat(R.drawable.ic_lock) { lock(true) }, LinearLayout.LayoutParams(dp(44), dp(44)).apply { marginStart = dp(8) })
        layer.addView(head, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.TOP))
        val foot = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(0xEB0E0E0E.toInt()); setPadding(dp(if (up) 20 else 24), dp(12), dp(if (up) 20 else 24), dp(if (up) 28 else 14)); isClickable = true }
        foot.addView(times(26))
        val row = FrameLayout(this)
        val left = across().apply { setOnClickListener { say(JSONObject().put("k", "vol").put("v", if (mine > 0) 0 else 100)) } }
        loudIcon = ImageView(this).also { left.addView(it, LinearLayout.LayoutParams(dp(24), dp(24))) }
        loud = text("", 15f, SOFT).also { left.addView(it, LinearLayout.LayoutParams(WRAP_CONTENT, dp(44)).apply { marginStart = dp(8) }); it.gravity = Gravity.CENTER_VERTICAL }
        val mid = across()
        mid.addView(flat(R.drawable.ic_backward_15_sec, size = 28) { hop(-lib.jump) }.also { leap(it, true) }, LinearLayout.LayoutParams(dp(48), dp(44)).apply { marginEnd = dp(10) })
        playButton = key(R.drawable.ic_pause, true, 26, 8) { toggle() }.also { mid.addView(it, LinearLayout.LayoutParams(dp(84), dp(44))) }
        mid.addView(flat(R.drawable.ic_forward_15_sec, size = 28) { hop(lib.jump) }.also { leap(it, false) }, LinearLayout.LayoutParams(dp(48), dp(44)).apply { marginStart = dp(10) })
        // debout, la largeur manque : lecture au milieu, le reste sur une ligne dessous
        val sides = if (up) FrameLayout(this) else row
        sides.addView(left, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.START or Gravity.CENTER_VERTICAL))
        row.addView(mid, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.CENTER))
        val right = across()
        right.addView(flat(R.drawable.ic_lists) { queueSheet() }, LinearLayout.LayoutParams(dp(44), dp(44)))
        right.addView(flat(R.drawable.ic_send, false) { if (local.on) near() else screenSheet() }.apply { contentDescription = "Lire sur…" }, LinearLayout.LayoutParams(dp(44), dp(44)))
        if (local.on) right.addView(flat(R.drawable.ic_repeat_right) { say("loop") }.apply { contentDescription = "Lire en boucle" }.also { loopButton = it }, LinearLayout.LayoutParams(dp(44), dp(44)))
        right.addView(across().apply {
            contentDescription = "Pivoter"; isClickable = true; setPadding(dp(8), 0, 0, 0); setOnClickListener { turn() }
            addView(ImageView(context).apply { setImageResource(R.drawable.ic_rotate); setColorFilter(SOFT) }, LinearLayout.LayoutParams(dp(24), dp(24)))
            addView(text("Pivoter", 15f, SOFT).one(), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(6) })
        }, LinearLayout.LayoutParams(WRAP_CONTENT, dp(44)))
        sides.addView(right, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.END or Gravity.CENTER_VERTICAL))
        foot.addView(row, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        if (up) foot.addView(sides, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(6) })
        layer.addView(foot, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM))
    }

    private fun phoneRemote(m: JSONObject) {
        val all = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(GROUND); setPadding(dp(20), dp(40), dp(20), dp(28)); isClickable = true }
        val head = across()
        head.addView(flat(R.drawable.ic_chevron_down) { back() }, LinearLayout.LayoutParams(dp(44), dp(44)))
        head.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        head.addView(who().also { beside?.setTextColor(TINT); beside?.textSize = 16f; beside?.typeface = font(true); beside?.maxWidth = dp(220) })
        head.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        head.addView(View(this), LinearLayout.LayoutParams(dp(44), dp(44)))
        all.addView(head)
        val frame = FrameLayout(this)
        cover = Cover(this, 14f).also { frame.addView(it, FrameLayout.LayoutParams(side(), side(), Gravity.CENTER)); it.setOnClickListener { alone(!alone) }; if (!audio()) it.icon(R.drawable.ic_tv) }
        all.addView(frame, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        all.addView(text(if (audio()) song(m) else m.optString("title"), 25f, bold = true).one().also { titled = it })
        line2 = text("", 15f, SOFT).one().also { all.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(2) }) }
        bar = SeekLine(this).also { all.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, dp(40)).apply { topMargin = dp(20) }) }
        val t = across()
        clockNow = text("", 14f, SOFT, true).also { t.addView(it, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f)) }
        clockAll = text("", 14f, SOFT, true).also { t.addView(it) }
        all.addView(t, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(6) })
        val row = across().apply { gravity = Gravity.CENTER }
        shuffleButton = flat(R.drawable.ic_shuffle_right) { say("shuffle") }; repeatButton = flat(R.drawable.ic_repeat_right) { say("repeat") }
        row.addView(shuffleButton, LinearLayout.LayoutParams(dp(48), dp(48)))
        row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        row.addView(key(R.drawable.ic_previous, false, 34, 14) { skip(-1) }, LinearLayout.LayoutParams(dp(60), dp(60)))
        row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        playButton = key(R.drawable.ic_pause, true, 34, 14) { toggle() }.also { row.addView(it, LinearLayout.LayoutParams(dp(92), dp(68))) }
        row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        row.addView(key(R.drawable.ic_next, false, 34, 14) { skip(1) }, LinearLayout.LayoutParams(dp(60), dp(60)))
        row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        row.addView(repeatButton, LinearLayout.LayoutParams(dp(48), dp(48)))
        all.addView(row, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(20) })
        val v = across()
        loudIcon = ImageView(this).also { v.addView(it, LinearLayout.LayoutParams(dp(24), dp(24))) }
        loudBar = SeekLine(this).also { it.plain = true; v.addView(it, LinearLayout.LayoutParams(0, dp(30), 1f).apply { setMargins(dp(12), 0, dp(12), 0) }) }
        loudBar?.moved = { x, end -> if (end) { val j = JSONObject().put("k", "vol").put("v", (x * 100).toInt()); if (blind) others().firstOrNull()?.let { j.put("id", it.id) }; say(j) } }
        loud = text("", 13f, SOFT).also { v.addView(it) }
        all.addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(20) })
        val low = across()
        low.addView(flat(R.drawable.ic_send, false) { if (local.on) near() else screenSheet() }.apply { contentDescription = "Lire sur…" }, LinearLayout.LayoutParams(dp(48), dp(48)))
        low.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        low.addView(flat(R.drawable.ic_lists) { queueSheet() }, LinearLayout.LayoutParams(dp(48), dp(48)))
        all.addView(low, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(10) })
        chrome = (0 until all.childCount).map(all::getChildAt).filter { it !== frame }
        layer.addView(all, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }

    /** La lecture est sur la télé : ce téléphone montre ce qui passe et sert de télécommande. */
    private fun phoneAway(m: JSONObject) {
        val all = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(GROUND); setPadding(dp(20), dp(40), dp(20), dp(28)); isClickable = true }
        val head = across()
        head.addView(flat(R.drawable.ic_chevron_down) { back() }, LinearLayout.LayoutParams(dp(44), dp(44)))
        head.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        head.addView(who().also { beside?.setTextColor(TINT); beside?.textSize = 16f; beside?.typeface = font(true); beside?.maxWidth = dp(220) })
        head.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
        val lists = { flat(R.drawable.ic_lists, size = 28) { queueSheet() }.apply { contentDescription = "File d’attente" } }
        all.setOnTouchListener(Touch(this, Far(false)))
        // une musique a déjà cinq boutons sous la barre : sa file est en haut
        head.addView(if (audio()) lists() else View(this), LinearLayout.LayoutParams(dp(44), dp(44)))
        all.addView(head)
        val frame = FrameLayout(this)
        if (audio()) cover = Cover(this, 14f).also { frame.addView(it, FrameLayout.LayoutParams(side(), side(), Gravity.CENTER)); it.setOnTouchListener(Touch(this, Far(true))) }
        else { val w = resources.displayMetrics.widthPixels - dp(40); frame.addView(ImageView(this).apply { background = round(DIM, 14); clipToOutline = true; scaleType = ImageView.ScaleType.CENTER_CROP; local.now?.let { lib.into(it, this) } }, FrameLayout.LayoutParams(w, w * 9 / 16, Gravity.CENTER)) }
        all.addView(frame, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        all.addView(text(if (audio()) song(m) else m.optString("title"), 25f, Color.WHITE, true).one().also { titled = it })
        line2 = text("", 15f, SOFT).one().also { all.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(4) }) }
        bar = SeekLine(this).also { all.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, dp(38)).apply { topMargin = dp(20) }) }
        val t = across()
        clockNow = text("", 14f, TITLE, true).also { t.addView(it, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f)) }
        clockAll = text("", 14f, TITLE, true).also { t.addView(it) }
        all.addView(t, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        val row = across()
        fun put(v: View, w: Int, h: Int) { if (row.childCount > 0) row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f)); row.addView(v, LinearLayout.LayoutParams(dp(w), dp(h))) }
        playButton = key(R.drawable.ic_pause, true, 28, 10) { toggle() }
        if (audio()) {
            put(flat(R.drawable.ic_shuffle_right, size = 28) { say("shuffle") }.also { shuffleButton = it }, 52, 48); put(flat(R.drawable.ic_previous, size = 28) { skip(-1) }, 52, 48)
            put(playButton!!, 84, 54)
            put(flat(R.drawable.ic_next, size = 28) { skip(1) }, 52, 48); put(flat(R.drawable.ic_repeat_right, size = 28) { say("repeat") }.also { repeatButton = it }, 52, 48)
        } else {
            put(flat(R.drawable.ic_repeat_right, size = 28) { say("loop") }.apply { contentDescription = "Lire en boucle" }.also { loopButton = it }, 52, 48); put(flat(R.drawable.ic_backward_15_sec, size = 28) { hop(-lib.jump) }.also { leap(it, true) }, 52, 48)
            put(playButton!!, 84, 54)
            put(flat(R.drawable.ic_forward_15_sec, size = 28) { hop(lib.jump) }.also { leap(it, false) }, 52, 48); put(lists(), 52, 48)
        }
        all.addView(row, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(22) })
        all.addView(across().apply {
            gravity = Gravity.CENTER; isClickable = true; background = GradientDrawable().apply { setColor(0); cornerRadius = dp(8).toFloat(); setStroke(dp(1), 0xFF4A4A4A.toInt()) }; setOnClickListener { bring(null) }
            addView(ImageView(context).apply { setImageResource(R.drawable.ic_phone); setColorFilter(TITLE) }, LinearLayout.LayoutParams(dp(22), dp(22)))
            addView(text("Ramener sur ce téléphone", 16f, TITLE, true).one(), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(10) })
        }, LinearLayout.LayoutParams(MATCH_PARENT, dp(52)).apply { topMargin = dp(28); bottomMargin = dp(20) })
        chrome = (0 until all.childCount).map(all::getChildAt).filter { it !== frame }
        layer.addView(all, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }

    /** Les gestes du lecteur, quand c'est la télé qui joue : avancer, le son et la luminosité de la télé. */
    private inner class Far(private val onCover: Boolean) : Touched {
        private val me get() = this@MainActivity
        override fun free() = cast != null && !folded && sheet.visibility != View.VISIBLE && question.visibility != View.VISIBLE
        override fun tap() { if (onCover && free()) alone(!alone) }
        override fun twice(side: Int) = me.twice(side)
        override fun hold(on: Boolean) = me.hold(on)
        override fun slideStart(kind: Int) { if (kind == Touch.SEEK) me.slideStart(kind) else start = (if (kind == Touch.SOUND) mine else cast?.lamp ?: 100) / 100f }
        override fun slide(kind: Int, d: Float) {
            if (kind == Touch.SEEK) return me.slide(kind, d)
            val v = ((start + d).coerceIn(if (kind == Touch.LIGHT) 0.1f else 0f, 1f) * 100).roundToInt()
            last = v; if (SystemClock.elapsedRealtime() - sent > 60) { sent = SystemClock.elapsedRealtime(); set(kind) }
            sign(if (kind == Touch.LIGHT) R.drawable.ic_sun else if (v > 0) R.drawable.ic_volume_high else R.drawable.ic_volume_mute, "$v %", v / 100f, true)
        }
        private var last = -1; private var sent = 0L
        private fun set(kind: Int) { if (last < 0) return; if (kind == Touch.LIGHT) cast?.light(last) else if (last != mine) say(JSONObject().put("k", "vol").put("v", last)) }
        override fun slideEnd(kind: Int, cancelled: Boolean) { if (kind != Touch.SEEK) { set(kind); last = -1 }; me.slideEnd(kind, cancelled) }
        override fun fill(on: Boolean) {}
    }

    // ---- lire d'ici sur la télé

    private var around = listOf<Near>()
    private var wish: Pair<List<Track>, Int>? = null      // ce qu'on veut lire là-bas ; rien : la lecture en cours
    /** « Lire sur… » : les appareils du Wi-Fi où RLC est ouvert. Déjà connecté, ça part tout de suite. */
    fun near(l: List<Track>? = null, i: Int = 0) {
        if (l != null && cast != null) return play(l, i)
        wish = l?.let { it to i }; around = listOf()
        nearSheet()
        val s = Any(); looking = s
        Finder.look(this, { looking === s && sheet.tag == "near" }) { d -> ui.post { if (looking === s && d !in around) { around = around.filter { it.host != d.host } + d; if (sheet.tag == "near") nearSheet() } } }
    }
    @Volatile private var looking: Any? = null
    private fun nearSheet() {
        val box = openSheet("near", false)
        box.addView(text("Lire sur…", 21f, TITLE, true), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(dp(6), 0, dp(6), dp(12)) })
        fun line(icon: Int, name: String, sub: String, on: Boolean, act: View?) = box.addView(across().apply {
            minimumHeight = dp(64); setPadding(dp(14), 0, dp(14), 0); if (on) background = round(PICK, 6)
            addView(ImageView(context).apply { setImageResource(icon); setColorFilter(if (on) TINT else GREY) }, LinearLayout.LayoutParams(dp(26), dp(26)))
            addView(LinearLayout(context).apply { orientation = LinearLayout.VERTICAL; addView(text(name, 16f, TITLE, true).one()); addView(text(sub, 14f, SOFT).one()) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { setMargins(dp(14), 0, dp(10), 0) })
            act?.let { addView(it) }
        }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        line(R.drawable.ic_phone, "Ce téléphone", if (local.on && follow.playing) "En lecture" else if (local.on) "En pause" else "Tu es ici", true, null)
        val c = calling
        for (d in around.sortedBy { !it.tv }) {
            val wait = c?.to?.host == d.host
            line(if (d.tv) R.drawable.ic_tv else R.drawable.ic_phone, d.name, if (wait) "Accepte là-bas si on te le demande" else if (d.tv) "Prête" else "Prêt", false, if (wait) button("Annuler", false) { calling = null; c?.close(); nearSheet() } else button("Lire", true) { call(d) })
        }
        if (around.isEmpty()) line(R.drawable.ic_search, "Recherche…", "Les appareils du Wi-Fi où RLC est ouvert", false, null)
        box.addView(text("La télé doit être allumée, avec RLC ouvert, sur le même Wi-Fi.", 15f, SOFT).apply { setLineSpacing(0f, 1.2f) }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(dp(6), dp(12), dp(6), dp(8)) })
    }
    private fun call(d: Near) {
        calling?.close()
        val want = wish
        lateinit var c: Cast
        c = Cast(this, name(), d, lib, follow, local, { if (calling === c) begin(c, want) else c.close() }, { why -> if (calling === c) { calling = null; if (sheet.tag == "near") nearSheet(); tell(why) } else if (cast === c) bring(why) })
        calling = c; c.open(); nearSheet()
    }
    /** La télé a répondu : la lecture y passe, là où elle en était ici. */
    private fun begin(c: Cast, want: Pair<List<Track>, Int>?) {
        calling = null
        if (want == null && !local.on) return c.close()
        val at = follow.want(); val run = follow.playing
        if (local.on) local.save(true)
        if (room != null) leave(null)
        cast = c; local.away = true; mine = 100; turned = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED; locked = false; light(-1f)
        focus(false); if (sheet.tag == "near") closeSheet()
        if (want != null) play(want.first, want.second) else local.again(at, run)
        tell("Lecture sur ${c.to.name}")
    }
    /** Retour sur ce téléphone. [why] : la télé est partie d'elle-même, rien ne doit se mettre à jouer ici tout seul. */
    private fun bring(why: String?) {
        val c = cast ?: return
        val at = follow.want(); val run = why == null && (follow.playing || follow.held)
        local.save(true)
        c.close(); cast = null; local.away = false; mine = 100; follow.volume(100)
        // une vidéo que personne ne regarde ici garde seulement sa place
        if (!audio() && (folded || link == null)) { local.stop(); idle() } else local.again(at, run)
        why?.let(::tell)
    }

    // ---- les gestes du téléphone

    private lateinit var hud: LinearLayout
    private var locked = false
    private var start = 0f; private var startAt = 0L; private var tapped = 0
    private val sound by lazy { getSystemService(Context.AUDIO_SERVICE) as AudioManager }
    private val hudOff = Runnable { hud.visibility = View.GONE; tapped = 0 }
    /** Le petit signe en haut : une icône et un texte, ou une icône et un niveau. */
    private fun sign(icon: Int, t: String, level: Float = -1f, stay: Boolean = false) {
        hud.removeAllViews()
        hud.addView(ImageView(this).apply { setImageResource(icon); setColorFilter(TINT) }, LinearLayout.LayoutParams(dp(24), dp(24)))
        if (level >= 0) hud.addView(SeekLine(this).apply { plain = true; value = level }, LinearLayout.LayoutParams(dp(150), dp(24)).apply { marginStart = dp(12) })
        hud.addView(text(t, 16f, bold = true), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(12) })
        told.visibility = View.GONE
        hud.visibility = View.VISIBLE
        ui.removeCallbacks(hudOff); if (!stay) ui.postDelayed(hudOff, 900)
    }
    private fun light(v: Float) { window.attributes = window.attributes.apply { screenBrightness = v } }
    private fun lock(on: Boolean) {
        locked = on
        if (!on) { dress(); return }
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LOCKED
        layer.removeAllViews()
        layer.addView(chipButton("Déverrouiller") { lock(false) }.apply { (getChildAt(0) as ImageView).apply { setImageResource(R.drawable.ic_lock); setColorFilter(Color.WHITE) } }, FrameLayout.LayoutParams(WRAP_CONTENT, dp(48), Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply { bottomMargin = dp(28) })
        show(false)
    }
    override fun free() = !locked && !folded && media != null && !remote() && follow.n > 0 && sheet.visibility != View.VISIBLE && question.visibility != View.VISIBLE
    override fun tap() { if (media == null || folded || remote()) return; if (layer.visibility == View.VISIBLE) { soft(); layer.visibility = View.GONE } else show(false) }
    override fun twice(side: Int) {
        if (side == 0) return toggle()
        tapped = if (tapped * side > 0) tapped + side * (lib.jump / 1000).toInt() else side * (lib.jump / 1000).toInt()
        aimAt(now() + side * lib.jump, false)
        sign(if (side < 0) R.drawable.ic_previous else R.drawable.ic_next, (if (side < 0) "− " else "+ ") + "${abs(tapped)} s")
    }
    /** Appui long : deux fois plus vite, partout, tant que le doigt reste posé. */
    override fun hold(on: Boolean) {
        say(JSONObject().put("k", "fast").put("on", on))
        if (on) { root.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS); sign(R.drawable.ic_next, "Vitesse 2×", stay = true) } else hudOff.run()
    }
    override fun slideStart(kind: Int) {
        when (kind) {
            Touch.SEEK -> startAt = now()
            Touch.LIGHT -> start = window.attributes.screenBrightness.takeIf { it >= 0 } ?: (Settings.System.getInt(contentResolver, Settings.System.SCREEN_BRIGHTNESS, 128) / 255f).coerceIn(0f, 1f)
            Touch.SOUND -> { start = if (mine == 0) 0f else sound.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat() / sound.getStreamMaxVolume(AudioManager.STREAM_MUSIC) }
        }
    }
    override fun slide(kind: Int, d: Float) {
        when (kind) {
            Touch.SEEK -> {      // toute la largeur vaut deux minutes, moins si la vidéo est courte
                val t = (startAt + (d * minOf(120_000L, length())).toLong()).coerceIn(0, (length() - 1000).coerceAtLeast(0))
                aim = t; ui.removeCallbacks(jump); clock()
                val s = (t - startAt) / 1000
                sign(if (s < 0) R.drawable.ic_previous else R.drawable.ic_next, "${time(t)}   ${if (s < 0) "−" else "+"} ${short(abs(s) * 1000)}", stay = true)
            }
            Touch.LIGHT -> { val v = (start + d).coerceIn(0.01f, 1f); light(v); sign(R.drawable.ic_sun, "${(v * 100).toInt()} %", v, true) }
            Touch.SOUND -> {
                val v = (start + d).coerceIn(0f, 1f)
                if (v > 0 && mine == 0) { mine = 100; say(JSONObject().put("k", "vol").put("v", 100)) }      // muet à côté de la télé : monter le son le rend
                val n = (v * sound.getStreamMaxVolume(AudioManager.STREAM_MUSIC)).roundToInt()
                runCatching { sound.setStreamVolume(AudioManager.STREAM_MUSIC, n, 0) }
                sign(if (v > 0) R.drawable.ic_volume_high else R.drawable.ic_volume_mute, "${(v * 100).toInt()} %", v, true)
            }
        }
    }
    override fun slideEnd(kind: Int, cancelled: Boolean) {
        if (kind == Touch.SEEK) { if (cancelled) { aim = -1; clock() } else jump.run() }
        ui.removeCallbacks(hudOff); ui.postDelayed(hudOff, 400)
    }
    override fun fill(on: Boolean) { follow.fill(on); sign(R.drawable.ic_video, if (on) "Plein écran" else "Image entière") }

    // ---- la file et les appareils

    private inner class Rows(val list: () -> List<Song>, val current: () -> Int, val drag: Boolean) : BaseAdapter() {
        var over = -1
        override fun getCount() = list().size
        override fun getItem(i: Int) = list()[i]
        override fun getItemId(i: Int) = i.toLong()
        override fun getView(i: Int, old: View?, p: ViewGroup): View {
            val row = old as? LinearLayout ?: across().apply {
                // télé : le trait du choix tient dans la marge de 5 ; téléphone : vignette de 52
                if (tv) setPadding(dp(11), dp(6), dp(16), dp(11)) else setPadding(0, dp(8), 0, dp(8))
                addView(ImageView(context).apply { background = round(DIM, if (tv) 4 else 8); clipToOutline = true; scaleType = ImageView.ScaleType.CENTER_CROP }, LinearLayout.LayoutParams(dp(if (tv) 34 else 52), dp(if (tv) 34 else 52)))
                val c = LinearLayout(context).apply { orientation = if (tv) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL; gravity = Gravity.CENTER_VERTICAL }
                c.addView(text("", if (tv) 13.5f else 16f, TITLE, true).one(), if (tv) LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f) else LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
                c.addView(text("", if (tv) 12f else 14f, SOFT), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { if (tv) marginStart = dp(10) else topMargin = dp(2) })
                addView(c, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = dp(if (tv) 10 else 14) })
                addView(ImageView(context).apply { if (drag) { setImageResource(R.drawable.ic_move); setColorFilter(GREY) }; scaleType = ImageView.ScaleType.CENTER }, LinearLayout.LayoutParams(if (drag) dp(44) else 0, dp(if (drag) 44 else 1)))
            }
            val s = getItem(i); val on = i == current()
            row.background = if (i == over) ColorDrawable(DIM) else if (on && tv) InsetDrawable(round(0x09FFFFFF, 6), dp(5), 0, dp(5), dp(5)) else null
            if (tv) row.setPadding(dp(11), dp(6), dp(16), dp(11))      // un fond avec marges remet les siennes
            thumb(s, row.getChildAt(0) as ImageView)
            val c = row.getChildAt(1) as LinearLayout
            (c.getChildAt(0) as TextView).apply { text = s.title; setTextColor(if (on) TINT else TITLE) }
            (c.getChildAt(1) as TextView).apply { text = if (s.length > 0) short(s.length) else ""; visibility = if (s.length > 0) View.VISIBLE else View.GONE }
            if (drag) row.getChildAt(2).setOnTouchListener { h, e -> if (e.action == MotionEvent.ACTION_DOWN) { h.parent.requestDisallowInterceptTouchEvent(true); over = i; row.setBackgroundColor(DIM) }; dragged(this, i, h, e) }
            return row
        }
    }
    /** Un titre tiré par sa poignée : la ligne visée s'allume, il s'y pose quand on lâche. */
    private fun dragged(a: Rows, i: Int, h: View, e: MotionEvent): Boolean {
        val l = queueList ?: return false
        val (p, q) = IntArray(2).also(h::getLocationOnScreen) to IntArray(2).also(l::getLocationOnScreen)
        val y = p[1] + e.y.toInt() - q[1]
        val to = l.pointToPosition(l.width / 2, y.coerceIn(1, l.height - 1))
        when (e.action) {
            MotionEvent.ACTION_MOVE -> if (to >= 0 && to != a.over) { a.over = to; for (k in 0 until l.childCount) l.getChildAt(k).setBackgroundColor(if (l.firstVisiblePosition + k == to) DIM else 0) }
            MotionEvent.ACTION_UP -> { val t = a.over; a.over = -1; if (t >= 0 && t != i) say(JSONObject().put("k", "move").put("i", from + i).put("to", from + t)); a.notifyDataSetChanged() }
            MotionEvent.ACTION_CANCEL -> { a.over = -1; a.notifyDataSetChanged() }
        }
        return true
    }
    private fun queueView(): ListView {
        val a = Rows({ songs }, { current() }, !tv)
        queueRows = a
        // à la télécommande, on entre toujours par la musique en cours, jamais par la ligne d'en face
        val v = object : ListView(this) { override fun onFocusChanged(on: Boolean, way: Int, from: android.graphics.Rect?) { super.onFocusChanged(on, way, from); if (on && tv) toCurrent(true) } }
        return v.apply {
            adapter = a; divider = null; isVerticalScrollBarEnabled = false; cacheColorHint = 0
            if (Build.VERSION.SDK_INT >= 26) defaultFocusHighlightEnabled = false
            if (tv) { clipToPadding = false; setPadding(0, dp(5), 0, dp(20)) }
            selector = StateListDrawable().apply { if (tv) addState(intArrayOf(android.R.attr.state_focused), Ring(resources.displayMetrics.density, LIFT, 6, 5)); addState(intArrayOf(), ColorDrawable(0)) }
            setOnItemClickListener { _, _, i, _ -> if (from + i != index || goal >= 0) choose(from + i) else if (tv) toggle() }
            setOnItemLongClickListener { _, _, i, _ -> if (i != index - from) { say(JSONObject().put("k", "drop").put("i", from + i)); tell("${songs.getOrNull(i)?.title} retiré de la file") }; true }
            queueList = this
            post { toCurrent(true) }
        }
    }
    /** Montre le titre en cours, avec un peu de ce qui le précède. Ne bouge pas la liste sous les doigts de celui qui la parcourt. */
    private fun toCurrent(force: Boolean = false) { val l = queueList ?: return; if (force || !l.hasFocus()) l.setSelectionFromTop(current().coerceAtLeast(0), l.height / 4) }
    private fun queued() { if ((queueRows?.over ?: -1) < 0) queueRows?.notifyDataSetChanged() }      // pas sous le doigt qui déplace un titre

    fun closeSheet() { if (sheet.visibility == View.GONE) return; (getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).hideSoftInputFromWindow(sheet.windowToken, 0); soft(); val off = sheet.tag == "queue" || sheet.tag == "find"; sheet.getChildAt(0)?.glide(if (tv) dp(180).toFloat() else 0f, if (tv) 0f else if (off) dp(90).toFloat() else sheet.getChildAt(0).height.toFloat(), 200); sheet.visibility = View.GONE; sheet.tag = null; foundRows = null; if (shelf.view.visibility == View.VISIBLE) shelf.focus() else if (media != null) { show(false); if (tv) playButton?.requestFocus() } }
    /** Télé : une colonne à droite. Téléphone : toute la page (la file) ou une feuille en bas (les appareils). */
    fun openSheet(tag: String, full: Boolean): LinearLayout {
        // la même feuille remise à jour ne rejoue pas son entrée, elle la termine
        val old = sheet.getChildAt(0)?.takeIf { sheet.visibility == View.VISIBLE && sheet.tag == tag }
        if (sheet.visibility != View.VISIBLE) soft()
        old?.animate()?.cancel()
        sheet.removeAllViews(); sheet.tag = tag; sheet.visibility = View.VISIBLE
        sheet.setBackgroundColor(if (full && !tv) 0 else 0x99000000.toInt())
        val box = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; isClickable = true; background = if (full && !tv) ColorDrawable(GROUND) else if (tv) round(BAR, 0) else GradientDrawable().apply { setColor(BAR); val r = dp(18).toFloat(); cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f) }; setPadding(dp(18), dp(if (tv) 27 else if (full) 34 else 14), dp(18), dp(if (full || tv) 18 else 26)) }
        if (!full && !tv) box.addView(View(this).apply { background = round(0xFF666666.toInt(), 2) }, LinearLayout.LayoutParams(dp(40), dp(4)).apply { gravity = Gravity.CENTER_HORIZONTAL; bottomMargin = dp(14) })
        sheet.addView(box, if (tv) FrameLayout.LayoutParams(dp(360), MATCH_PARENT, Gravity.END) else if (full) FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT) else FrameLayout.LayoutParams(minOf(resources.displayMetrics.widthPixels, dp(460)), WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL))
        box.translationX = old?.translationX ?: if (tv) dp(180).toFloat() else 0f; box.translationY = old?.translationY ?: if (tv) 0f else dp(if (full) 90 else 260).toFloat()
        box.glide(0f, 0f)
        return box
    }
    private fun queueSheet() {
        val box = openSheet("queue", true)
        val head = across()
        if (!tv) head.addView(flat(R.drawable.ic_arrow_left) { closeSheet() }, LinearLayout.LayoutParams(dp(44), dp(44)))
        head.addView(text("File d’attente", 20f, bold = true), LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = dp(6) })
        shuffleButton = flat(R.drawable.ic_shuffle_right) { say("shuffle") }; repeatButton = flat(R.drawable.ic_repeat_right) { say("repeat") }
        head.addView(shuffleButton, LinearLayout.LayoutParams(dp(44), dp(44))); head.addView(repeatButton, LinearLayout.LayoutParams(dp(44), dp(44)))
        box.addView(head)
        if (!tv && room != null) box.addView(text("Partagée avec " + (others().map { it.name } + (room?.offer?.from ?: "")).joinToString(" et "), 14f, SOFT).apply { setPadding(dp(8), dp(2), 0, dp(10)) })
        val l = queueView()
        box.addView(l, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        if (!tv) box.addView(button("Ajouter des titres", false) { findSheet() }.apply { gravity = Gravity.CENTER }, LinearLayout.LayoutParams(MATCH_PARENT, dp(48)).apply { topMargin = dp(10) })
        face()
        if (tv) l.requestFocus()
    }

    private var found = listOf<Song>(); private var foundRows: Rows? = null
    /** Chercher dans la bibliothèque du PC et ajouter à la file. */
    private fun findSheet() {
        found = listOf()
        val box = openSheet("find", true)
        val head = across()
        head.addView(flat(R.drawable.ic_arrow_left) { queueSheet() }, LinearLayout.LayoutParams(dp(44), dp(44)))
        val field = EditText(this).apply {
            hint = "Chercher sur ${room?.offer?.from ?: "ce téléphone"}"; setHintTextColor(SOFT); setTextColor(TEXT); textSize = 16f; background = round(BAR, 7); setPadding(dp(14), dp(10), dp(14), dp(10)); setSingleLine(); typeface = font(false)
            addTextChangedListener(object : TextWatcher { override fun afterTextChanged(s: Editable?) { search(s.toString()) }; override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}; override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {} })
        }
        head.addView(field, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = dp(6) })
        box.addView(head)
        val a = Rows({ found }, { -1 }, false); foundRows = a
        box.addView(ListView(this).apply { adapter = a; divider = null; setPadding(0, dp(10), 0, 0); setOnItemClickListener { _, _, i, _ -> say(JSONObject().put("k", "add").put("i", i)) } }, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        search("")
    }
    private fun search(q: String) = say(JSONObject().put("k", "find").put("q", q.trim()))

    private fun screenSheet() {
        if (sheet.tag != "screens") say("scan")
        val at = (sheet.findFocus())?.tag
        val box = openSheet("screens", false)
        box.addView(text("Lire sur…", 20f, bold = true).apply { setPadding(dp(8), 0, 0, dp(10)) })
        var first: View? = null
        fun line(icon: Int, name: String, sub: String, on: Boolean, act: String, tag: String, f: () -> Unit) {
            val r = across().apply { background = round(if (on) CARD else 0, 7); setPadding(dp(14), dp(10), dp(12), dp(10)) }
            r.addView(ImageView(this).apply { setImageResource(icon) }, LinearLayout.LayoutParams(dp(26), dp(26)))
            val c = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
            c.addView(text(name, 16f, bold = true).one()); c.addView(text(sub, 13f, SOFT).one())
            r.addView(c, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { setMargins(dp(14), 0, dp(10), 0) })
            val b = button(act, !on, f).apply { this.tag = tag }
            r.addView(b)
            if (first == null || tag == at) first = b
            box.addView(r, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = dp(6) })
        }
        for (s in screens.sortedBy { it.id != self }) {
            val here = s.id == self
            line(if (s.tv) R.drawable.ic_tv else R.drawable.ic_phone, if (here) if (tv) "Cette télé" else "Ce téléphone" else s.name, if (s.ask) "Attend une réponse là-bas" else if (!s.on) if (here) "Télécommande" else "Prêt" else if (s.vol > 0) "En lecture" else "En lecture, son coupé", s.on || s.ask, if (s.on || s.ask) "Arrêter" else "Ajouter", s.id) {
                if (here && s.on && !tv) { say(JSONObject().put("k", "see").put("on", false)); closeSheet() } else if (here && s.on) leave(null) else if (here) { blind = false; say(JSONObject().put("k", "see").put("on", true)); closeSheet() } else say(JSONObject().put("k", if (s.on || s.ask) "stop" else "join").put("id", s.id))
            }
        }
        line(host(), room?.offer?.from ?: "PC", if (phoned) "Tout revient sur le téléphone" else "Tout revient sur le PC", false, "Ramener", "pc") { say("home") }
        box.addView(text(if (scanning) "Recherche des appareils…" else if (audio()) "Tous jouent la même file." else "Les écrans en lecture restent synchronisés.", 14f, SOFT).apply { setPadding(dp(8), dp(8), 0, 0) })
        if (tv) { first?.isFocusableInTouchMode = true; first?.requestFocus() }
    }

    // ---- morceaux d'écran ; sur une télé, 1 dp vaut 2 points de la maquette

    private fun time(ms: Long): String { val s = ms.coerceAtLeast(0) / 1000; return String.format(Locale.ROOT, "%02d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) }
    private fun host() = if (phoned) R.drawable.ic_phone else R.drawable.ic_laptop
    private fun brief(ms: Long): String { val s = ms.coerceAtLeast(0) / 1000; return if (s >= 3600) short(ms) else String.format(Locale.ROOT, "%02d:%02d", s / 60, s % 60) }
    fun short(ms: Long): String { val s = ms.coerceAtLeast(0) / 1000; return if (s >= 3600) String.format(Locale.ROOT, "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) else String.format(Locale.ROOT, "%d:%02d", s / 60, s % 60) }
    fun dp(v: Number) = (v.toFloat() * resources.displayMetrics.density).toInt()
    fun round(c: Int, r: Number, edge: Int = 0) = GradientDrawable().apply { setColor(c); cornerRadius = dp(r).toFloat(); if (edge != 0) setStroke(dp(2), edge) }
    fun font(bold: Boolean) = if (Build.VERSION.SDK_INT >= 26) resources.getFont(if (bold) R.font.chakra_bold else R.font.chakra) else if (bold) android.graphics.Typeface.DEFAULT_BOLD else android.graphics.Typeface.DEFAULT
    fun text(t: String, size: Float, color: Int = TEXT, bold: Boolean = false) = TextView(this).apply { text = t; setTextColor(color); typeface = font(bold); if (tv) { setTextSize(android.util.TypedValue.COMPLEX_UNIT_DIP, size); includeFontPadding = false } else textSize = size }
    fun TextView.one() = apply { maxLines = 1; ellipsize = TextUtils.TruncateAt.END }
    fun across() = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
    fun column(gap: Int) = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; gravity = Gravity.CENTER; dividerDrawable = GradientDrawable().apply { setSize(dp(gap), dp(gap)); setColor(0) }; showDividers = LinearLayout.SHOW_DIVIDER_MIDDLE }
    /** Le bouton choisi : le trait bleu de la maquette, à 2,5 du bord, tout autour. */
    fun lit(v: View, c: Int, r: Int) {
        val on = Ring(resources.displayMetrics.density, if (c == BAR) LIFT else c, r)
        v.background = round(c, r)
        if (Build.VERSION.SDK_INT >= 26) v.defaultFocusHighlightEnabled = false      // Android grisait par-dessus
        v.setOnFocusChangeListener { _, f -> v.background = if (f) on else round(c, r) }
    }
    fun ImageView.pic(id: Int, size: Int) { tag = size; setImageDrawable(Sized(context.getDrawable(id)!!, dp(size))) }
    fun key(icon: Int, main: Boolean = false, size: Int = 22, r: Int = 7, act: () -> Unit) = ImageView(this).apply { pic(icon, size); setColorFilter(if (main) INK else TITLE); scaleType = ImageView.ScaleType.CENTER; isFocusable = true; isClickable = true; lit(this, if (main) ACCENT else BAR, r); setOnClickListener { act() } }
    fun flat(icon: Int, tint: Boolean = true, size: Int = 26, act: () -> Unit) = ImageView(this).apply { pic(icon, size); if (tint) setColorFilter(TITLE); scaleType = ImageView.ScaleType.CENTER; isFocusable = true; isClickable = true; lit(this, 0, 6); setOnClickListener { act() } }
    private fun chipButton(t: String, act: () -> Unit) = across().apply {
        isFocusable = true; isClickable = true; setPadding(dp(12), 0, dp(15), 0); minimumHeight = dp(42); lit(this, BAR, 7); setOnClickListener { act() }
        addView(ImageView(context).apply { setImageResource(R.drawable.ic_send); colorFilter = Skin.duo(TITLE) }, LinearLayout.LayoutParams(dp(22), dp(22)))
        addView(text(t, 14f, TITLE, true), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(8) })
    }
    fun button(t: String, main: Boolean, act: () -> Unit) = text(t, 15f, if (main) INK else TITLE, true).apply { isFocusable = true; isClickable = true; setPadding(dp(16), dp(9), dp(16), dp(9)); lit(this, if (main) ACCENT else PLAIN, 7); setOnClickListener { act() } }
    private fun who() = across().apply {
        besideIcon = ImageView(context).also { it.setColorFilter(TINT); addView(it, LinearLayout.LayoutParams(dp(if (tv) 17 else 22), dp(if (tv) 17 else 22))) }
        beside = text("", if (tv) 13f else 14f, SOFT).one().also { it.maxWidth = dp(260); addView(it, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(6) }) }
    }
    private fun times(tall: Int) = across().apply {
        clockNow = text("", if (tv && audio()) 14f else 15f, TITLE, true).also(::addView)
        bar = SeekLine(context).also { addView(it, LinearLayout.LayoutParams(0, dp(tall), 1f).apply { setMargins(dp(14), 0, dp(14), 0) }) }
        clockAll = text("", if (tv && audio()) 14f else 15f, TITLE, true).also(::addView)
    }

    private fun build() {
        root = FrameLayout(this).apply { setBackgroundColor(Color.BLACK) }
        val full = { FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT) }
        video = VLCVideoLayout(this)
        root.addView(video, full())
        lines = SubText(this).apply { typeface = font(true); visibility = View.GONE; isClickable = false; isFocusable = false }
        root.addView(lines, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM).apply { setMargins(dp(40), 0, dp(40), dp(if (tv) 30 else 22)) })
        subs = Subs(this, { follow.want() }, ::spoken, ::note)
        shelf = Shelf(this)
        root.addView(shelf.view, full())
        layer = FrameLayout(this).apply { visibility = View.GONE }
        root.addView(layer, full())
        dim = View(this).apply { setBackgroundColor(Color.BLACK); visibility = View.GONE; isClickable = false; isFocusable = false }
        root.addView(dim, full())
        told = text("", 16f, Color.WHITE, true).apply { background = round(0xFF1B1B1B.toInt(), 7); setPadding(dp(16), dp(10), dp(16), dp(10)); visibility = View.GONE }
        root.addView(told, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { setMargins(dp(24), dp(if (tv) 28 else 72), dp(24), 0) })
        wait = text("", 17f, Color.WHITE).apply { gravity = Gravity.CENTER; background = round(0xFF1B1B1B.toInt(), 9); setPadding(dp(24), dp(16), dp(24), dp(16)); visibility = View.GONE }
        root.addView(wait, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.CENTER))
        hud = across().apply { background = round(0xE61B1B1B.toInt(), 9); setPadding(dp(16), dp(11), dp(18), dp(11)); visibility = View.GONE }
        root.addView(hud, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin = dp(76) })
        sheet = FrameLayout(this).apply { visibility = View.GONE; setOnClickListener { closeSheet() }; isFocusable = false }
        root.addView(sheet, full())
        question = FrameLayout(this).apply { setBackgroundColor(0xB3000000.toInt()); visibility = View.GONE; isClickable = true; isFocusable = false }
        root.addView(question, full())
        if (tv) root.setOnClickListener { if (media != null && !remote()) show(false) } else root.setOnTouchListener(Touch(this, this))
        root.isFocusable = false      // seuls les boutons se choisissent à la télécommande
        setContentView(root)
        bars(!tv)
        leave(null)
    }

    private fun prompt(o: Offer) {
        val box = column(12).apply { background = round(BAR, 9); setPadding(dp(28), dp(24), dp(28), dp(24)) }
        box.addView(text("${o.from} veut lire ici", 21f, bold = true).apply { gravity = Gravity.CENTER })
        box.addView(text("Il pourra aussi lancer la suite, mettre en pause et régler le son.", 15f, SOFT).apply { gravity = Gravity.CENTER; maxWidth = dp(360) })
        val row = across().apply { gravity = Gravity.CENTER; setPadding(0, dp(8), 0, 0) }
        val yes = button("Accepter", true) { reply(true) }
        val no = button("Refuser", false) { reply(false) }
        row.addView(yes); row.addView(no, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(18) })
        // télé : seul le bouton choisi est bleu, on le voit du canapé
        if (tv) for (b in listOf(yes, no)) {
            val on = Ring(resources.displayMetrics.density, ACCENT, 7); val off = round(PLAIN, 7)
            fun paint(f: Boolean) { b.background = if (f) on else off; b.setTextColor(if (f) INK else TITLE) }
            b.setOnFocusChangeListener { _, f -> paint(f) }; paint(false)
        }
        box.addView(row); loose(box)      // sinon le contour du bouton choisi est coupé
        box.addView(text("La question n’est posée qu’une fois par appareil.", 13f, SOFT).apply { gravity = Gravity.CENTER })
        question.removeAllViews()
        question.addView(box, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.CENTER).apply { setMargins(dp(24), dp(24), dp(24), dp(24)) })
        yes.isFocusableInTouchMode = true
        question.tag = yes
        asking(true)
        yes.requestFocus()
        yes.post { if (!question.hasFocus()) yes.requestFocus() }      // une fois dessiné : avant, Android peut refuser
    }
    /** Une appli ne peut pas régler le rétroéclairage d'une télé : on assombrit l'image, sans jamais l'éteindre. */
    private fun shade(v: Int) { dim.alpha = (100 - v.coerceIn(10, 100)) / 100f * 0.95f; dim.visibility = if (v >= 100) View.GONE else View.VISIBLE }

    // ---- passer d'un écran à l'autre en douceur

    /** Ce qui apparaît ou disparaît juste après cet appel le fait en fondu : bibliothèque, lecteur, feuilles. */
    private fun soft() = android.transition.TransitionManager.beginDelayedTransition(root, android.transition.Fade().apply { duration = 200; addTarget(shelf.view); addTarget(layer); addTarget(sheet) })
    /** Dans le lecteur : la pochette grandit ou laisse la place, le reste s'efface. */
    private fun reshape() = android.transition.TransitionManager.beginDelayedTransition(layer, android.transition.TransitionSet().apply {
        ordering = android.transition.TransitionSet.ORDERING_TOGETHER; duration = 260
        addTransition(android.transition.ChangeBounds().apply { cover?.let(::addTarget) }); addTransition(android.transition.Fade().apply { (chrome + column).forEach(::addTarget); if (chrome.isEmpty()) cover?.let(::addTarget) })
    })
    private fun View.glide(x: Float, y: Float, ms: Long = 240) = animate().translationX(x).translationY(y).setDuration(ms).setInterpolator(android.view.animation.DecelerateInterpolator(1.8f)).withEndAction(null)

    /** Tant que la question est là, rien derrière ne peut être choisi, même si la bibliothèque se redessine. */
    private fun asking(on: Boolean) {
        val was = question.visibility == View.VISIBLE
        for (v in listOf(shelf.view, layer, sheet)) (v as ViewGroup).descendantFocusability = if (on) ViewGroup.FOCUS_BLOCK_DESCENDANTS else ViewGroup.FOCUS_BEFORE_DESCENDANTS
        question.visibility = if (on) View.VISIBLE else View.GONE
        if (on && !was) { question.alpha = 0f; question.animate().alpha(1f).setDuration(180) }
        if (on || !was) return
        if (media0()) shelf.focus() else if (tv && media != null && sheet.visibility != View.VISIBLE) playButton?.requestFocus()
    }
    private fun reply(yes: Boolean) { reply?.offer(yes); asking(false) }
}

private val MEDIA = (KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE..KeyEvent.KEYCODE_MEDIA_FAST_FORWARD) + KeyEvent.KEYCODE_MEDIA_PLAY + KeyEvent.KEYCODE_MEDIA_PAUSE

/** Ce qui est choisi à la télécommande : le fond, puis un trait bleu de 2,5 à 2,5 du bord. [gap] : marge gardée à gauche, à droite et dessous. */
class Ring(private val d: Float, private val fill: Int, private val r: Int, private val gap: Int = 0) : android.graphics.drawable.Drawable() {
    private val p = Paint(Paint.ANTI_ALIAS_FLAG); private val at = android.graphics.RectF()
    override fun draw(g: Canvas) {
        at.set(bounds); at.left += gap * d; at.right -= gap * d; at.bottom -= gap * d
        p.style = Paint.Style.FILL; p.color = fill; g.drawRoundRect(at, r * d, r * d, p)
        at.inset(-3.75f * d, -3.75f * d)
        p.style = Paint.Style.STROKE; p.strokeWidth = 2.5f * d; p.color = TINT; g.drawRoundRect(at, (r + 3.75f) * d, (r + 3.75f) * d, p)
    }
    override fun setAlpha(a: Int) {}
    override fun setColorFilter(f: android.graphics.ColorFilter?) {}
    @Deprecated("demandé par Android") override fun getOpacity() = android.graphics.PixelFormat.TRANSLUCENT
}

/** Un dessin à la taille voulue. */
class Sized(d: android.graphics.drawable.Drawable, private val size: Int) : android.graphics.drawable.DrawableWrapper(d) { override fun getIntrinsicWidth() = size; override fun getIntrinsicHeight() = size }

/** Les images d'une musique : sa pochette, ou le dessin de RLC propre au titre, de plus en plus ouvert. */
class Look(val ground: Int, val ring: Boolean) { var art: Bitmap? = null; var glow: Bitmap? = null; var back: Bitmap? = null; val rings = arrayOfNulls<Bitmap>(10) }

/** Le halo de RLC, aux mêmes mesures que sur le PC : la lumière gonfle avec les basses, le dessin s'ouvre et tourne lentement. */
class Cover(c: Context, private val round: Float = 0f) : View(c) {
    /** Seule à l'écran : l'image grandit, sa lumière autour. */
    var alone = false
        set(v) { field = v; (background as GradientDrawable).cornerRadius = if (v) 0f else round * resources.displayMetrics.density; invalidateOutline(); invalidate() }
    private var big = 0f
    var wide = 1f                    // seule à l'écran : un peu plus grande
    var look: Look? = null
        set(v) { field = v; shade = null; invalidate() }
    var pulse: ((FloatArray) -> Boolean)? = null
    private var icon: android.graphics.drawable.Drawable? = null
    private var shade: android.graphics.RadialGradient? = null
    private val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG); private val at = android.graphics.RectF()
    private val now = FloatArray(2); private val heard = FloatArray(2); private var turn = 0f; private var last = 0L
    init { clipToOutline = true; background = GradientDrawable().apply { setColor(Color.BLACK); cornerRadius = round * resources.displayMetrics.density } }
    fun icon(id: Int) { icon = context.getDrawable(id); invalidate() }
    override fun onSizeChanged(w: Int, h: Int, a: Int, b: Int) { shade = null }
    fun lit(c: Int, k: Float) = Color.rgb((Color.red(c) * k).toInt().coerceAtMost(255), (Color.green(c) * k).toInt().coerceAtMost(255), (Color.blue(c) * k).toInt().coerceAtMost(255))
    private fun put(g: Canvas, b: Bitmap, w: Float, h: Float = w, a: Float = 1f) { p.alpha = (a * 255).toInt().coerceIn(0, 255); at.set(-w / 2, -h / 2, w / 2, h / 2); g.drawBitmap(b, null, at, p); p.alpha = 255 }
    override fun onDraw(g: Canvas) {
        val (w, h) = width.toFloat() to height.toFloat()
        val l = look ?: return
        val t = SystemClock.uptimeMillis(); val dt = (t - last).coerceIn(0, 100) / 33f; last = t
        val on = pulse?.invoke(heard) == true
        for (i in 0..1) now[i] = if (on) heard[i] else now[i] * Math.pow(0.85, dt.toDouble()).toFloat()      // en pause, tout retombe
        if (on) turn = (turn + 0.12f * dt) % 360f
        val low = now[0]
        // téléphone : la pochette remplit son carré, comme sur la maquette
        val whole = round > 0 && !alone
        big += ((if (alone) 1f else 0f) - big) * minOf(1f, 0.16f * dt)
        val k = (if (whole) minOf(h, w) else minOf(h, w * (0.8f + 0.2f * big)) * wide) / 360f
        val full = l.art?.takeIf { whole && !l.ring && icon == null }
        if (full != null) {
            val s = maxOf(w / full.width, h / full.height) * (1 + 0.025f * low)
            g.save(); g.translate(w / 2, h / 2); put(g, full, full.width * s, full.height * s); g.restore()
            if (on || low > 0.004f) postInvalidateDelayed(16)
            return
        }
        if (shade == null) shade = android.graphics.RadialGradient(w / 2, h / 2, Math.hypot(w / 2.0, h / 2.0).toFloat(), intArrayOf(lit(l.ground, 1.25f), lit(l.ground, 1 / 1.6f), lit(l.ground, 1 / 1.6f)), floatArrayOf(0f, 0.8f, 1f), android.graphics.Shader.TileMode.CLAMP)
        p.shader = shade; g.drawRect(0f, 0f, w, h, p); p.shader = null
        g.save(); g.translate(w / 2, h / 2)
        icon?.let { val r = (minOf(w, h) * 0.13f).toInt(); it.setBounds(-r, -r, r, r); it.draw(g); g.restore(); return }
        l.back?.let { val s = maxOf(w / it.width, h / it.height); put(g, it, it.width * s, it.height * s) }
        l.glow?.let { put(g, it, (if (l.ring) 460 + 150 * low else (330 + 130 * low) * (1 + 0.4f * big)) * k, a = 0.35f + 0.6f * minOf(1f, low)) }
        if (!l.ring) l.art?.let {
            val s = 190 * k * (1 + 0.55f * big) * (1 + 0.025f * low); val r = it.width / it.height.toFloat()
            val (a, b) = s * minOf(1f, r) to s / maxOf(1f, r)
            g.save(); val path = clip; path.reset(); at.set(-a / 2, -b / 2, a / 2, b / 2); path.addRoundRect(at, s * 0.03f, s * 0.03f, android.graphics.Path.Direction.CW); g.clipPath(path); put(g, it, a, b); g.restore()
        } else {
            val i = ((now[0] * 0.45f + now[1] * 0.55f) * 9).roundToInt().coerceIn(0, 9)
            (l.rings[i] ?: l.rings.lastOrNull { it != null } ?: l.art)?.let { g.save(); g.rotate(turn); put(g, it, 270 * k * (1 + 0.2f * big) * (1 + 0.05f * low)); g.restore() }
            p.color = Color.WHITE; g.drawCircle(0f, 0f, (24 + 13 * low) * k / 2, p); p.color = Color.BLACK
        }
        g.restore()
        if (on || low > 0.004f || now[1] > 0.004f || abs(big - (if (alone) 1f else 0f)) > 0.005f) postInvalidateDelayed(16)
    }
    private val clip = android.graphics.Path()
}

/** La barre de lecture de RLC : un bloc uni pour une vidéo, la forme du son pour une musique, et la poignée blanche. */
class SeekLine(c: Context) : View(c) {
    var value = 0f
        set(v) { field = v.coerceIn(0f, 1f); invalidate() }
    var wave: FloatArray? = null
        set(v) {
            val now = SystemClock.uptimeMillis()
            if (v == null) { if (field != null || since == 0L) since = now; grown = 0 }
            else if (field == null && since > 0) grown = now      // elle arrive pendant qu'on l'attendait : elle pousse
            field = v; invalidate()
        }
    var song = false                                   // une musique : on attend sa forme
        set(v) { if (v && !field) since = SystemClock.uptimeMillis(); field = v; invalidate() }
    private var since = 0L; private var grown = 0L
    private var gleam: LinearGradient? = null; private val shift = Matrix()
    var tint = TITLE
    var plain = false                                  // une simple ligne, pour le volume
    var held = false; private set
    var moved: ((Float, Boolean) -> Unit)? = null
    private val p = Paint(Paint.ANTI_ALIAS_FLAG)
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (moved == null) return false
        val v = (e.x / width).coerceIn(0f, 1f)
        when (e.action) {
            MotionEvent.ACTION_DOWN -> { parent.requestDisallowInterceptTouchEvent(true); held = true; value = v; moved?.invoke(v, false) }
            MotionEvent.ACTION_MOVE -> { value = v; moved?.invoke(v, false) }
            MotionEvent.ACTION_UP -> { held = false; value = v; moved?.invoke(v, true) }
            MotionEvent.ACTION_CANCEL -> held = false
        }
        return true
    }
    override fun onDraw(g: Canvas) {
        val d = resources.displayMetrics.density
        val (w, h) = width.toFloat() to height.toFloat()
        if (plain) {
            val (a, b) = h / 2 - 3 * d to h / 2 + 3 * d
            p.color = LIFT; g.drawRoundRect(0f, a, w, b, 3 * d, 3 * d, p)
            p.color = tint; g.drawRoundRect(0f, a, w * value, b, 3 * d, 3 * d, p)
            return
        }
        p.color = HOLLOW; g.drawRoundRect(0f, 0f, w, h, 4 * d, 4 * d, p)
        val x = d + value * (w - 6 * d)
        val l = wave
        if (l != null && l.isNotEmpty()) {
            val t = if (grown == 0L) 2f else (SystemClock.uptimeMillis() - grown) / 650f
            if (t < 1f) postInvalidateOnAnimation() else grown = 0
            val step = 4.8f * d; val n = (w / step).toInt()
            for (i in 0 until n) {
                // de gauche à droite, chaque trait part de la ligne et monte à sa hauteur
                val up = 1 - (1 - ((t - 0.5f * i / n) / 0.5f).coerceIn(0f, 1f)).pow(3)
                val k = d + (l[(i * l.size / n).coerceAtMost(l.size - 1)].coerceIn(0.06f, 1f) * (h - 6 * d) / 2 - d) * up
                p.color = if (i * step < x) ACCENT else GREY
                g.drawRoundRect(i * step + d, h / 2 - k, i * step + 3.4f * d, h / 2 + k, d / 2, d / 2, p)
            }
        } else if (song) {
            p.color = EDGE; g.drawRoundRect(d, h / 2 - d, w - d, h / 2 + d, d, d, p)
            p.color = ACCENT; g.drawRoundRect(d, h / 2 - d, x, h / 2 + d, d, d, p)
            val t = SystemClock.uptimeMillis() - since
            if (l == null && t < 60_000) {                // un reflet passe de gauche à droite tant qu'on mesure
                val r = w * 0.3f
                val s = gleam ?: LinearGradient(0f, 0f, 1f, 0f, intArrayOf(0x00FFFFFF, Color.WHITE, 0x00FFFFFF), null, Shader.TileMode.CLAMP).also { gleam = it }
                val at = -r + (w + r) * (t % 1300) / 1300f
                shift.setScale(r, 1f); shift.postTranslate(at, 0f); s.setLocalMatrix(shift)
                p.color = Color.WHITE; p.shader = s; g.drawRoundRect(max(d, at), h / 2 - 1.5f * d, min(w - d, at + r), h / 2 + 1.5f * d, d, d, p); p.shader = null
                postInvalidateOnAnimation()
            }
        } else { p.color = DIM; g.drawRoundRect(d, d, x + 3 * d, h - d, 2 * d, 2 * d, p) }
        p.color = Color.WHITE; g.drawRoundRect(x, d, x + 4 * d, h - d, 1.5f * d, 1.5f * d, p)
    }
}
