package dev.mahcode.fixture;

import android.app.Activity;
import android.os.Bundle;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;

public final class Seed extends Activity {
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        try {
            seedToken();
        } catch (Exception failure) {
            throw new IllegalStateException("Could not seed fixture credential", failure);
        }
        WebView view = new WebView(this);
        setContentView(view);
        view.getSettings().setJavaScriptEnabled(true);
        view.getSettings().setDomStorageEnabled(true);
        view.setWebViewClient(new WebViewClient() {
            @Override public void onPageFinished(WebView page, String url) {
                page.evaluateJavascript(
                    "localStorage.setItem('mahcode.servers.v1', JSON.stringify(["
                    + "{id:'first',name:'First fixture',baseUrl:'https://first.example.invalid'},"
                    + "{id:'fixture',name:'Active fixture',baseUrl:'http://127.0.0.1:4141',hasToken:true}"
                    + "])); localStorage.setItem('mahcode.selectedServer.v1','fixture');",
                    unused -> {
                        try {
                            new File(getFilesDir(), "legacy-ready").createNewFile();
                        } catch (IOException failure) {
                            throw new IllegalStateException("Could not mark fixture ready", failure);
                        }
                    });
            }
        });
        String origin = "https://localhost/";
        view.loadDataWithBaseURL(origin, "<!doctype html>", "text/html", "utf-8", origin);
    }

    private void seedToken() throws Exception {
        String alias = "capacitor-storage_mahcode.token.v1.fixture";
        KeyGenerator generator = KeyGenerator.getInstance("AES", "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(alias,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE, generator.generateKey());
        int flags = Base64.NO_PADDING | Base64.NO_WRAP;
        String bytes = Base64.encodeToString(cipher.doFinal(
            "invented-simulator-token".getBytes(StandardCharsets.UTF_8)), flags);
        if (!getSharedPreferences("WSSecureStorageSharedPreferences", MODE_PRIVATE).edit()
                .putString(alias, bytes + '\u0010' + Base64.encodeToString(cipher.getIV(), flags))
                .commit()) {
            throw new IllegalStateException("Could not save fixture credential");
        }
    }
}
