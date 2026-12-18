package org.rexuiz.viewer;

import android.app.Activity;
import android.content.Context;
import android.os.VibrationEffect;
import android.os.Vibrator;

/**
 * The phone's vibration (rust-viewer/src/haptics.rs): a short pulse when
 * the player is hit. Needs the VIBRATE permission, granted at install.
 */
public final class Haptics {
    private static Vibrator vibrator;

    private Haptics() {}

    /**
     * Vibrate for {@code ms} milliseconds at {@code amplitude} (1 to 255,
     * the device's default strength where it cannot vary it). Phones
     * without a vibrator do nothing.
     */
    public static void vibrate(Activity activity, int ms, int amplitude) {
        try {
            if (vibrator == null) {
                vibrator = (Vibrator) activity.getSystemService(Context.VIBRATOR_SERVICE);
            }
            if (vibrator == null || !vibrator.hasVibrator()) {
                return;
            }
            int strength = vibrator.hasAmplitudeControl() ? Math.max(1, Math.min(255, amplitude)) : VibrationEffect.DEFAULT_AMPLITUDE;
            vibrator.vibrate(VibrationEffect.createOneShot(Math.max(1, ms), strength));
        } catch (RuntimeException e) {
            // No vibration rather than a crash.
        }
    }
}
