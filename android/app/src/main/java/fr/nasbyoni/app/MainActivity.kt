package fr.nasbyoni.app

import android.annotation.SuppressLint
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.view.View
import android.view.ViewGroup
import android.webkit.*
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

/** L'interface web du NAS, en plein écran, avec envoi / téléchargement de fichiers et retour Android. */
class MainActivity : AppCompatActivity() {
    private lateinit var web: WebView
    private lateinit var base: String
    private var fileCb: ValueCallback<Array<Uri>>? = null
    private var fullscreen: View? = null

    private val pickFiles = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        fileCb?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(r.resultCode, r.data))
        fileCb = null
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        base = intent.getStringExtra("url") ?: Prefs.url(this) ?: run { changeServer(); return }
        val host = Uri.parse(base).host

        web = WebView(this)
        setContentView(FrameLayout(this).apply { addView(web, ViewGroup.LayoutParams(-1, -1)) })
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            mediaPlaybackRequiresUserGesture = false
            loadWithOverviewMode = true
            useWideViewPort = true
            builtInZoomControls = false
            setSupportMultipleWindows(false)
            mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            userAgentString = "$userAgentString nasbyoni-android/${BuildConfigCompat.version(this@MainActivity)}"
        }
        // la passerelle des apps (port 8090) est une autre origine : ses cookies doivent passer dans les iframes
        CookieManager.getInstance().apply { setAcceptCookie(true); setAcceptThirdPartyCookies(web, true) }
        web.addJavascriptInterface(Bridge(this), "NasbyoniApp")

        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(v: WebView, req: WebResourceRequest): Boolean {
                val u = req.url
                // tout ce qui est sur le NAS (interface + apps sur d'autres ports) reste dans l'application
                if (u.host == host) return false
                return try { startActivity(Intent(Intent.ACTION_VIEW, u)); true } catch (_: ActivityNotFoundException) { false }
            }
            override fun onReceivedError(v: WebView, req: WebResourceRequest, err: WebResourceError) {
                if (req.isForMainFrame) showOffline(err.description?.toString() ?: "")
            }
            override fun onPageStarted(v: WebView, url: String?, favicon: Bitmap?) {}
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(v: WebView, cb: ValueCallback<Array<Uri>>, p: FileChooserParams): Boolean {
                fileCb?.onReceiveValue(null)
                fileCb = cb
                val i = p.createIntent().apply { putExtra(Intent.EXTRA_ALLOW_MULTIPLE, p.mode == FileChooserParams.MODE_OPEN_MULTIPLE) }
                return try { pickFiles.launch(i); true } catch (_: ActivityNotFoundException) { fileCb = null; false }
            }
            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                fullscreen = view
                (window.decorView as FrameLayout).addView(view, FrameLayout.LayoutParams(-1, -1))
                WindowInsetsControllerCompat(window, view).apply { hide(WindowInsetsCompat.Type.systemBars()); systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE }
            }
            override fun onHideCustomView() {
                fullscreen?.let { (window.decorView as FrameLayout).removeView(it) }
                fullscreen = null
                WindowInsetsControllerCompat(window, window.decorView).show(WindowInsetsCompat.Type.systemBars())
            }
        }
        web.setDownloadListener { url, ua, disposition, mime, _ ->
            if (!url.startsWith("http")) { toast("Téléchargement impossible depuis l'application"); return@setDownloadListener }
            val name = URLUtil.guessFileName(url, disposition, mime)
            val req = DownloadManager.Request(Uri.parse(url)).apply {
                setTitle(name)
                setMimeType(mime)
                addRequestHeader("User-Agent", ua)
                CookieManager.getInstance().getCookie(url)?.let { addRequestHeader("Cookie", it) }
                setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
            }
            (getSystemService(DOWNLOAD_SERVICE) as DownloadManager).enqueue(req)
            toast("Téléchargement de $name…")
        }

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (fullscreen != null) { web.webChromeClient?.onHideCustomView(); return }
                // d'abord fermer la fenêtre ouverte dans l'interface du NAS
                web.evaluateJavascript("(window.__nbBack && window.__nbBack()) || false") { r ->
                    if (r != "true") {
                        if (web.canGoBack()) web.goBack() else { isEnabled = false; onBackPressedDispatcher.onBackPressed() }
                    }
                }
            }
        })

        Jobs.schedule(this)
        WindowCompat.setDecorFitsSystemWindows(window, true)
        if (savedInstanceState != null) web.restoreState(savedInstanceState) else web.loadUrl(base)
    }

    override fun onSaveInstanceState(out: Bundle) {
        super.onSaveInstanceState(out)
        if (::web.isInitialized) web.saveState(out)
    }

    override fun onPause() { super.onPause(); CookieManager.getInstance().flush() }

    private fun showOffline(why: String) {
        web.loadDataWithBaseURL(null, """
            <html><body style="background:#0d1120;color:#e8ecf8;font-family:sans-serif;display:flex;flex-direction:column;align-items:center;justify-content:center;height:90vh;text-align:center;padding:24px">
            <div style="font-size:48px">⚠</div><h2>NAS injoignable</h2>
            <p style="color:#8a93ae">${base.removePrefix("http://")}<br><small>${why.replace("<", "")}</small></p>
            <p style="color:#8a93ae;font-size:13px">Vérifiez que le téléphone est sur le même réseau que le NAS (ou connecté par Tailscale / ZeroTier).</p>
            <button onclick="location.href='${base}'" style="background:#7c5cff;color:#fff;border:0;border-radius:12px;padding:14px 26px;font-size:16px;margin:8px">Réessayer</button>
            <button onclick="NasbyoniApp.changeServer()" style="background:#171c30;color:#e8ecf8;border:0;border-radius:12px;padding:14px 26px;font-size:16px;margin:8px">Changer de NAS</button>
            </body></html>""".trimIndent(), "text/html", "utf-8", null)
    }

    private val askNotif = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}
    fun askNotificationPermission() {
        if (android.os.Build.VERSION.SDK_INT >= 33) askNotif.launch(android.Manifest.permission.POST_NOTIFICATIONS)
    }

    fun changeServer() {
        // changer de NAS : l'ancien jeton d'appareil ne vaut que pour l'ancien NAS
        Prefs.setStr(this, "device_token", null)
        Jobs.schedule(this)
        startActivity(Intent(this, SetupActivity::class.java).putExtra("change", true))
        finish()
    }

    fun confirmChangeServer() = runOnUiThread {
        AlertDialog.Builder(this).setTitle("Changer de NAS ?")
            .setMessage("Vous êtes connecté à ${base.removePrefix("http://")}.")
            .setPositiveButton("Changer") { _, _ -> changeServer() }
            .setNegativeButton("Annuler", null).show()
    }

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_SHORT).show()
}

/** Fonctions accessibles depuis l'interface web (window.NasbyoniApp). Aucune donnée sensible exposée. */
class Bridge(private val a: MainActivity) {
    @JavascriptInterface fun changeServer() = a.runOnUiThread { a.confirmChangeServer() }
    /** Associe le téléphone : jeton d'appareil pour les notifications et l'envoi de fichiers. */
    @JavascriptInterface fun registerPush(token: String, since: String) {
        if (token.length != 64 || !token.all { it.isLetterOrDigit() }) return
        val old = Prefs.deviceToken(a)
        Prefs.setStr(a, "device_token", token)
        // le jeton doit être reconnu par le NAS (une page d'une autre app ne peut pas en inventer un)
        kotlin.concurrent.thread {
            val ok = runCatching { Net.getJson(a, "/api/device/poll?since=" + (since.toLongOrNull() ?: 0)) }.isSuccess
            if (!ok) { Prefs.setStr(a, "device_token", old); return@thread }
            Prefs.setLong(a, "notify_since", since.toLongOrNull() ?: 0)
            Jobs.schedule(a)
            a.runOnUiThread { a.askNotificationPermission() }
        }
    }
    @JavascriptInterface fun isPaired(): Boolean = Prefs.deviceToken(a) != null
    @JavascriptInterface fun deviceName(): String = "${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}".trim()
    @JavascriptInterface fun openPhoneBackup() = a.runOnUiThread { a.startActivity(android.content.Intent(a, BackupActivity::class.java)) }
    @JavascriptInterface fun version(): String = BuildConfigCompat.version(a)
    @JavascriptInterface fun isApp(): Boolean = true
}

object BuildConfigCompat {
    fun version(ctx: android.content.Context): String =
        runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName ?: "?" }.getOrDefault("?")
}
