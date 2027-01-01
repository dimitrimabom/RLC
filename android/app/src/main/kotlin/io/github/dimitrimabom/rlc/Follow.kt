package io.github.dimitrimabom.rlc

import android.content.Context
import android.net.Uri
import android.os.SystemClock
import org.json.JSONObject
import org.videolan.libvlc.LibVLC
import org.videolan.libvlc.Media
import org.videolan.libvlc.MediaPlayer
import java.util.Locale
import java.util.concurrent.Executors
import kotlin.math.abs

/**
 * Lit ce que le PC annonce, à la seconde où il le dit. Tout se passe sur le fil de l'écran, sauf VLC :
 * il peut attendre le réseau, on ne lui parle que depuis `engine`, sinon la télécommande se fige.
 */
class Follow(private val c: Context, private val note: (String) -> Unit, private val say: (JSONObject) -> Unit, private val look: () -> Unit, private val ended: () -> Unit, private val sized: (Long) -> Unit) {
    // sans moteur de texte : à la première image, il parcourt toutes les polices de l'appareil, et une télé peut y passer
    // près d'une minute. À remettre avec les sous-titres, préparé en arrière-plan.
    private val vlc = LibVLC(c, arrayListOf("--network-caching=1500", "--text-renderer=none"))
    val player = MediaPlayer(vlc)
    private val engine = Executors.newSingleThreadExecutor()
    private fun vlc(f: () -> Unit) { runCatching { engine.execute { runCatching(f).onFailure { note("erreur VLC : $it") } } } }

    var n = 0; private set              // le numéro de la lecture en cours, 0 si rien n'est ouvert ici
    var ready = false; private set      // la première image est passée
    var failed = false; private set
    var percent = 0f; private set
    private var busy = false            // VLC recharge
    private var running = false
    private var turn = 0
    private var volume = 100
    private var speed = 1f              // la vitesse voulue, hors rattrapage
    // l'heure du PC : où il en était, et quand il l'a dit
    private var refAt = 0L; private var refRun = false; private var refRate = 1f; private var refTime = 0L
    private var calm = 0L               // pas de correction avant cet instant, VLC se remet d'un saut
    private var drift = 0f; private var samples = 0
    private var bent = false            // vitesse un peu changée, le temps de rattraper
    private var lead = 250L             // ce que coûte un saut sur cet appareil
    private var jumped = 0L; private var jumped0 = 0L

    init {
        player.setEventListener { e ->
            if (n > 0) when (e.type) {
                MediaPlayer.Event.TimeChanged -> tick(e.timeChanged)
                MediaPlayer.Event.Buffering -> buffering(e.buffering)
                MediaPlayer.Event.Playing -> note("lecture")
                MediaPlayer.Event.Paused -> note("pause")
                MediaPlayer.Event.Vout -> note("image : ${e.voutCount}")
                MediaPlayer.Event.LengthChanged -> { long = e.lengthChanged; if (own) sized(long) else say(JSONObject().put("k", "len").put("n", n).put("v", long)) }
                MediaPlayer.Event.EndReached -> { note("fin"); if (lent && !ready) { failed = true; look() } else if (own) ended() else say(JSONObject().put("k", "end").put("n", n)) }
                MediaPlayer.Event.EncounteredError -> { note("lecture impossible"); failed = true; look() }
            }
        }
    }

    /** Ce que les réglages demandent à VLC pour une vidéo d'ici : les langues. */
    var extra: () -> List<String> = { listOf() }
    /** Un fichier d'ici : c'est la lecture elle-même qui donne l'heure, il n'y a personne à suivre. */
    private var own = false
    private var lent = false            // prêté par une autre appli : illisible, on le dit et on reste là
    private var hand: android.os.ParcelFileDescriptor? = null      // ce fichier, gardé ouvert tant que VLC le lit ; ne sert que sur `engine`
    private var ts: Ts? = null; private var book: java.io.FileInputStream? = null      // un .ts d'ici : on y cherche ses images complètes ; ne sert que sur `engine`
    private fun shutBook() { ts = null; runCatching { book?.close() }; book = null }
    var long = 0L; private set
    fun want(): Long = refAt + if (refRun && !(own && (busy || !ready))) ((SystemClock.elapsedRealtime() - refTime) * refRate).toLong() else 0
    val playing get() = refRun
    /** Le PC attend que tout le monde soit prêt : ça va jouer. */
    var held = false; private set

    fun open(url: String, m: JSONObject) {
        n = m.getInt("n"); own = m.optBoolean("own"); lent = url.startsWith("content:"); long = 0; ready = false; failed = false; busy = false; running = true; percent = 0f; bent = false; samples = 0; drift = 0f
        val mine = ++turn
        refAt = m.optLong("at"); refRun = false; refTime = SystemClock.elapsedRealtime()
        note("ouvre, reprise a $refAt")
        val at = refAt; val far = lent; val more = if (own && !m.optBoolean("audio")) extra() else listOf()
        vlc {
            if (mine != turn) return@vlc
            val old = hand; hand = null; shutBook()
            if (far) try { hand = c.contentResolver.openFileDescriptor(Uri.parse(url), "r")!! } catch (e: Exception) {
                note("fichier refuse : ${e.javaClass.simpleName}"); player.stop(); old?.close()
                later.post { if (mine == turn) { failed = true; look() } }
                return@vlc
            }
            if (own && !m.optBoolean("audio")) runCatching { ts = Ts.of((hand?.let { java.io.FileInputStream(it.fileDescriptor) } ?: java.io.FileInputStream(Uri.parse(url).path!!).also { book = it }).channel) }
            // un .ts range parfois le son très en retard sur l'image : sans assez d'avance, il arrive trop tard et VLC le jette
            val slow = ts != null || Regex("\\.(ts|m2ts|mts)$", RegexOption.IGNORE_CASE).containsMatchIn(Uri.parse(url).path ?: "")
            val go = ts?.land(-1, at) ?: at
            if (ts != null) note("fichier .ts, depart a $go")
            val x = hand?.let { Media(vlc, it.fileDescriptor) } ?: Media(vlc, Uri.parse(url))
            x.setHWDecoderEnabled(true, false)
            x.addOption(":network-caching=" + if (m.optBoolean("audio")) 250 else if (slow) 1500 else 700)      // après : la ligne du dessus remet une seconde et demie
            if (own) x.addOption(":file-caching=" + if (slow) 1500 else 300)
            x.addOption(":no-sub-autodetect-file")      // VLC parcourait tout le dossier avant d'ouvrir
            more.forEach(x::addOption)
            if (go > 500) x.addOption(String.format(Locale.ROOT, ":start-time=%.3f", go / 1000.0))
            player.media = x
            x.release()
            player.play()
            old?.close()
            player.volume = volume
            if (speed != 1f) player.rate = speed
            note("demande a VLC")
        }
        look()
    }
    /** Sans rien lire ici, l'heure continue de suivre : c'est ce qu'il faut à la télécommande. */
    fun shut() { if (n > 0) { turn++; vlc { player.stop(); hand?.close(); hand = null; shutBook(); note("arrete") } }; n = 0; own = false; lent = false; long = 0; ready = false; busy = false; running = false; failed = false }
    fun volume(v: Int) { volume = v.coerceIn(0, 100); vlc { player.volume = volume } }

    fun clock(m: JSONObject) {
        held = m.optBoolean("wait")
        val before = want()
        refAt = m.optLong("at"); refRun = m.optBoolean("run"); refRate = m.optDouble("rate", 1.0).toFloat(); refTime = SystemClock.elapsedRealtime()
        if (n == 0 || m.optInt("n") != n) return
        if (speed != refRate) { speed = refRate; bent = false; samples = 0; val r = refRate; vlc { player.rate = r } }
        if (!ready) return
        // un saut compte même si le précédent charge encore
        if (abs(want() - before) > 700) seek(want() + if (refRun && !own) lead else 0)
        if (busy) return
        if (refRun && !running) { running = true; calm = SystemClock.elapsedRealtime() + 600; samples = 0; vlc { player.play() } }
        if (!refRun && running) { running = false; vlc { player.pause() } }
    }

    private fun buffering(p: Float) {
        percent = p
        if (ready && running) {
            if (p < 100f && !busy) { busy = true; note("recharge"); if (!own) say(JSONObject().put("k", "wait").put("n", n)) }
            if (p >= 100f && busy) { busy = false; if (jumped > 0) { lead = ((lead + SystemClock.elapsedRealtime() - jumped) / 2).coerceIn(50, 1500); jumped = 0 }; settle() }
        }
        look()
    }
    private fun tick(at: Long) {
        if (!ready) {
            ready = true; note("premiere image a $at"); if (own) refAt = at; settle(); look()
            if (!own && abs(want() - at) > 1500) seek(want())      // quelqu'un a avancé pendant l'ouverture
            return
        }
        if (own) { if (!busy && SystemClock.elapsedRealtime() >= calm) { refAt = at; refTime = SystemClock.elapsedRealtime() } }
        else if (running && refRun && !busy) correct(at)
    }
    /** « Suivant » vient d'être demandé : le son d'avant se tait tout de suite. */
    fun quiet() { if (n > 0 && ready) vlc { player.pause() } }
    /** Prêt : on attend le départ si le PC n'est pas parti. */
    private fun settle() {
        calm = SystemClock.elapsedRealtime() + if (own) 300 else 800; samples = 0
        if (own) refTime = SystemClock.elapsedRealtime()
        if (!refRun) { running = false; vlc { player.pause() } }
        say(JSONObject().put("k", "ready").put("n", n))
    }
    private val later = android.os.Handler(android.os.Looper.getMainLooper())
    private val last = Runnable { if (n > 0 && ready) seek(want() + if (refRun && !own) lead else 0) }
    private fun seek(to: Long) {
        // barre traînée : dix sauts par seconde se gênent, seul le dernier compte
        later.removeCallbacks(last)
        if (SystemClock.elapsedRealtime() - jumped0 < 350) { later.postDelayed(last, 200); return }
        jumped0 = SystemClock.elapsedRealtime()
        note("saut")
        calm = SystemClock.elapsedRealtime() + if (own) 500 else 1500; samples = 0; jumped = SystemClock.elapsedRealtime()
        if (bent) { bent = false; vlc { player.rate = refRate } }
        vlc { val go = to.coerceAtLeast(0); player.time = ts?.land(player.time, go) ?: go }
    }
    /** Petit écart : on lit un peu plus vite ou un peu moins vite, sans que ça s'entende. Grand écart : on saute. */
    private fun correct(at: Long) {
        val t = SystemClock.elapsedRealtime()
        if (t < calm) return
        val d = (at - want()).toFloat()
        drift = if (samples == 0) d else drift * 0.7f + d * 0.3f
        if (++samples < 6) return
        if (abs(drift) > 1500) { note("ecart ${drift.toInt()} ms"); return seek(want() + lead) }
        if (!bent && abs(drift) > 80) { bent = true; note("ecart ${drift.toInt()} ms"); val r = refRate * if (drift > 0) 0.95f else 1.05f; vlc { player.rate = r } }
        else if (bent && abs(drift) < 25) { bent = false; val r = refRate; vlc { player.rate = r }; note("cale") }
    }
    /** Remplir l'écran en rognant, ou montrer toute l'image. */
    fun fill(on: Boolean) { runCatching { player.videoScale = if (on) MediaPlayer.ScaleType.SURFACE_FIT_SCREEN else MediaPlayer.ScaleType.SURFACE_BEST_FIT } }
    fun release() { turn++; n = 0; vlc { player.stop(); hand?.close(); hand = null; shutBook(); player.setEventListener(null); player.release(); vlc.release() }; engine.shutdown() }
    /** Une fois VLC arrêté. */
    fun after(f: () -> Unit) = vlc(f)
}
