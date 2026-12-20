package fr.nasbyoni.app

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper

/** Trouve les NAS nasbyoni du réseau local (annonce mDNS « _nasbyoni._tcp »). */
class Discovery(private val ctx: Context, private val onFound: (name: String, url: String) -> Unit) {
    private val nsd = ctx.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val main = Handler(Looper.getMainLooper())
    private var lock: WifiManager.MulticastLock? = null
    private var listener: NsdManager.DiscoveryListener? = null
    private val seen = mutableSetOf<String>()

    fun start() {
        val wifi = ctx.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        lock = wifi.createMulticastLock("nasbyoni").apply { setReferenceCounted(false); acquire() }
        val l = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(t: String) {}
            override fun onDiscoveryStopped(t: String) {}
            override fun onStartDiscoveryFailed(t: String, e: Int) {}
            override fun onStopDiscoveryFailed(t: String, e: Int) {}
            override fun onServiceLost(s: NsdServiceInfo) {}
            override fun onServiceFound(s: NsdServiceInfo) { resolve(s) }
        }
        listener = l
        runCatching { nsd.discoverServices("_nasbyoni._tcp", NsdManager.PROTOCOL_DNS_SD, l) }
    }

    @Suppress("DEPRECATION")
    private fun resolve(s: NsdServiceInfo) {
        nsd.resolveService(s, object : NsdManager.ResolveListener {
            override fun onResolveFailed(si: NsdServiceInfo, e: Int) {}
            override fun onServiceResolved(si: NsdServiceInfo) {
                val host = if (Build.VERSION.SDK_INT >= 34) si.hostAddresses.firstOrNull { it is java.net.Inet4Address }?.hostAddress
                           else si.host?.hostAddress
                if (host == null) return
                val url = if (si.port == 80 || si.port <= 0) "http://$host" else "http://$host:${si.port}"
                if (seen.add(url)) main.post { onFound(si.serviceName, url) }
            }
        })
    }

    fun stop() {
        listener?.let { runCatching { nsd.stopServiceDiscovery(it) } }
        listener = null
        lock?.release()
    }
}
