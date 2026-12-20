package fr.nasbyoni.app

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.MediaStore
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.work.*
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.*
import java.util.concurrent.TimeUnit

object Jobs {
    const val CH_ALERTS = "alerts"
    const val CH_BACKUP = "backup"

    fun channels(ctx: Context) {
        if (Build.VERSION.SDK_INT < 26) return
        val nm = ctx.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CH_ALERTS, "Alertes du NAS", NotificationManager.IMPORTANCE_HIGH))
        nm.createNotificationChannel(NotificationChannel(CH_BACKUP, "Sauvegarde du téléphone", NotificationManager.IMPORTANCE_LOW))
    }

    /** Planifie les tâches de fond selon les réglages. */
    fun schedule(ctx: Context) {
        val wm = WorkManager.getInstance(ctx)
        if (Prefs.deviceToken(ctx) == null) {
            wm.cancelUniqueWork("notify"); wm.cancelUniqueWork("backup"); return
        }
        channels(ctx)
        val net = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()
        wm.enqueueUniquePeriodicWork("notify", ExistingPeriodicWorkPolicy.KEEP,
            PeriodicWorkRequestBuilder<NotifyWorker>(15, TimeUnit.MINUTES).setConstraints(net).build())
        if (Prefs.bool(ctx, "backup_enabled")) {
            val c = Constraints.Builder()
                .setRequiredNetworkType(if (Prefs.bool(ctx, "backup_wifi", true)) NetworkType.UNMETERED else NetworkType.CONNECTED)
                .setRequiresCharging(Prefs.bool(ctx, "backup_charging"))
                .build()
            wm.enqueueUniquePeriodicWork("backup", ExistingPeriodicWorkPolicy.UPDATE,
                PeriodicWorkRequestBuilder<BackupWorker>(1, TimeUnit.HOURS).setConstraints(c).build())
        } else {
            wm.cancelUniqueWork("backup")
        }
    }

    fun backupNow(ctx: Context) {
        val c = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()
        WorkManager.getInstance(ctx).enqueueUniqueWork("backup-now", ExistingWorkPolicy.KEEP,
            OneTimeWorkRequestBuilder<BackupWorker>().setConstraints(c).build())
    }

    fun canNotify(ctx: Context) = Build.VERSION.SDK_INT < 33 ||
        ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
}

/** Récupère les alertes du NAS et les affiche comme notifications Android. */
class NotifyWorker(ctx: Context, p: WorkerParameters) : Worker(ctx, p) {
    override fun doWork(): Result {
        val ctx = applicationContext
        return try {
            val since = Prefs.long(ctx, "notify_since")
            val r = Net.getJson(ctx, "/api/device/poll?since=$since") as JSONObject
            val items = r.getJSONArray("items")
            val host = r.optString("host", "NAS")
            for (i in 0 until items.length()) {
                val it = items.getJSONObject(i)
                show(ctx, it.getInt("id"), "$host : ${it.getString("title")}", it.getString("body"), it.getString("level"))
            }
            Prefs.setLong(ctx, "notify_since", r.getLong("last"))
            Result.success()
        } catch (e: Net.HttpError) {
            if (e.code == 401) Result.success() else Result.retry()
        } catch (e: Exception) {
            Result.retry()
        }
    }

    private fun show(ctx: Context, id: Int, title: String, body: String, level: String) {
        if (!Jobs.canNotify(ctx)) return
        val open = PendingIntent.getActivity(ctx, 0, Intent(ctx, SetupActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n = NotificationCompat.Builder(ctx, Jobs.CH_ALERTS)
            .setSmallIcon(R.drawable.ic_stat)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setPriority(if (level == "critical") NotificationCompat.PRIORITY_MAX else NotificationCompat.PRIORITY_HIGH)
            .setColor(when (level) { "critical" -> 0xFFFF4D6D.toInt(); "warning" -> 0xFFFFB547.toInt(); "ok" -> 0xFF2FD18B.toInt(); else -> 0xFF7C5CFF.toInt() })
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        try { NotificationManagerCompat.from(ctx).notify(1000 + id, n) } catch (_: SecurityException) {}
    }
}

/** Sauvegarde automatique des photos (et vidéos) vers le NAS, rangées par mois. */
class BackupWorker(ctx: Context, p: WorkerParameters) : Worker(ctx, p) {
    override fun doWork(): Result {
        val ctx = applicationContext
        val dest = Prefs.str(ctx, "backup_dest") ?: return Result.success()
        if (!hasMediaPermission(ctx)) return Result.success()
        var count = 0
        var watermark = Prefs.long(ctx, "backup_watermark")
        val videos = Prefs.bool(ctx, "backup_videos", true)
        val month = SimpleDateFormat("yyyy-MM", Locale.ROOT)
        val uris = mutableListOf(MediaStore.Images.Media.EXTERNAL_CONTENT_URI)
        if (videos) uris.add(MediaStore.Video.Media.EXTERNAL_CONTENT_URI)
        // on rassemble images et vidéos puis on envoie dans l'ordre chronologique
        data class Item(val uri: android.net.Uri, val name: String, val added: Long, val taken: Long)
        val items = mutableListOf<Item>()
        for (base in uris) {
            val proj = arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.DATE_ADDED, MediaStore.MediaColumns.DATE_TAKEN)
            ctx.contentResolver.query(base, proj, "${MediaStore.MediaColumns.DATE_ADDED} > ?", arrayOf(watermark.toString()),
                "${MediaStore.MediaColumns.DATE_ADDED} ASC")?.use { c ->
                while (c.moveToNext()) {
                    items.add(Item(ContentUris.withAppendedId(base, c.getLong(0)), c.getString(1) ?: "media", c.getLong(2), c.getLong(3)))
                }
            }
        }
        items.sortBy { it.added }
        for (it in items) {
            if (isStopped) break
            val folder = "$dest/" + month.format(Date(if (it.taken > 0) it.taken else it.added * 1000))
            try {
                progress(ctx, "Envoi de ${it.name}", count, items.size)
                Net.upload(ctx, folder, it.uri, it.name)
                count++
                watermark = it.added
                Prefs.setLong(ctx, "backup_watermark", watermark)
            } catch (e: Net.HttpError) {
                Prefs.setStr(ctx, "backup_error", e.message)
                cancel(ctx)
                return if (e.code == 401 || e.code == 403) Result.failure() else Result.retry()
            } catch (e: Exception) {
                Prefs.setStr(ctx, "backup_error", e.message)
                cancel(ctx)
                return Result.retry()
            }
        }
        cancel(ctx)
        Prefs.setStr(ctx, "backup_error", null)
        Prefs.setLong(ctx, "backup_last", System.currentTimeMillis())
        Prefs.setLong(ctx, "backup_count", Prefs.long(ctx, "backup_count") + count)
        return Result.success()
    }

    private fun progress(ctx: Context, text: String, done: Int, total: Int) {
        if (!Jobs.canNotify(ctx)) return
        Jobs.channels(ctx)
        val n = NotificationCompat.Builder(ctx, Jobs.CH_BACKUP).setSmallIcon(R.drawable.ic_stat)
            .setContentTitle("Sauvegarde vers le NAS").setContentText(text).setProgress(total, done, false).setOngoing(true).setSilent(true).build()
        try { NotificationManagerCompat.from(ctx).notify(42, n) } catch (_: SecurityException) {}
    }
    private fun cancel(ctx: Context) = NotificationManagerCompat.from(ctx).cancel(42)

    companion object {
        fun hasMediaPermission(ctx: Context): Boolean = if (Build.VERSION.SDK_INT >= 33)
            ContextCompat.checkSelfPermission(ctx, Manifest.permission.READ_MEDIA_IMAGES) == PackageManager.PERMISSION_GRANTED
        else ContextCompat.checkSelfPermission(ctx, Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
    }
}
