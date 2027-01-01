package io.github.dimitrimabom.rlc

import android.net.Uri
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * La lecture des fichiers de l'appareil. Elle tient la place du PC : mêmes phrases reçues, mêmes phrases rendues,
 * pour que l'écran de lecture soit le même dans les deux cas.
 */
class Local(private val lib: Library, private val follow: Follow, private val out: (JSONObject) -> Unit, private val focus: (Boolean) -> Unit) {
    var on = false; private set
    private val list = ArrayList<Track>()
    private var before: List<Track>? = null      // l'ordre d'avant l'aléatoire
    private var i = 0; private var n = 500_000
    private var repeat = false
    var away = false                       // la lecture se fait sur un autre appareil
    private val running get() = follow.playing || follow.held
    var loop = false; private set          // la même vidéo, encore et encore
    private var found = listOf<Track>()
    private var saved = 0L
    var rate = 1f; private set             // la vitesse choisie pour cette lecture
    /** La minuterie demande de s'arrêter là. */
    var halt: () -> Boolean = { false }
    val now get() = if (on) list.getOrNull(i) else null
    /** Le titre que la file jouera ensuite. */
    val next get() = if (!on) null else list.getOrNull(i + 1) ?: if (repeat && list.size > 1) list[0] else null

    fun start(l: List<Track>, at: Int, from: Long = -1, mix: Boolean = false) {
        rate = lib.speed
        list.clear(); list.addAll(l); before = null; i = at.coerceIn(0, (l.size - 1).coerceAtLeast(0)); on = l.isNotEmpty()
        if (mix) { before = l; list.shuffle(); i = 0 }
        open(from)
    }
    private fun open(from: Long = -1, round: Boolean = false) {
        val t = now ?: return
        n++; saved = 0
        val at = if (from >= 0) from else if (t.audio || !lib.keepPlace) 0 else lib.resume(t)
        out(JSONObject().put("k", "media").put("n", n).put("own", true).put("round", round).put("title", t.title).put("song", if (t.audio) t.title else "").put("audio", t.audio).put("len", t.length).put("at", at).put("url", (t.link ?: Uri.fromFile(File(t.path))).toString()))
        queue(); focus(true); clock(true, at)
        if (t.audio) lib.mark(t, 0, t.length)
    }
    /** La même lecture, ailleurs ou de retour ici. */
    fun again(at: Long, run: Boolean) { if (!on) return; open(at); if (!run) clock(false, at) }
    fun clock() { if (on) clock(running) }
    fun add(t: List<Track>) { if (!on) return start(t, 0); list.addAll(t); before = before?.plus(t); queue() }
    private fun clock(run: Boolean, at: Long = follow.want(), rate: Double = if (now?.audio == true) 1.0 else this.rate.toDouble()) = out(JSONObject().put("k", "clock").put("n", n).put("at", at).put("run", run).put("rate", rate))
    private fun queue() {
        val from = (i - 100).coerceAtLeast(0)
        val l = JSONArray(); for (t in list.subList(from, minOf(list.size, i + 400))) l.put(JSONArray().put(t.title).put(t.length).put(t.audio).put(t.id))
        out(JSONObject().put("k", "queue").put("list", l).put("from", from).put("i", i).put("all", list.size).put("shuffle", before != null).put("repeat", repeat))
    }
    /** Toutes les quelques secondes, et quand on s'arrête : la place est gardée pour la prochaine fois. */
    fun save(force: Boolean = false) {
        val t = now ?: return
        if (t.audio || !(follow.ready || away)) return
        val at = follow.want()
        if (!force && Math.abs(at - saved) < 5000) return
        saved = at; val len = follow.long.takeIf { it > 0 } ?: t.length
        if (len > 0) lib.mark(t, at, len)
    }
    fun length(l: Long) { val t = now ?: return; if (t.length <= 0) out(JSONObject().put("k", "clock").put("n", n).put("at", follow.want()).put("run", running).put("len", l)) }
    fun ended() {
        val t = now ?: return
        if (!t.audio) lib.mark(t, follow.long.coerceAtLeast(t.length), follow.long.coerceAtLeast(t.length))
        if (halt() || !t.audio && !loop && !lib.chain) { on = false; focus(false); return out(JSONObject().put("k", "idle")) }
        if (loop && !t.audio) return open(0, true)
        if (i + 1 < list.size) { i++; open() } else if (repeat) { i = 0; open(0) } else { on = false; focus(false); out(JSONObject().put("k", "idle")) }
    }
    /** Un fichier supprimé quitte la file ; s'il jouait, on passe au suivant, ou on s'arrête. */
    fun gone(t: Track) {
        before = before?.filter { it.path != t.path }
        val k = list.indexOfFirst { it.path == t.path }
        if (!on || k < 0) return
        list.removeAt(k)
        if (k < i) i-- else if (k == i) { if (list.isEmpty()) { on = false; focus(false); return out(JSONObject().put("k", "idle")) }; i = i.coerceAtMost(list.size - 1); return open() }
        queue()
    }
    fun stop() { if (!on) return; save(true); on = false; focus(false) }

    fun hear(j: JSONObject) {
        if (j.optString("k") == "find") { val q = j.optString("q"); found = if (q.isBlank()) lib.songs.take(60) + lib.videos.take(20) else (lib.find(q, true) + lib.find(q, false)).take(100); val l = JSONArray(); for (t in found) l.put(JSONArray().put(t.title).put(t.length).put(t.audio).put(t.id)); out(JSONObject().put("k", "found").put("list", l)); return }
        if (!on) return
        val at = j.optInt("i", -1)
        when (j.optString("k")) {
            "play" -> { focus(true); clock(true) }
            "pause" -> { clock(false); save(true) }
            "seek" -> clock(running, j.optLong("to"))
            "fast" -> if (j.optBoolean("on")) clock(true, rate = 2.0) else clock(true)
            "rate" -> { rate = j.optDouble("v", 1.0).toFloat(); clock(running) }
            "next" -> if (i + 1 < list.size) { save(true); i++; open() } else if (repeat) { i = 0; open() }
            "prev" -> if (i > 0) { save(true); i--; open() } else clock(running, 0)
            "pick" -> if (at in list.indices) { save(true); i = at; open() }
            "shuffle" -> { val t = now; val b = before; if (b == null) { before = list.toList(); val rest = list.filterIndexed { k, _ -> k != i }.shuffled(); list.clear(); t?.let(list::add); list.addAll(rest); i = 0 } else { list.clear(); list.addAll(b); before = null; i = list.indexOf(t).coerceAtLeast(0) }; queue() }
            "loop" -> { loop = !loop; queue(); out(JSONObject().put("k", "note").put("t", if (loop) "Lecture en boucle" else "Lecture en boucle arrêtée")) }
            "repeat" -> { repeat = !repeat; queue() }
            "drop" -> if (at in list.indices && at != i) { val t = list.removeAt(at); before = before?.minus(t); if (at < i) i--; queue() }
            "move" -> { val to = j.optInt("to", -1); if (at in list.indices && to in list.indices) { val t = now; list.add(to, list.removeAt(at)); i = list.indexOf(t); queue() } }
            "add" -> found.getOrNull(at)?.let { add(listOf(it)); out(JSONObject().put("k", "note").put("t", "${it.title} ajouté à la file")) }
            "vol" -> out(JSONObject().put("k", "vol").put("v", j.optInt("v", 100)))
        }
    }
}
