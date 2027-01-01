package io.github.dimitrimabom.rlc

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlin.concurrent.thread

/** La mise à jour : un appui cherche, télécharge et vérifie ; Android demande ensuite de confirmer. Jamais de navigateur. */
object Fresh {
    enum class At { REST, LOOK, LOAD, READY }
    var at = At.REST; private set
    var version = ""; private set
    var got = 0L; private set
    var all = 0L; private set
    /** L'étape a changé : la page se refait. */
    var turned: () -> Unit = {}
    /** La barre avance. */
    var moved: (() -> Unit)? = null
    var told: (String) -> Unit = {}
    private val ui = Handler(Looper.getMainLooper())
    @Volatile private var turn = 0
    private var file: File? = null

    private fun to(s: At) { at = s; moved = null; turned() }
    private class Found(val v: String, val url: String, val size: Long, val hash: String)
    private fun num(v: String) = v.split('.').map { it.toIntOrNull() ?: 0 }
    private fun newer(a: String, b: String): Boolean { val x = num(a); val y = num(b); for (i in 0 until maxOf(x.size, y.size)) { val d = (x.getOrNull(i) ?: 0) - (y.getOrNull(i) ?: 0); if (d != 0) return d > 0 }; return false }
    private fun call(u: String) = (URL(u).openConnection() as HttpURLConnection).apply { connectTimeout = 10_000; readTimeout = 15_000; setRequestProperty("User-Agent", "RLC") }

    private fun look(): Found? {
        val c = call("https://api.github.com/repos/dimitrimabom/RLC/releases/latest")
        if (c.responseCode == 404) return null
        val l = JSONObject(c.inputStream.bufferedReader().readText()).getJSONArray("assets")
        // l'appli a son propre numéro, écrit dans le nom du fichier
        return (0 until l.length()).map(l::getJSONObject).firstNotNullOfOrNull { a ->
            val v = Regex("^RLC-(\\d+(?:\\.\\d+)+)\\.apk$").find(a.optString("name"))?.groupValues?.get(1); val u = a.optString("browser_download_url"); val h = a.optString("digest").removePrefix("sha256:")
            if (v != null && h.length == 64 && u.startsWith("https://github.com/dimitrimabom/RLC/")) Found(v, u, a.optLong("size"), h) else null
        }
    }
    private fun hash(f: File): String { val d = MessageDigest.getInstance("SHA-256"); f.inputStream().use { s -> val b = ByteArray(65536); while (true) { val n = s.read(b); if (n < 0) break; d.update(b, 0, n) } }; return d.digest().joinToString("") { "%02x".format(it) } }

    fun start(c: Context, mine: String) {
        if (at != At.REST) return
        val n = ++turn; val dir = File(c.cacheDir, "neuf"); to(At.LOOK)
        thread(isDaemon = true) {
            fun say(f: () -> Unit) { ui.post { if (n == turn) f() } }
            try {
                val f = look()
                if (f == null || !newer(f.v, mine)) { dir.deleteRecursively(); return@thread say { to(At.REST); told("RLC est à jour") } }
                say { version = f.v; got = 0; all = f.size; to(At.LOAD) }
                dir.mkdirs(); val out = File(dir, "RLC-${f.v}.apk")
                if (!out.exists() || hash(out) != f.hash) {
                    dir.listFiles()?.forEach { it.delete() }
                    val part = File(dir, "part"); var k = 0L; var last = 0L
                    call(f.url).inputStream.use { s -> part.outputStream().use { o -> val b = ByteArray(65536)
                        while (true) { if (n != turn) return@thread; val r = s.read(b); if (r < 0) break; o.write(b, 0, r); k += r; val t = System.currentTimeMillis(); if (t - last > 200) { last = t; val g = k; say { got = g; moved?.invoke() } } } } }
                    if (hash(part) != f.hash || !part.renameTo(out)) { part.delete(); return@thread say { to(At.REST); told("Le fichier reçu n’est pas le bon. Réessaie.") } }
                }
                say { file = out; to(At.READY) }
            } catch (e: Exception) { say { to(At.REST); told("La connexion s’est coupée. Réessaie, ta version marche toujours.") } }
        }
    }
    fun stop() { turn++; to(At.REST) }

    fun install(c: Context) {
        val f = file ?: return
        thread(isDaemon = true) {
            runCatching {
                val p = c.packageManager.packageInstaller
                val s = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(c.packageName); setSize(f.length()); if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED) }
                p.openSession(p.createSession(s)).use { x ->
                    x.openWrite("rlc", 0, f.length()).use { o -> f.inputStream().use { it.copyTo(o) }; x.fsync(o) }
                    c.getSharedPreferences("me", Context.MODE_PRIVATE).edit().putString("neuf", version).commit()
                    x.commit(PendingIntent.getBroadcast(c, 7, Intent(c, Renewed::class.java).setAction("rlc.install"), PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0).intentSender)
                }
            }.onFailure { ui.post { told("L’installation ne s’est pas faite") } }
        }
    }
}

/** Android répond : il veut une confirmation, ou c'est fait et RLC se rouvre. */
class Renewed : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        if (i.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            if (c.getSharedPreferences("me", Context.MODE_PRIVATE).contains("neuf")) runCatching { c.startActivity(Intent(c, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            return
        }
        when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> @Suppress("DEPRECATION") i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)?.let { runCatching { (MainActivity.live ?: c).startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } }
            PackageInstaller.STATUS_SUCCESS -> {}
            else -> { c.getSharedPreferences("me", Context.MODE_PRIVATE).edit().remove("neuf").apply(); Fresh.told("L’installation ne s’est pas faite. Ta version marche toujours.") }
        }
    }
}
