package fr.nasbyoni.app

import android.content.Context

/** Adresse du NAS mémorisée (http://192.168.1.20 ou http://nasbyoni.local). */
object Prefs {
    private const val FILE = "nasbyoni"
    private const val KEY_URL = "url"

    fun url(ctx: Context): String? =
        ctx.getSharedPreferences(FILE, Context.MODE_PRIVATE).getString(KEY_URL, null)

    fun setUrl(ctx: Context, url: String?) {
        ctx.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit().apply {
            if (url == null) remove(KEY_URL) else putString(KEY_URL, url)
        }.apply()
    }

    private fun sp(ctx: Context) = ctx.getSharedPreferences(FILE, Context.MODE_PRIVATE)
    fun str(ctx: Context, k: String): String? = sp(ctx).getString(k, null)
    fun setStr(ctx: Context, k: String, v: String?) = sp(ctx).edit().apply { if (v == null) remove(k) else putString(k, v) }.apply()
    fun bool(ctx: Context, k: String, def: Boolean = false) = sp(ctx).getBoolean(k, def)
    fun setBool(ctx: Context, k: String, v: Boolean) = sp(ctx).edit().putBoolean(k, v).apply()
    fun long(ctx: Context, k: String, def: Long = 0) = sp(ctx).getLong(k, def)
    fun setLong(ctx: Context, k: String, v: Long) = sp(ctx).edit().putLong(k, v).apply()

    /** jeton d'appareil (notifications + envoi de fichiers) */
    fun deviceToken(ctx: Context) = str(ctx, "device_token")

    /** « 192.168.1.20 » → « http://192.168.1.20 » ; garde le port et https si précisés. */
    fun normalize(input: String): String? {
        var s = input.trim().trimEnd('/')
        if (s.isEmpty()) return null
        if (!s.startsWith("http://") && !s.startsWith("https://")) s = "http://$s"
        val u = runCatching { java.net.URI(s) }.getOrNull() ?: return null
        if (u.host.isNullOrBlank()) return null
        val port = if (u.port > 0) ":${u.port}" else ""
        return "${u.scheme}://${u.host}$port"
    }
}
