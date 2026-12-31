import type { CapacitorConfig } from '@capacitor/cli';

const config: CapacitorConfig = {
  appId: 'dev.mahcode.app',
  appName: 'mahcode',
  webDir: 'dist',
  // Android runs at https://localhost; iOS at capacitor://localhost (WKWebView
  // cannot serve https://localhost). Daemons reached directly must allow it.
  server: {
    androidScheme: 'https',
  },
  plugins: {
    // iOS shows the banner of a notification that arrives while the app is open;
    // `PushSupport` keeps it back for the session on screen.
    PushNotifications: { presentationOptions: ['alert', 'sound'] },
  },
  android: {
    // Never load http:// subresources into the https://localhost WebView.
    allowMixedContent: false,
    // `webContentsDebuggingEnabled` is intentionally omitted: Capacitor then
    // enables WebView debugging only when the APK is debuggable (debug
    // builds) and disables it for release builds.
  },
};

export default config;
