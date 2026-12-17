package org.rexuiz.viewer;

import android.Manifest;
import android.app.Activity;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanFilter;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.location.LocationManager;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.provider.Settings;
import java.util.Collections;
import java.util.UUID;

/**
 * Switch 2 Joy-Cons over Bluetooth LE, for the native viewer
 * (rust-viewer/src/joycon.rs): scan for them, connect, subscribe to their
 * input reports and write the commands the native side sends. The native
 * methods are registered by the native side (RegisterNatives) after it
 * loads this class through the activity's class loader.
 *
 * <p>Slots: 0 the right Joy-Con, 1 the left one. States given to
 * {@link #onState}: 0 searching, 1 connecting, 2 ready (subscribed: the
 * native side then sends its start commands), 3 disconnected, 4 search
 * over, 5 asking for permissions, 6 Bluetooth off, 7 location off (needed
 * to scan up to Android 11), 8 failed (the text says why).
 *
 * <p>Only commands the native side builds are written; none of them is the
 * pairing write (0x15), which can leave a Joy-Con unusable.
 */
public final class Joycon2 {
    private Joycon2() {}

    /** An input report (about 62 bytes) from the Joy-Con in {@code slot}. */
    static native void onReport(int slot, byte[] report);

    /** A command response (an acknowledgement) from the Joy-Con in {@code slot}. */
    static native void onResponse(int slot, byte[] response);

    /** A change of state, {@code slot} -1 for the search as a whole. */
    static native void onState(int slot, int state, String text);

    private static final int NINTENDO = 0x0553;
    private static final byte[] PREFIX = {0x01, 0x00, 0x03, 0x7e, 0x05};
    private static final UUID SERVICE = UUID.fromString("ab7de9be-89fe-49ad-828f-118f09df7fd0");
    private static final UUID INPUT = UUID.fromString("ab7de9be-89fe-49ad-828f-118f09df7fd2");
    private static final UUID COMMAND = UUID.fromString("649d4ac9-8eb7-4e6c-af44-1ea54fe5f005");
    private static final UUID RESPONSE = UUID.fromString("c765a961-d9d8-4d36-a20a-5315b111836a");
    private static final UUID CCCD = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");
    /** How long a search lasts, and how long to wait for permissions. */
    private static final long SEARCH_MS = 30000;
    private static final long PERMISSION_MS = 60000;

    private static Activity activity;
    private static Handler handler;
    private static BluetoothLeScanner scanner;
    private static boolean scanning;
    private static final BluetoothGatt[] gatts = new BluetoothGatt[2];
    private static final BluetoothGattCharacteristic[] commands = new BluetoothGattCharacteristic[2];
    /** When each slot's next command may go, in uptime milliseconds. */
    private static final long[] nextWrite = new long[2];

    /** Ask for what is missing (permissions, Bluetooth, location), then search. */
    public static synchronized void start(Activity a) {
        activity = a;
        if (handler == null) {
            HandlerThread thread = new HandlerThread("joycon2");
            thread.start();
            handler = new Handler(thread.getLooper());
        }
        handler.post(Joycon2::prepare);
    }

    private static String[] permissions() {
        if (Build.VERSION.SDK_INT >= 31) {
            return new String[] {"android.permission.BLUETOOTH_SCAN", "android.permission.BLUETOOTH_CONNECT"};
        }
        return new String[] {Manifest.permission.ACCESS_FINE_LOCATION};
    }

    private static boolean granted() {
        for (String p : permissions()) {
            if (activity.checkSelfPermission(p) != PackageManager.PERMISSION_GRANTED) {
                return false;
            }
        }
        return true;
    }

    /** On the handler's thread: permissions, Bluetooth, location, then scan. */
    private static void prepare() {
        try {
            if (!granted()) {
                onState(-1, 5, null);
                activity.runOnUiThread(() -> activity.requestPermissions(permissions(), 2525));
                // NativeActivity drops the answer: watch for it instead.
                long until = System.currentTimeMillis() + PERMISSION_MS;
                while (!granted()) {
                    if (System.currentTimeMillis() > until) {
                        onState(-1, 8, "the Bluetooth permission was not given");
                        return;
                    }
                    Thread.sleep(300);
                }
            }
            BluetoothManager manager = (BluetoothManager) activity.getSystemService(Context.BLUETOOTH_SERVICE);
            BluetoothAdapter adapter = manager == null ? null : manager.getAdapter();
            if (adapter == null) {
                onState(-1, 8, "this phone has no Bluetooth");
                return;
            }
            if (!adapter.isEnabled()) {
                onState(-1, 6, null);
                activity.runOnUiThread(() -> {
                    try {
                        activity.startActivity(new Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE));
                    } catch (RuntimeException e) {
                        // The settings stay the player's to open.
                    }
                });
                return;
            }
            if (Build.VERSION.SDK_INT < 31 && !locationOn()) {
                onState(-1, 7, null);
                return;
            }
            scanner = adapter.getBluetoothLeScanner();
            if (scanner == null) {
                onState(-1, 6, null);
                return;
            }
            scan();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } catch (RuntimeException e) {
            onState(-1, 8, e.toString());
        }
    }

    private static boolean locationOn() {
        if (Build.VERSION.SDK_INT >= 28) {
            LocationManager location = (LocationManager) activity.getSystemService(Context.LOCATION_SERVICE);
            return location != null && location.isLocationEnabled();
        }
        return Settings.Secure.getInt(activity.getContentResolver(), Settings.Secure.LOCATION_MODE, 0) != 0;
    }

    private static void scan() {
        if (scanning) {
            return;
        }
        ScanFilter filter = new ScanFilter.Builder().setManufacturerData(NINTENDO, PREFIX).build();
        ScanSettings settings = new ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build();
        scanner.startScan(Collections.singletonList(filter), settings, found);
        scanning = true;
        onState(-1, 0, null);
        handler.postDelayed(Joycon2::stopScan, SEARCH_MS);
    }

    private static synchronized void stopScan() {
        if (scanning) {
            scanning = false;
            try {
                scanner.stopScan(found);
            } catch (RuntimeException e) {
                // Bluetooth went off: nothing scans any more.
            }
            onState(-1, 4, null);
        }
    }

    private static final ScanCallback found = new ScanCallback() {
        @Override
        public void onScanResult(int type, ScanResult result) {
            byte[] data = result.getScanRecord() == null ? null : result.getScanRecord().getManufacturerSpecificData(NINTENDO);
            if (data == null || data.length < 6) {
                return;
            }
            int slot = data[5] == 0x66 ? 0 : data[5] == 0x67 ? 1 : -1;
            if (slot >= 0) {
                connect(slot, result.getDevice());
            }
        }

        @Override
        public void onScanFailed(int code) {
            scanning = false;
            onState(-1, 8, "the Bluetooth search failed (" + code + ")");
        }
    };

    private static synchronized void connect(int slot, BluetoothDevice device) {
        if (gatts[slot] != null) {
            return;
        }
        onState(slot, 1, null);
        gatts[slot] = device.connectGatt(activity, false, new Link(slot), BluetoothDevice.TRANSPORT_LE);
        if (gatts[0] != null && gatts[1] != null) {
            handler.post(Joycon2::stopScan);
        }
    }

    /** Write {@code command} to the Joy-Con in {@code slot}, {@code delayMs} after the one before. */
    public static synchronized void send(int slot, byte[] command, int delayMs) {
        if (slot < 0 || slot > 1 || handler == null) {
            return;
        }
        long now = android.os.SystemClock.uptimeMillis();
        nextWrite[slot] = Math.max(nextWrite[slot], now) + Math.max(delayMs, 20);
        final byte[] bytes = command.clone();
        handler.postAtTime(() -> write(slot, bytes, 3), nextWrite[slot]);
    }

    @SuppressWarnings("deprecation")
    private static synchronized void write(int slot, byte[] bytes, int tries) {
        BluetoothGatt gatt = gatts[slot];
        BluetoothGattCharacteristic command = commands[slot];
        if (gatt == null || command == null) {
            return;
        }
        command.setWriteType(BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE);
        command.setValue(bytes);
        if (!gatt.writeCharacteristic(command) && tries > 1) {
            // Another operation is still pending: again a little later.
            handler.postDelayed(() -> write(slot, bytes, tries - 1), 30);
        }
    }

    /** One Joy-Con's connection: MTU, services, subscription, reports. */
    private static final class Link extends BluetoothGattCallback {
        private final int slot;

        /** The subscriptions still to write, one at a time (GATT runs one operation at once). */
        private final java.util.ArrayDeque<BluetoothGattDescriptor> pending = new java.util.ArrayDeque<>();

        Link(int slot) {
            this.slot = slot;
        }

        @SuppressWarnings("deprecation")
        private void subscribeNext(BluetoothGatt gatt) {
            BluetoothGattDescriptor next = pending.poll();
            if (next == null) {
                onState(slot, 2, null);
                return;
            }
            gatt.setCharacteristicNotification(next.getCharacteristic(), true);
            next.setValue(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
            if (!gatt.writeDescriptor(next)) {
                onState(slot, 8, "cannot subscribe to the Joy-Con");
            }
        }

        @Override
        public void onConnectionStateChange(BluetoothGatt gatt, int status, int state) {
            if (state == BluetoothProfile.STATE_CONNECTED) {
                // The reports are longer than the default 23-byte MTU.
                if (!gatt.requestMtu(517)) {
                    gatt.discoverServices();
                }
            } else if (state == BluetoothProfile.STATE_DISCONNECTED) {
                synchronized (Joycon2.class) {
                    if (gatts[slot] == gatt) {
                        gatts[slot] = null;
                        commands[slot] = null;
                    }
                }
                gatt.close();
                onState(slot, 3, null);
            }
        }

        @Override
        public void onMtuChanged(BluetoothGatt gatt, int mtu, int status) {
            gatt.discoverServices();
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onServicesDiscovered(BluetoothGatt gatt, int status) {
            BluetoothGattService service = gatt.getService(SERVICE);
            BluetoothGattCharacteristic input = service == null ? null : service.getCharacteristic(INPUT);
            BluetoothGattCharacteristic command = service == null ? null : service.getCharacteristic(COMMAND);
            BluetoothGattDescriptor cccd = input == null ? null : input.getDescriptor(CCCD);
            if (command == null || cccd == null) {
                onState(slot, 8, "not a Switch 2 Joy-Con (no input service)");
                gatt.disconnect();
                return;
            }
            synchronized (Joycon2.class) {
                commands[slot] = command;
            }
            // The command responses first, as joy2-rs does: the Joy-Con
            // may ignore commands nobody listens to the answers of.
            BluetoothGattCharacteristic response = service.getCharacteristic(RESPONSE);
            BluetoothGattDescriptor responseCccd = response == null ? null : response.getDescriptor(CCCD);
            pending.clear();
            if (responseCccd != null) {
                pending.add(responseCccd);
            }
            pending.add(cccd);
            subscribeNext(gatt);
        }

        @Override
        public void onDescriptorWrite(BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
            if (status == BluetoothGatt.GATT_SUCCESS) {
                subscribeNext(gatt);
            } else {
                onState(slot, 8, "cannot subscribe to the Joy-Con's reports (" + status + ")");
            }
        }

        // Android 13 and later call this form; overriding it, the older
        // one below is not called on them.
        @Override
        public void onCharacteristicChanged(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, byte[] value) {
            if (INPUT.equals(characteristic.getUuid())) {
                onReport(slot, value);
            } else if (RESPONSE.equals(characteristic.getUuid())) {
                onResponse(slot, value);
            }
        }

        // Android 12 and older.
        @Override
        @SuppressWarnings("deprecation")
        public void onCharacteristicChanged(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic) {
            if (INPUT.equals(characteristic.getUuid())) {
                byte[] value = characteristic.getValue();
                if (value != null) {
                    onReport(slot, value);
                }
            } else if (RESPONSE.equals(characteristic.getUuid()) && characteristic.getValue() != null) {
                onResponse(slot, characteristic.getValue());
            }
        }
    }
}
