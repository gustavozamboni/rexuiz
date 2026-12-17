package org.rexuiz.viewer;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.widget.Toast;

import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * The viewer's own update (rust-viewer/src/update.rs): an APK the viewer
 * downloaded and checked, handed to the system's package installer, which
 * asks the player and then replaces the app (closing this one).
 *
 * <p>Android lets an app install others only once the player allows it
 * ("Install unknown apps", Android 8 and later): without it the settings
 * page opens, and the player presses Update again.
 */
public final class Updater {
    private static final String ACTION = "org.rexuiz.viewer.UPDATE_STATUS";
    private static boolean registered;

    private Updater() {}

    /**
     * Install the APK at {@code path}. Called from a native thread; returns
     * null once the installer has it, else what went wrong, for the menus.
     */
    public static String install(Activity activity, String path) {
        try {
            if (!activity.getPackageManager().canRequestPackageInstalls()) {
                Intent settings = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.parse("package:" + activity.getPackageName()));
                activity.startActivity(settings);
                return "allow \"Install unknown apps\" for Rexuiz, then press Update again";
            }
            register(activity);
            PackageInstaller installer = activity.getPackageManager().getPackageInstaller();
            PackageInstaller.SessionParams params =
                    new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            params.setAppPackageName(activity.getPackageName());
            int id = installer.createSession(params);
            File file = new File(path);
            try (PackageInstaller.Session session = installer.openSession(id)) {
                try (InputStream in = new FileInputStream(file);
                     OutputStream out = session.openWrite("rexuiz-viewer.apk", 0, file.length())) {
                    byte[] buffer = new byte[256 * 1024];
                    int n;
                    while ((n = in.read(buffer)) > 0) {
                        out.write(buffer, 0, n);
                    }
                    session.fsync(out);
                }
                // Mutable: the installer adds the status. Explicit (this
                // package only), as Android 14 requires of a mutable one.
                Intent status = new Intent(ACTION).setPackage(activity.getPackageName());
                int flags = PendingIntent.FLAG_UPDATE_CURRENT;
                if (Build.VERSION.SDK_INT >= 31) {
                    flags |= PendingIntent.FLAG_MUTABLE;
                }
                PendingIntent pending = PendingIntent.getBroadcast(activity, id, status, flags);
                session.commit(pending.getIntentSender());
            }
            return null;
        } catch (Exception e) {
            return e.toString();
        }
    }

    /** The installer's answers: its confirmation window, or a failure. */
    private static synchronized void register(Activity activity) {
        if (registered) {
            return;
        }
        BroadcastReceiver receiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
                if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                    Intent confirm = intent.getParcelableExtra(Intent.EXTRA_INTENT);
                    if (confirm != null) {
                        confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                        context.startActivity(confirm);
                    }
                } else if (status != PackageInstaller.STATUS_SUCCESS) {
                    String message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
                    Toast.makeText(context, "Update failed: " + message, Toast.LENGTH_LONG).show();
                }
            }
        };
        IntentFilter filter = new IntentFilter(ACTION);
        // Only this app's pending intent reaches it.
        if (Build.VERSION.SDK_INT >= 33) {
            activity.getApplicationContext().registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            activity.getApplicationContext().registerReceiver(receiver, filter);
        }
        registered = true;
    }
}
