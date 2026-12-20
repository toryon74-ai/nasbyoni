package fr.nasbyoni.app

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONArray
import kotlin.concurrent.thread

/** « Partager › Envoyer sur le NAS » depuis n'importe quelle appli. */
class ShareActivity : AppCompatActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Prefs.deviceToken(this) == null) {
            Toast.makeText(this, "Associez d'abord ce téléphone dans l'appli nasbyoni (Paramètres › Application mobile)", Toast.LENGTH_LONG).show()
            finish(); return
        }
        @Suppress("DEPRECATION")
        val uris: List<Uri> = when (intent.action) {
            Intent.ACTION_SEND -> listOfNotNull(if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else intent.getParcelableExtra(Intent.EXTRA_STREAM))
            Intent.ACTION_SEND_MULTIPLE -> (if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java) else intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)) ?: emptyList()
            else -> emptyList()
        }
        if (uris.isEmpty()) { Toast.makeText(this, "Rien à envoyer", Toast.LENGTH_SHORT).show(); finish(); return }
        val pad = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 24f, resources.displayMetrics).toInt()
        val label = TextView(this).apply { textSize = 16f; setTextColor(getColor(R.color.text)); gravity = Gravity.CENTER; text = "Envoi sur le NAS…" }
        val bar = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply { max = uris.size }
        setContentView(LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; gravity = Gravity.CENTER; setPadding(pad, pad, pad, pad); setBackgroundColor(getColor(R.color.bg)); addView(label); addView(bar) })
        thread {
            var ok = 0
            var err: String? = null
            val dest = Prefs.str(this, "share_dest") ?: runCatching {
                (Net.getJson(this, "/api/device/roots") as JSONArray).getJSONObject(0).getString("path") + "/Envoyés depuis le téléphone"
            }.getOrNull()
            if (dest == null) err = "NAS injoignable"
            else for ((i, u) in uris.withIndex()) {
                val name = Net.displayName(this, u)
                runOnUiThread { label.text = "Envoi de $name (${i + 1}/${uris.size})"; bar.progress = i }
                try { Net.upload(this, dest, u, name); ok++ } catch (e: Exception) { err = e.message }
            }
            runOnUiThread {
                Toast.makeText(this, if (err == null) "$ok fichier(s) envoyé(s) sur le NAS" else "$ok envoyé(s) — erreur : $err", Toast.LENGTH_LONG).show()
                finish()
            }
        }
    }
}
