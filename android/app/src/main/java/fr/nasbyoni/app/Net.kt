package fr.nasbyoni.app

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import org.json.JSONArray
import org.json.JSONObject
import java.io.DataOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/** Appels à l'API du NAS avec le jeton d'appareil. */
object Net {
    class HttpError(val code: Int, msg: String) : Exception(msg)

    private fun open(ctx: Context, path: String): HttpURLConnection {
        val base = Prefs.url(ctx) ?: throw HttpError(0, "NAS non configuré")
        val tok = Prefs.deviceToken(ctx) ?: throw HttpError(401, "téléphone non associé")
        val c = URL(base + path).openConnection() as HttpURLConnection
        c.connectTimeout = 8000
        c.readTimeout = 60000
        c.setRequestProperty("X-Device-Token", tok)
        return c
    }

    fun getJson(ctx: Context, path: String): Any {
        val c = open(ctx, path)
        val code = c.responseCode
        val body = (if (code < 400) c.inputStream else c.errorStream)?.bufferedReader()?.readText() ?: ""
        if (code >= 400) throw HttpError(code, body)
        return if (body.trimStart().startsWith("[")) JSONArray(body) else JSONObject(body)
    }

    fun displayName(ctx: Context, uri: Uri): String {
        ctx.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0)?.let { n -> return n }
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "fichier"
    }

    /** Envoi d'un fichier en flux (multipart, sans tout charger en mémoire). */
    fun upload(ctx: Context, dir: String, uri: Uri, name: String = displayName(ctx, uri), onProgress: (Long) -> Unit = {}) {
        val boundary = "----nasbyoni" + System.nanoTime()
        val c = open(ctx, "/api/device/upload?path=" + URLEncoder.encode(dir, "UTF-8"))
        c.requestMethod = "POST"
        c.doOutput = true
        c.setChunkedStreamingMode(256 * 1024)
        c.setRequestProperty("Content-Type", "multipart/form-data; boundary=$boundary")
        val safe = name.replace("\"", "_").replace("\r", "").replace("\n", "")
        DataOutputStream(c.outputStream).use { out ->
            out.writeBytes("--$boundary\r\n")
            out.write("Content-Disposition: form-data; name=\"file\"; filename=\"$safe\"\r\n".toByteArray(Charsets.UTF_8))
            out.writeBytes("Content-Type: application/octet-stream\r\n\r\n")
            ctx.contentResolver.openInputStream(uri)?.use { inp ->
                val buf = ByteArray(256 * 1024)
                var total = 0L
                while (true) {
                    val n = inp.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    total += n
                    onProgress(total)
                }
            } ?: throw HttpError(0, "fichier illisible")
            out.writeBytes("\r\n--$boundary--\r\n")
        }
        val code = c.responseCode
        if (code >= 400) {
            val body = c.errorStream?.bufferedReader()?.readText() ?: ""
            throw HttpError(code, runCatching { JSONObject(body).getString("error") }.getOrDefault("HTTP $code"))
        }
        c.inputStream.close()
    }
}
