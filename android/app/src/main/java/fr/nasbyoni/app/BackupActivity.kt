package fr.nasbyoni.app

import android.Manifest
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.View
import android.widget.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONArray
import java.text.DateFormat
import java.util.Date
import kotlin.concurrent.thread

/** Réglages de la sauvegarde du téléphone vers le NAS. */
class BackupActivity : AppCompatActivity() {
    private lateinit var status: TextView
    private lateinit var roots: Spinner
    private lateinit var sub: EditText
    private var rootPaths: List<String> = emptyList()

    private val askPerms = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { refresh() }

    private fun dp(v: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()
    private fun card() = GradientDrawable().apply { cornerRadius = dp(14).toFloat(); setColor(getColor(R.color.card)) }
    private fun text(s: String, size: Float = 15f, muted: Boolean = false, bold: Boolean = false) = TextView(this).apply {
        text = s; textSize = size; setTextColor(getColor(if (muted) R.color.muted else R.color.text)); if (bold) typeface = Typeface.DEFAULT_BOLD
        setPadding(0, dp(4), 0, dp(4))
    }
    private fun check(label: String, key: String, def: Boolean, onChange: () -> Unit = {}) = CheckBox(this).apply {
        text = label; setTextColor(getColor(R.color.text)); isChecked = Prefs.bool(this@BackupActivity, key, def)
        setOnCheckedChangeListener { _, v -> Prefs.setBool(this@BackupActivity, key, v); onChange() }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(dp(20), dp(28), dp(20), dp(20)); setBackgroundColor(getColor(R.color.bg)) }
        root.addView(text("Sauvegarde du téléphone", 24f, bold = true))
        if (Prefs.deviceToken(this) == null) {
            root.addView(text("Associez d'abord ce téléphone au NAS : dans l'appli, ouvrez Paramètres › Application mobile › « Associer ce téléphone ».", muted = true))
            setContentView(root); return
        }
        root.addView(text("Vos photos et vidéos sont envoyées sur le NAS, rangées par mois. Rien n'est supprimé du téléphone.", muted = true))

        val sw = Switch(this).apply {
            text = "Sauvegarde automatique"; textSize = 17f; setTextColor(getColor(R.color.text))
            isChecked = Prefs.bool(this@BackupActivity, "backup_enabled")
            setOnCheckedChangeListener { _, v ->
                if (v && Prefs.long(this@BackupActivity, "backup_watermark") == 0L && !Prefs.bool(this@BackupActivity, "backup_all")) {
                    // par défaut : seulement les nouvelles photos (pas tout l'historique d'un coup)
                    Prefs.setLong(this@BackupActivity, "backup_watermark", System.currentTimeMillis() / 1000)
                }
                Prefs.setBool(this@BackupActivity, "backup_enabled", v); saveDest(); Jobs.schedule(this@BackupActivity); askPermissions()
            }
        }
        root.addView(sw, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(14) })
        root.addView(check("Seulement en Wi-Fi", "backup_wifi", true) { Jobs.schedule(this) })
        root.addView(check("Seulement pendant la charge", "backup_charging", false) { Jobs.schedule(this) })
        root.addView(check("Inclure les vidéos", "backup_videos", true))
        root.addView(check("Envoyer aussi toutes les photos déjà présentes", "backup_all", false) {
            if (Prefs.bool(this, "backup_all")) Prefs.setLong(this, "backup_watermark", 0)
        })

        root.addView(text("Dossier sur le NAS", bold = true).apply { setPadding(0, dp(16), 0, 0) })
        roots = Spinner(this)
        root.addView(roots)
        sub = EditText(this).apply {
            setText(Prefs.str(this@BackupActivity, "backup_sub") ?: "Photos/${Build.MODEL}")
            setTextColor(getColor(R.color.text)); background = card(); setPadding(dp(12), dp(10), dp(12), dp(10))
        }
        root.addView(sub, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(6) })

        val now = Button(this).apply {
            text = "Sauvegarder maintenant"; isAllCaps = false; setTextColor(0xFFFFFFFF.toInt())
            background = GradientDrawable().apply { cornerRadius = dp(14).toFloat(); setColor(getColor(R.color.accent)) }
            setOnClickListener { saveDest(); askPermissions(); Jobs.backupNow(this@BackupActivity); Toast.makeText(this@BackupActivity, "Sauvegarde lancée", Toast.LENGTH_SHORT).show() }
        }
        root.addView(now, LinearLayout.LayoutParams(-1, dp(50)).apply { topMargin = dp(16) })
        status = text("", 13f, muted = true)
        root.addView(status)
        root.addView(text("Astuce : depuis la galerie ou n'importe quelle appli, « Partager › Envoyer sur le NAS » envoie un fichier dans « Envoyés depuis le téléphone ».", 12f, muted = true))
        setContentView(ScrollView(this).apply { addView(root) })
        loadRoots()
        refresh()
    }

    private fun loadRoots() = thread {
        val list = runCatching { (Net.getJson(this, "/api/device/roots") as JSONArray).let { a -> (0 until a.length()).map { a.getJSONObject(it).getString("path") } } }
            .getOrDefault(emptyList())
        runOnUiThread {
            rootPaths = list
            roots.adapter = ArrayAdapter(this, android.R.layout.simple_spinner_dropdown_item, list)
            val cur = Prefs.str(this, "backup_root")
            list.indexOf(cur).takeIf { it >= 0 }?.let { roots.setSelection(it) }
            roots.onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(p: AdapterView<*>?, v: View?, pos: Int, id: Long) = saveDest()
                override fun onNothingSelected(p: AdapterView<*>?) {}
            }
            if (list.isEmpty()) status.text = "Impossible de lire les dossiers du NAS (le téléphone est-il sur le même réseau ?)"
        }
    }

    private fun saveDest() {
        val r = rootPaths.getOrNull(roots.selectedItemPosition) ?: return
        val s = sub.text.toString().trim().trim('/').replace("..", "")
        Prefs.setStr(this, "backup_root", r)
        Prefs.setStr(this, "backup_sub", s)
        Prefs.setStr(this, "backup_dest", if (s.isEmpty()) r else "$r/$s")
        Prefs.setStr(this, "share_dest", "$r/Envoyés depuis le téléphone")
    }

    private fun askPermissions() {
        val p = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= 33) { p += Manifest.permission.READ_MEDIA_IMAGES; p += Manifest.permission.READ_MEDIA_VIDEO; p += Manifest.permission.POST_NOTIFICATIONS }
        else p += Manifest.permission.READ_EXTERNAL_STORAGE
        askPerms.launch(p.toTypedArray())
    }

    private fun refresh() {
        val last = Prefs.long(this, "backup_last")
        val err = Prefs.str(this, "backup_error")
        status.text = buildString {
            append(if (last > 0) "Dernière sauvegarde : ${DateFormat.getDateTimeInstance().format(Date(last))}" else "Aucune sauvegarde pour l'instant")
            append(" · ${Prefs.long(this@BackupActivity, "backup_count")} fichier(s) envoyé(s)")
            if (!BackupWorker.hasMediaPermission(this@BackupActivity)) append("\n⚠ Autorisez l'accès aux photos pour sauvegarder.")
            if (err != null) append("\n⚠ $err")
        }
    }

    override fun onResume() { super.onResume(); if (::status.isInitialized) refresh() }
}
