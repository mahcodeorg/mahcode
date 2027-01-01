package dev.mahcode.migration

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import dev.rune.RuneActivity
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener
import java.io.ByteArrayInputStream
import java.io.File
import java.security.KeyStore
import java.security.UnrecoverableKeyException
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec

/** Reads the previous app's default WebView profile before the native server list opens. */
class LegacyActivity : Activity() {
    private external fun submit(payload: ByteArray?)

    private val timeout = Handler(Looper.getMainLooper())
    private var launched = false
    private var web: WebView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (packageName != "dev.mahcode.app" || started) {
            launchRune()
            return
        }
        started = true
        // Cold start must proceed even if WebView or Keystore has no answer.
        timeout.postDelayed({ launchRune() }, 5000)
        Thread {
            val complete = runCatching {
                val state = File(filesDir, "mahcode-app/servers.json")
                state.isFile && JSONObject(state.readText()).optJSONArray("legacy_server_import_v1")?.length() == 0
            }.getOrDefault(false)
            runOnUiThread {
                if (!launched && !isDestroyed) {
                    if (complete) launchRune()
                    else runCatching { readList() }.onFailure { launchRune() }
                }
            }
        }.start()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
    }

    private fun launchRune(payload: ByteArray? = null) {
        if (launched || isFinishing || isDestroyed) return
        launched = true
        timeout.removeCallbacksAndMessages(null)
        closeWeb()
        if (payload != null) {
            // Load the app library before RuneView starts its UI-thread entry point.
            try {
                System.loadLibrary("mahcode_app")
                submit(payload)
            } catch (_: UnsatisfiedLinkError) {
                // Rune can still open normally if only the optional migration bridge is unavailable.
            }
        }
        startActivity(Intent(intent).setClass(this, RuneActivity::class.java))
        finish()
    }

    private fun closeWeb() {
        web?.stopLoading()
        web?.destroy()
        web = null
    }

    override fun onDestroy() {
        timeout.removeCallbacksAndMessages(null)
        closeWeb()
        super.onDestroy()
    }

    private fun readList() {
        val view = WebView(this)
        web = view
        var done = false
        fun finishReading(raw: String?) {
            if (done || launched) return
            done = true
            closeWeb()
            if (raw == null) {
                launchRune()
            } else {
                Thread {
                    val payload = runCatching { snapshot(raw) }.getOrNull()
                    runOnUiThread { launchRune(payload) }
                }.start()
            }
        }
        timeout.postDelayed({ finishReading(null) }, 3000)
        view.settings.javaScriptEnabled = true
        view.settings.domStorageEnabled = true
        view.settings.allowFileAccess = false
        view.settings.allowContentAccess = false
        view.webViewClient = object : WebViewClient() {
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest) =
                WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(byteArrayOf()))

            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                finishReading(null)
                return true
            }

            override fun onPageFinished(view: WebView, url: String) {
                if (done || url != ORIGIN) return
                view.evaluateJavascript(
                    "JSON.stringify([localStorage.getItem('mahcode.servers.v1')," +
                        "localStorage.getItem('mahcode.selectedServer.v1')])"
                ) { encoded ->
                    finishReading(runCatching { JSONTokener(encoded).nextValue() as? String }.getOrNull())
                }
            }
        }
        view.loadDataWithBaseURL(
            ORIGIN,
            "<meta charset=utf-8><meta http-equiv=Content-Security-Policy content=\"default-src 'none'\">",
            "text/html", "utf-8", ORIGIN
        )
    }

    private fun snapshot(raw: String): ByteArray {
        val browser = JSONArray(raw)
        val servers = runCatching { JSONArray(browser.optString(0)) }.getOrNull()
        val credentials = JSONObject()
        if (servers != null) {
            val vault = runCatching { KeyStore.getInstance("AndroidKeyStore").apply { load(null) } }.getOrNull()
            val prefs = getSharedPreferences("WSSecureStorageSharedPreferences", MODE_PRIVATE)
            val stored = prefs.all
            for (index in 0 until servers.length()) {
                val server = servers.optJSONObject(index) ?: continue
                val id = server.opt("id") as? String ?: continue
                val type = if (server.optString("kind") == "relay") "relay" else "token"
                val account = "mahcode.$type.v1.$id"
                val key = "capacitor-storage_$account"
                val encoded = stored[key] as? String
                if (encoded == null) {
                    credentials.put(account, JSONObject.NULL)
                } else if (vault != null) {
                    try {
                        credentials.put(account, readLegacy(vault, key, encoded) ?: JSONObject.NULL)
                    } catch (_: IllegalArgumentException) {
                        credentials.put(account, JSONObject.NULL)
                    } catch (_: AEADBadTagException) {
                        credentials.put(account, JSONObject.NULL)
                    } catch (_: UnrecoverableKeyException) {
                        // This alias can become available again after unlocking.
                    } catch (_: Exception) {
                        // An absent map key tells the importer to retry.
                    }
                }
            }
        }
        return browser.put(credentials).toString().toByteArray(Charsets.UTF_8)
    }

    private fun readLegacy(vault: KeyStore, alias: String, data: String): String? {
        val parts = data.split('\u0010')
        if (parts.size != 2) return null
        val key = (vault.getEntry(alias, null) as? KeyStore.SecretKeyEntry)?.secretKey ?: return null
        val iv = Base64.decode(parts[1], Base64.NO_PADDING or Base64.NO_WRAP)
        val bytes = Base64.decode(parts[0], Base64.NO_PADDING or Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
        return String(cipher.doFinal(bytes), Charsets.UTF_8)
    }

    private companion object {
        const val ORIGIN = "https://localhost/"
        var started = false
    }
}
