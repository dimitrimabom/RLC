package io.github.dimitrimabom.rlc

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.storage.StorageManager
import android.provider.MediaStore
import android.util.LruCache
import android.util.Size
import android.widget.ImageView
import java.io.File
import java.text.Normalizer
import java.util.concurrent.Executors

/** Un fichier de l'appareil. [title] : le nom du fichier pour une vidéo, le titre du morceau pour une musique. [link] : prêté par une autre appli, on ne connaît que cette adresse. */
class Track(val id: Long, val path: String, val title: String, val length: Long, val audio: Boolean, val added: Long, val size: Long, val uri: Uri, val album: String = "", val albumId: Long = 0, val artist: String = "", val no: Int = 0, val link: Uri? = null) {
    val file get() = if (link != null) title else path.substringAfterLast('/')
    val folder get() = path.substringBeforeLast('/')
    /** La liste est relue à chaque retour dans RLC : le même fichier reste le même, même relu. */
    override fun equals(other: Any?) = other is Track && other.path == path
    override fun hashCode() = path.hashCode()
    val plain by lazy { flat("$title $file $album $artist") }
    companion object { fun flat(s: String) = Normalizer.normalize(s, Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").lowercase() }
}
class Volume(val name: String, val path: String, val inner: Boolean)

/** Les vidéos et les musiques de l'appareil et de ce qui y est branché, telles qu'Android les range. Et ce qu'on en a déjà regardé. */
class Library(private val c: Context, private val changed: () -> Unit) {
    var videos = listOf<Track>(); private set
    var songs = listOf<Track>(); private set
    var volumes = listOf<Volume>(); private set
    var loaded = false; private set
    private val ui = Handler(Looper.getMainLooper())
    private val work = Executors.newSingleThreadExecutor()
    private val draw = Executors.newFixedThreadPool(3)
    private val later = Runnable { load() }
    private val watch = object : ContentObserver(ui) { override fun onChange(self: Boolean) { ui.removeCallbacks(later); ui.postDelayed(later, 1500) } }

    private val asks = if (Build.VERSION.SDK_INT >= 33) arrayOf(Manifest.permission.READ_MEDIA_VIDEO, Manifest.permission.READ_MEDIA_AUDIO) else arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
    fun missing() = asks.filter { c.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }.toTypedArray()
    fun allowed() = missing().size < asks.size
    fun start() { for (u in listOf(VIDEO, AUDIO)) runCatching { c.contentResolver.registerContentObserver(u, true, watch) }; load() }
    fun stop() { c.contentResolver.unregisterContentObserver(watch); ui.removeCallbacks(later) }
    fun close() { work.shutdownNow(); draw.shutdownNow(); quick.shutdownNow(); for (d in slow.values) d.shutdownNow(); kotlin.concurrent.thread { still.close() } }

    fun load() = runCatching { work.execute {
        val v = runCatching { read(false) }.getOrDefault(listOf()); val s = runCatching { read(true) }.getOrDefault(listOf())
        val d = drives(v + s)
        ui.post {
            val same = loaded && v.map { it.id } == videos.map { it.id } && s.map { it.id } == songs.map { it.id } && d.map { it.path } == volumes.map { it.path }
            videos = v; songs = s; volumes = d; loaded = true
            if (!same) changed()
        }
    } }.let { }
    private fun read(audio: Boolean): List<Track> {
        val base = arrayOf("_id", "_data", "title", "duration", "date_added", "_size", "_display_name")
        val out = ArrayList<Track>()
        c.contentResolver.query(if (audio) AUDIO else VIDEO, if (audio) base + arrayOf("album", "album_id", "artist", "track") else base, if (audio) "is_music != 0" else null, null, "date_added DESC")?.use { q ->
            while (q.moveToNext()) {
                val path = q.getString(1) ?: continue
                val id = q.getLong(0)
                fun known(i: Int, no: String) = q.getString(i)?.takeIf { it.isNotBlank() && it != "<unknown>" } ?: no
                out += if (audio) Track(id, path, known(2, path.substringAfterLast('/')), q.getLong(3), true, q.getLong(4), q.getLong(5), ContentUris.withAppendedId(AUDIO, id), known(7, "Album inconnu"), q.getLong(8), known(9, "Artiste inconnu"), q.getInt(10))
                else Track(id, path, path.substringAfterLast('/'), q.getLong(3), false, q.getLong(4), q.getLong(5), ContentUris.withAppendedId(VIDEO, id))
            }
        }
        return out
    }
    private fun drives(all: List<Track>): List<Volume> {
        val inner = Environment.getExternalStorageDirectory().path
        val out = arrayListOf(Volume("Stockage interne", inner, true))
        val known = (c.getSystemService(Context.STORAGE_SERVICE) as StorageManager).storageVolumes.filter { !it.isPrimary && it.state.startsWith(Environment.MEDIA_MOUNTED) }.mapNotNull { v -> v.uuid?.let { "/storage/$it" to v.getDescription(c) } }.toMap()
        val seen = all.filter { !it.path.startsWith("$inner/") }.mapNotNull { t -> t.path.split('/').takeIf { it.size > 3 && it[1] == "storage" }?.let { "/storage/" + it[2] } }
        for (p in (known.keys + seen).distinct()) out += Volume(known[p]?.takeIf { it.isNotBlank() } ?: "Clé USB", p, false)
        return out
    }
    fun drive(t: Track) = volumes.firstOrNull { t.path.startsWith(it.path + "/") }

    // ---- les images

    private val small = object : LruCache<Long, Bitmap>((Runtime.getRuntime().maxMemory() / 6).toInt()) { override fun sizeOf(k: Long, b: Bitmap) = b.byteCount }
    private val quick = Executors.newFixedThreadPool(2)                              // les aperçus déjà faits
    private val slow = HashMap<String, java.util.concurrent.ExecutorService>()       // un seul à la fois par disque branché : ses lectures se gênent
    private val still = Still(c)
    @Volatile private var opening = false; @Volatile private var film = false
    private val parked = ArrayList<() -> Unit>()
    /** Une vidéo qui s'ouvre a le disque pour elle seule ; pendant qu'elle joue, on ne prépare que les aperçus qu'on voit. */
    fun rest(open: Boolean, on: Boolean) { opening = open; film = on; if (!open && !on && parked.isNotEmpty()) { val l = parked.toList(); parked.clear(); l.forEach { it() } } }
    private val shelf by lazy { File(c.cacheDir, "vues").apply { mkdirs(); listFiles()?.takeIf { it.size > 3000 }?.sortedBy { it.lastModified() }?.take(1000)?.forEach { it.delete() } } }
    private val build by lazy { if (Build.VERSION.SDK_INT >= 28) c.packageManager.getPackageInfo(c.packageName, 0).longVersionCode else 0L }
    private fun slot(t: Track) = File(shelf, java.security.MessageDigest.getInstance("MD5").digest("${t.path}|${t.size}|${t.added}".toByteArray()).joinToString("") { "%02x".format(it) } + ".jpg")
    private fun kept(t: Track): Bitmap? = if (t.link != null) null else runCatching { slot(t).takeIf { it.exists() }?.let { BitmapFactory.decodeFile(it.path) } }.getOrNull()
    /** L'aperçu du fichier, fait une seule fois puis gardé. Rien si une vidéo a demandé le disque entre-temps. */
    private fun make(t: Track, side: Int): Bitmap? {
        kept(t)?.let { return it }
        val none = File(shelf, slot(t).name + "." + build)      // rien à en tirer : inutile de recommencer à chaque ouverture
        if (t.link == null && none.exists()) return Art.draw(t.file, t.audio, side)
        val b = image(t, side) ?: if (t.audio || t.link != null) null else still.take(t, side) { opening }
        if (b == null && opening && !t.audio) return null
        if (t.link == null) runCatching { if (b == null) none.createNewFile() else { val f = slot(t); val w = File(f.path + ".tmp" + Thread.currentThread().id); w.outputStream().use { b.compress(Bitmap.CompressFormat.JPEG, 88, it) }; w.renameTo(f) } }
        return b ?: Art.draw(t.file, t.audio, side)
    }
    fun into(t: Track, v: ImageView) {
        v.tag = t.id
        small.get(t.id)?.let { v.setImageBitmap(it); return }
        v.setImageDrawable(null)
        fun show(b: Bitmap) { ui.post { small.put(t.id, b); if (v.tag == t.id) v.setImageBitmap(b) } }
        val on = drive(t)?.takeIf { !it.inner }?.let { slow.getOrPut(it.path) { Executors.newSingleThreadExecutor() } } ?: draw
        runCatching { quick.execute {
            if (v.tag != t.id) return@execute
            kept(t)?.let { return@execute show(it) }
            runCatching { on.execute {
                val t0 = android.os.SystemClock.elapsedRealtime()
                while (opening && android.os.SystemClock.elapsedRealtime() - t0 < 15_000) Thread.sleep(100)
                if (v.tag != t.id) return@execute
                val b = if (film && !v.isShown) null else small.get(t.id) ?: make(t, if (t.audio) 320 else 480)
                if (b != null) show(b) else ui.post { val again = { if (v.tag == t.id) into(t, v) }; if (film || opening) parked += again else again() }
            } }
        } }
    }
    fun into(id: Long, v: ImageView) { (songs.firstOrNull { it.id == id } ?: videos.firstOrNull { it.id == id })?.let { into(it, v) } ?: v.setImageDrawable(null) }
    /** La petite image d'un titre, pour un autre appareil. */
    fun small(id: Long): Bitmap? = (songs.firstOrNull { it.id == id } ?: videos.firstOrNull { it.id == id })?.let { t -> small.get(id) ?: make(t, if (t.audio) 320 else 480) ?: Art.draw(t.file, t.audio, 320) }
    /** L'image du fichier : sa pochette, ou une image de la vidéo. Rien s'il n'en a pas. */
    private fun image(t: Track, side: Int): Bitmap? = if (t.audio) sleeve(t, side) else runCatching {
        if (Build.VERSION.SDK_INT >= 29) c.contentResolver.loadThumbnail(t.uri, Size(side, side * 9 / 16), null)
        else @Suppress("DEPRECATION") MediaStore.Video.Thumbnails.getThumbnail(c.contentResolver, t.id, MediaStore.Video.Thumbnails.MINI_KIND, null)
    }.getOrNull() ?: runCatching { MediaMetadataRetriever().run { try { setDataSource(t.path); getFrameAtTime(minOf(t.length * 100, 10_000_000L)) } finally { release() } } }.getOrNull()?.let { Bitmap.createScaledBitmap(it, side, maxOf(1, side * it.height / it.width), true) }
    fun sleeve(t: Track, side: Int): Bitmap? = runCatching {
        val r = MediaMetadataRetriever()
        val b = try { if (t.link != null) r.setDataSource(c, t.link) else r.setDataSource(t.path); r.embeddedPicture } finally { r.release() }
        val f = if (b == null) File(t.folder).let { d -> listOf("cover.jpg", "folder.jpg", "Folder.jpg", "cover.png", "AlbumArt.jpg").map { File(d, it) }.firstOrNull { it.canRead() } }?.readBytes() else b
        f?.let { d ->
            val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }; BitmapFactory.decodeByteArray(d, 0, d.size, o)
            o.inJustDecodeBounds = false; o.inSampleSize = 1; while (maxOf(o.outWidth, o.outHeight) / (o.inSampleSize * 2) >= side) o.inSampleSize *= 2
            BitmapFactory.decodeByteArray(d, 0, d.size, o)
        }
    }.getOrNull()

    // ---- ce qu'on a déjà regardé ou écouté : chemin → où, sur combien, quand

    private val mem = c.getSharedPreferences("library", Context.MODE_PRIVATE)
    class Seen(val at: Long, val len: Long, val time: Long)
    private val seen = HashMap<String, Seen>().apply { for ((k, v) in mem.all) if (k.startsWith("v/")) (v as? String)?.split('|')?.mapNotNull { it.toLongOrNull() }?.takeIf { it.size == 3 }?.let { put(k.drop(1), Seen(it[0], it[1], it[2])) } }
    fun seen(t: Track) = seen[t.path]
    fun mark(t: Track, at: Long, len: Long) {
        // sans liste : seule une vidéo à moitié vue garde sa place
        if (!keepList && (t.audio || at <= 10_000 || at >= len * 0.95)) { if (seen.remove(t.path) != null) mem.edit().remove("v" + t.path).apply(); return }
        val s = Seen(at, len, System.currentTimeMillis()); seen[t.path] = s; mem.edit().putString("v" + t.path, "${s.at}|${s.len}|${s.time}").apply() }
    /** Où reprendre une vidéo : nulle part si elle est à peine commencée ou presque finie. */
    fun resume(t: Track): Long { val s = seen[t.path] ?: return 0; return if (s.at > 10_000 && s.at < s.len * 0.95) s.at else 0 }
    fun part(t: Track): Float { val s = seen[t.path] ?: return -1f; return if (resume(t) > 0) s.at.toFloat() / s.len else -1f }
    fun started() = videos.filter { resume(it) > 0 }.sortedByDescending { seen[it.path]?.time }
    /** Ce qui a été lu ici, le dernier d'abord ; une vidéo à reprendre est déjà montrée ailleurs. */
    fun heard() = if (!keepList) listOf() else songs.filter { it.path in seen }.sortedByDescending { seen[it.path]?.time }
    fun watched() = if (!keepList) listOf() else videos.filter { it.path in seen && resume(it) == 0L }.sortedByDescending { seen[it.path]?.time }
    fun likes() = (videos + songs).filter(::liked)
    private val likes = HashSet(mem.getStringSet("likes", setOf())!!)
    fun liked(t: Track) = t.path in likes
    fun like(t: Track) { if (!likes.add(t.path)) likes.remove(t.path); mem.edit().putStringSet("likes", HashSet(likes)).apply() }
    /** Un fichier supprimé ne laisse rien derrière lui. */
    fun forget(t: Track) { seen.remove(t.path); likes.remove(t.path); mem.edit().remove("v" + t.path).putStringSet("likes", HashSet(likes)).apply(); load() }
    fun wipe() { seen.clear(); val e = mem.edit(); for (k in mem.all.keys) if (k.startsWith("v/")) e.remove(k); e.apply(); load() }
    private val big = c.packageManager.hasSystemFeature("android.software.leanback")
    var theme: Int get() = mem.getInt("theme", 1); set(v) = mem.edit().putInt("theme", v).apply()
    var hue: Int get() = mem.getInt("hue", 0); set(v) = mem.edit().putInt("hue", v).apply()
    /** La durée d'un saut, en millièmes de seconde. */
    var jump: Long get() = mem.getLong("jump", if (big) 15_000 else 10_000); set(v) = mem.edit().putLong("jump", v).apply()
    var speed: Float get() = mem.getFloat("speed", 1f); set(v) = mem.edit().putFloat("speed", v).apply()
    var chain: Boolean get() = mem.getBoolean("chain", true); set(v) = mem.edit().putBoolean("chain", v).apply()
    var keepList: Boolean get() = mem.getBoolean("list", true); set(v) = mem.edit().putBoolean("list", v).apply()
    var audLang: String get() = mem.getString("audLang", "")!!; set(v) = mem.edit().putString("audLang", v).apply()
    var subLang: String get() = mem.getString("subLang", "")!!; set(v) = mem.edit().putString("subLang", v).apply()
    var subSize: Int get() = mem.getInt("subSize", 1); set(v) = mem.edit().putInt("subSize", v).apply()
    var subHue: Int get() = mem.getInt("subHue", 0); set(v) = mem.edit().putInt("subHue", v).apply()
    var saver: Boolean get() = mem.getBoolean("saver", true); set(v) = mem.edit().putBoolean("saver", v).apply()
    var keepPlace: Boolean get() = mem.getBoolean("place", true); set(v) = mem.edit().putBoolean("place", v).apply()
    var sort: Int get() = mem.getInt("sort", 0); set(v) = mem.edit().putInt("sort", v).apply()

    fun find(q: String, audio: Boolean): List<Track> { val w = Track.flat(q.trim()).split(' ').filter { it.isNotEmpty() }; return if (w.isEmpty()) listOf() else (if (audio) songs else videos).filter { t -> w.all { it in t.plain } } }

    companion object { val VIDEO: Uri = MediaStore.Video.Media.EXTERNAL_CONTENT_URI; val AUDIO: Uri = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI }
}
