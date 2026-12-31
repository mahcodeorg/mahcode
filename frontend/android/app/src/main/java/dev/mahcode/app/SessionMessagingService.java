package dev.mahcode.app;

import androidx.annotation.NonNull;
import com.capacitorjs.plugins.pushnotifications.MessagingService;
import com.google.firebase.messaging.RemoteMessage;

/**
 * Takes the push plugin's place to drop the banner of the session on screen.
 * Only messages that arrive with the app in front get here.
 */
public class SessionMessagingService extends MessagingService {

    @Override
    public void onMessageReceived(@NonNull RemoteMessage message) {
        String session = message.getData().get("session_id");
        if (session != null && session.equals(PushSupportPlugin.openSession)) return;
        super.onMessageReceived(message);
    }
}
