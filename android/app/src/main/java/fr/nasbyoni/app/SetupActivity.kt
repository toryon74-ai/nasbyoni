package fr.nasbyoni.app

import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.text.InputType
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.*
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/** Premier écran : trouver le NAS (automatiquement ou par son adresse) puis ouvrir l'interface. */
class SetupActivity : AppCompatActivity() {
    private lateinit var found: LinearLayout
    private lateinit var status: TextView
    private lateinit var input: EditText
    private var discovery: Discovery? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val change = intent.getBooleanExtra("change", false)
        val saved = Prefs.url(this)
        if (saved != null && !change) {
            open(saved)
            return
        }
        buildUi(saved)
        discovery = Discovery(this) { name, url -> addFound(name, url) }.also { it.start() }
    }

    override fun onDestroy() {
        discovery?.stop()
        super.onDestroy()
    }

    private fun dp(v: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()
    private fun card(): GradientDrawable = GradientDrawable().apply { cornerRadius = dp(14).toFloat(); setColor(getColor(R.color.card)) }

    private fun buildUi(saved: String?) {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(56), dp(24), dp(24))
            setBackgroundColor(getColor(R.color.bg))
        }
        val logo = ImageView(this).apply { setImageResource(R.mipmap.ic_launcher) }
        root.addView(logo, LinearLayout.LayoutParams(dp(72), dp(72)).apply { gravity = Gravity.CENTER_HORIZONTAL })
        root.addView(TextView(this).apply {
            text = "nasbyoni"; setTextColor(getColor(R.color.text)); textSize = 28f; typeface = Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER; setPadding(0, dp(12), 0, dp(4))
        })
        root.addView(TextView(this).apply {
            text = "Connectez-vous à votre NAS"; setTextColor(getColor(R.color.muted)); gravity = Gravity.CENTER; textSize = 15f
            setPadding(0, 0, 0, dp(28))
        })
        status = TextView(this).apply { text = "Recherche des NAS sur le réseau…"; setTextColor(getColor(R.color.muted)); textSize = 13f }
        root.addView(status)
        found = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(0, dp(8), 0, dp(20)) }
        root.addView(found)

        root.addView(TextView(this).apply { text = "Ou saisissez son adresse"; setTextColor(getColor(R.color.muted)); textSize = 13f })
        input = EditText(this).apply {
            hint = "192.168.1.20  ou  nasbyoni.local"
            setText(saved?.removePrefix("http://") ?: "")
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            imeOptions = EditorInfo.IME_ACTION_GO
            setTextColor(getColor(R.color.text)); setHintTextColor(getColor(R.color.muted))
            background = card(); setPadding(dp(14), dp(12), dp(14), dp(12))
            setOnEditorActionListener { _, id, _ -> if (id == EditorInfo.IME_ACTION_GO) { tryUrl(text.toString()); true } else false }
        }
        root.addView(input, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(6) })
        val btn = Button(this).apply {
            text = "Se connecter"; isAllCaps = false; setTextColor(Color.WHITE); textSize = 16f
            background = GradientDrawable().apply { cornerRadius = dp(14).toFloat(); setColor(getColor(R.color.accent)) }
            setOnClickListener { tryUrl(input.text.toString()) }
        }
        root.addView(btn, LinearLayout.LayoutParams(-1, dp(52)).apply { topMargin = dp(14) })
        root.addView(TextView(this).apply {
            text = "L'adresse s'affiche sur l'écran du NAS. Hors de chez vous, utilisez l'app d'accès à distance installée depuis la boutique (Tailscale, ZeroTier…)."
            setTextColor(getColor(R.color.muted)); textSize = 12f; setPadding(0, dp(18), 0, 0)
        })
        setContentView(ScrollView(this).apply { isFillViewport = true; addView(root) })
    }

    private fun addFound(name: String, url: String) {
        status.text = "NAS trouvés sur le réseau"
        found.addView(TextView(this).apply {
            text = "▣  $name\n     ${url.removePrefix("http://")}"
            setTextColor(getColor(R.color.text)); textSize = 15f
            background = card(); setPadding(dp(16), dp(14), dp(16), dp(14))
            setOnClickListener { tryUrl(url) }
        }, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(8) })
    }

    private fun tryUrl(raw: String) {
        val url = Prefs.normalize(raw) ?: run { toast("Adresse invalide"); return }
        status.text = "Connexion à ${url.removePrefix("http://")}…"
        thread {
            val ok = runCatching {
                val c = URL("$url/api/setup/status").openConnection() as HttpURLConnection
                c.connectTimeout = 4000; c.readTimeout = 4000
                val body = c.inputStream.bufferedReader().readText()
                c.responseCode == 200 && JSONObject(body).has("needs_setup")
            }.getOrDefault(false)
            runOnUiThread {
                if (ok) { Prefs.setUrl(this, url); open(url) }
                else { status.text = "Pas de NAS nasbyoni à cette adresse"; toast("Impossible de joindre $url") }
            }
        }
    }

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_SHORT).show()

    private fun open(url: String) {
        startActivity(Intent(this, MainActivity::class.java).putExtra("url", url))
        finish()
    }
}
