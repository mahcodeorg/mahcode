package dev.mahcode.app;

import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.os.Build;
import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

/**
 * What the push plugin does not do: say whether this build has Firebase (the
 * plugin's register() crashes without it), create the channel, and remember the
 * session on screen so that its notifications stay quiet.
 */
@CapacitorPlugin(name = "PushSupport")
public class PushSupportPlugin extends Plugin {

    static final String CHANNEL_ID = "sessions";

    static volatile String openSession;

    @Override
    public void load() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationChannel channel =
                new NotificationChannel(CHANNEL_ID, "Sessions", NotificationManager.IMPORTANCE_HIGH);
            channel.setDescription("Sessions that finished or need you.");
            getContext().getSystemService(NotificationManager.class).createNotificationChannel(channel);
        }
    }

    @PluginMethod
    public void info(PluginCall call) {
        // Written by the google-services Gradle plugin, which only runs with google-services.json.
        int appId = getContext().getResources().getIdentifier("google_app_id", "string", getContext().getPackageName());
        JSObject result = new JSObject();
        result.put("configured", appId != 0);
        result.put("environment", "production");
        result.put("appId", getContext().getPackageName());
        result.put("deviceName", Build.MODEL);
        call.resolve(result);
    }

    @PluginMethod
    public void setOpenSession(PluginCall call) {
        openSession = call.getString("sessionId");
        call.resolve();
    }
}
