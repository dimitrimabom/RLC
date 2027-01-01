package io.github.dimitrimabom.rlc

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build

/** Garde la musique en marche quand on quitte l'écran de RLC, avec ses commandes dans les notifications, sur l'écran verrouillé et sur les écouteurs. */
class Keep : Service() {
    override fun onBind(i: Intent?) = null
    override fun onStartCommand(i: Intent?, f: Int, id: Int): Int {
        i?.action?.let { a -> act?.invoke(a) }
        val n = card
        if (n == null) { stopSelf(); return START_NOT_STICKY }
        // même s'il n'y a déjà plus rien à garder : Android ferme l'appli qui promet cette annonce et ne la fait pas
        if (Build.VERSION.SDK_INT >= 29) startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK) else startForeground(1, n)
        if (!up) stopSelf()
        return START_NOT_STICKY
    }

    companion object {
        var act: ((String) -> Unit)? = null
        private var card: Notification? = null
        private var session: MediaSession? = null
        fun show(c: Context, title: String, sub: String, art: Bitmap?, playing: Boolean, at: Long, len: Long) {
            val s = session ?: MediaSession(c, "RLC").also { m ->
                session = m
                m.setCallback(object : MediaSession.Callback() {
                    override fun onPlay() { act?.invoke("play") }
                    override fun onPause() { act?.invoke("pause") }
                    override fun onSkipToNext() { act?.invoke("next") }
                    override fun onSkipToPrevious() { act?.invoke("prev") }
                    override fun onStop() { act?.invoke("pause") }
                    override fun onSeekTo(t: Long) { act?.invoke("seek $t") }
                })
                m.isActive = true
            }
            s.setMetadata(MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, title).putString(MediaMetadata.METADATA_KEY_ARTIST, sub).putLong(MediaMetadata.METADATA_KEY_DURATION, len).apply { art?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }.build())
            s.setPlaybackState(PlaybackState.Builder().setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO).setState(if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED, at, 1f).build())
            val m = c.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val b = if (Build.VERSION.SDK_INT >= 26) { m.createNotificationChannel(NotificationChannel("play", "Lecture en cours", NotificationManager.IMPORTANCE_LOW)); Notification.Builder(c, "play") } else @Suppress("DEPRECATION") Notification.Builder(c)
            fun key(icon: Int, name: String, a: String) = Notification.Action.Builder(Icon.createWithResource(c, icon), name, PendingIntent.getService(c, a.hashCode(), Intent(c, Keep::class.java).setAction(a), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)).build()
            card = b.setSmallIcon(R.drawable.ic_music).setContentTitle(title).setContentText(sub).setLargeIcon(art).setOngoing(playing).setVisibility(Notification.VISIBILITY_PUBLIC)
                .setContentIntent(PendingIntent.getActivity(c, 0, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
                .addAction(key(R.drawable.ic_previous, "Précédent", "prev")).addAction(if (playing) key(R.drawable.ic_pause, "Pause", "pause") else key(R.drawable.ic_play, "Lire", "play")).addAction(key(R.drawable.ic_next, "Suivant", "next"))
                .setStyle(Notification.MediaStyle().setMediaSession(s.sessionToken).setShowActionsInCompactView(0, 1, 2)).build()
            if (up) m.notify(1, card) else up = runCatching { val i = Intent(c, Keep::class.java); if (Build.VERSION.SDK_INT >= 26) c.startForegroundService(i) else c.startService(i) }.isSuccess
        }
        private var up = false
        fun hide(c: Context) { session?.release(); session = null; if (up) { up = false; c.stopService(Intent(c, Keep::class.java)) } }
    }
}
