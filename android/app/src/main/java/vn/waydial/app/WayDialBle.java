package vn.waydial.app;

import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.BluetoothStatusCodes;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanFilter;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelUuid;
import android.os.SystemClock;
import android.util.Log;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ThreadLocalRandom;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Owns one GATT session. All connection state and writes run on the main thread. */
final class WayDialBle {
    private static final UUID SERVICE = UUID.fromString("9e4d0001-4c6b-4f74-901a-e9bb870d2fc2");
    private static final UUID PACKET = UUID.fromString("9e4d0002-4c6b-4f74-901a-e9bb870d2fc2");
    private static final UUID OTA_CONTROL = UUID.fromString("9e4d0003-4c6b-4f74-901a-e9bb870d2fc2");
    private static final UUID OTA_DATA = UUID.fromString("9e4d0004-4c6b-4f74-901a-e9bb870d2fc2");
    /** Present only on firmware that accepts the speed-limit byte and road-sign flags. */
    private static final UUID FEATURES = UUID.fromString("9e4d0005-4c6b-4f74-901a-e9bb870d2fc2");
    /** Present only on firmware that draws the route shape appended after the packet. */
    private static final UUID ROUTE = UUID.fromString("9e4d0006-4c6b-4f74-901a-e9bb870d2fc2");
    /** Present only on firmware that draws map patches. */
    private static final UUID MAP = UUID.fromString("9e4d0007-4c6b-4f74-901a-e9bb870d2fc2");
    private static final UUID SIGN_DETAIL = UUID.fromString("9e4d0008-4c6b-4f74-901a-e9bb870d2fc2");
    /** Present only on firmware that draws more than the motorcycle. */
    private static final UUID VEHICLE = UUID.fromString("9e4d000a-4c6b-4f74-901a-e9bb870d2fc2");
    /** Time, weather, music and watch faces, and the taps on the music view. */
    private static final UUID EXTRAS = UUID.fromString("9e4d000b-4c6b-4f74-901a-e9bb870d2fc2");
    private static final UUID TAPS = UUID.fromString("9e4d000c-4c6b-4f74-901a-e9bb870d2fc2");
    private static final UUID NOTIFY = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");
    static final int PHOTO = 3;
    private static final String VEHICLE_KEY = "vehicle", DIAL_KEY = "dial", PICTURE_KEY = "picture_waits";
    private static final int MAP_HEADER = 3, MAP_MAX_CHUNKS = 255;
    private static final String TAG = "WayDialBle";
    private static final String SCREEN_ADDRESS = "screen_address";
    private static final String SCREEN_NAME = "screen_name";
    private static final long[] RETRY_DELAYS_MS = {250, 750, 1500, 3500, 6000};
    private static final long DIRECT_CONNECT_MS = 4500;
    private static final long AUTO_CONNECT_MS = 30000;
    private static final long DISCOVERY_MS = 6500;
    private static final long FRAME_MAX_AGE_MS = 1800;

    interface Listener { void status(JSONObject info); }

    private static final class Device {
        final BluetoothDevice device;
        final String name;
        Device(BluetoothDevice device, String name) { this.device = device; this.name = name == null ? "WayDial ESP32" : name; }
    }

    private final Context context;
    private final Listener listener;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final BluetoothAdapter adapter;
    private final SharedPreferences preferences;
    private final Map<String, Device> found = new LinkedHashMap<>();
    private final ScanEvents scanEvents = new ScanEvents();
    private final GattEvents gattEvents = new GattEvents();
    private final BondEvents bondEvents = new BondEvents();
    private final Runnable scanTimeout = this::finishScan;
    private final Runnable connectTimeout = this::onConnectTimeout;
    private final Runnable writeTimeout = () -> connectionFailed("Đồng hồ không phản hồi. Đang nối lại.", true);
    private final Runnable retryWrite = this::flush;
    private final Runnable reconnectTask = this::reconnect;
    private final Runnable otaTimeout = () -> updateFailed("Đồng hồ quá thời gian phản hồi.");
    private final Runnable mtuTimeout = () -> startTransfer(20);

    private enum Upgrade { WAIT_NAV, MTU, BEGIN, HEADER, CHECK_HEADER, IMAGE, FINISH, VERIFY, REBOOT }

    private boolean active;
    private boolean scanning;
    private boolean sending;
    private boolean waitingForBond;
    private boolean allowPairing;
    private boolean destroyed;
    private int retries;
    private int busyWrites;
    private int session;
    private int sequence;
    private long acknowledgedFrames;
    // Link the successful navigation write to the actual bytes passed to GATT.
    private int pendingSeq, pendingLimit, ackSeq, ackLimit;
    private int pendingSign, pendingMeters, ackSign, ackMeters;
    private long lostAt = -1;
    private long lastRecovery = -1;
    private int recoveries;
    private Device preferred;
    private BluetoothLeScanner scanner;
    private BluetoothGatt gatt;
    private BluetoothGattCharacteristic packetCharacteristic;
    private boolean roadSigns;
    private boolean signDetail;
    private boolean routeShape;
    private BluetoothGattCharacteristic mapCharacteristic, vehicleCharacteristic;
    /** What the screen has acknowledged on this connection, -1 before that. */
    private int shownVehicle = -1, sentVehicle;
    private BluetoothGattCharacteristic extrasCharacteristic;
    /** The switch for taps, null once it is on. */
    private android.bluetooth.BluetoothGattDescriptor tapSwitch;
    /** Newest unsent message of each kind. */
    private final Map<Byte, byte[]> outbox = new LinkedHashMap<>();
    private byte[] picture;
    private int pictureChunk;
    private byte[] sentExtra;
    private java.util.function.IntConsumer tapped = code -> {};
    private enum Kind { NAV, TAPS, EXTRA, VEHICLE, MAP, PICTURE }
    private Kind sentKind = Kind.NAV;
    /** Newest patch, sent again after a reconnect; shownMap is the one the screen holds now. */
    private MapPatch latestMap, shownMap;
    private MapPatch sentMap;
    private static final int MAP_UNPACK_MS = 600;
    /** The phone's stored service list has been dropped once since the app started. */
    private boolean servicesRefreshed;
    private int mapChunk, mapChunks, mapBytes;
    private BluetoothGattCharacteristic otaControl;
    private BluetoothGattCharacteristic otaData;
    private byte[] updateImage;
    private Upgrade upgrade;
    private int otaOffset, otaChunk, otaPercent;
    /** ATT MTU agreed on this connection, 0 before any exchange. A client may exchange it only once. */
    private int negotiatedMtu;
    private byte[] queued;
    private long queuedAt;
    private String state = "idle";
    private String message = "Chưa kết nối đồng hồ.";

    WayDialBle(Context context, Listener listener) {
        this.context = context;
        this.listener = listener;
        BluetoothManager manager = context.getSystemService(BluetoothManager.class);
        adapter = manager == null ? null : manager.getAdapter();
        preferences = context.getSharedPreferences("waydial_screen", Context.MODE_PRIVATE);
        IntentFilter filter = new IntentFilter(BluetoothDevice.ACTION_BOND_STATE_CHANGED);
        filter.addAction(BluetoothAdapter.ACTION_STATE_CHANGED);
        if (Build.VERSION.SDK_INT >= 33) context.registerReceiver(bondEvents, filter, Context.RECEIVER_EXPORTED);
        else context.registerReceiver(bondEvents, filter);
    }

    void setActive(boolean enabled) {
        active = enabled;
        if (!active) {
            lostAt = -1;
            stopScan();
            if ("scanning".equals(state)) update("idle", "Quét đã tạm dừng.");
            main.removeCallbacks(reconnectTask);
            if (upgrade != null) updateFailed("Đã dừng cập nhật.");
            else if (isReady()) clearScreen();
            else if (!waitingForBond) {
                closeGatt();
                if (preferred != null && !"error".equals(state)) update("lost", "Sẽ kết nối lại khi mở WayDial.");
            }
        } else if (gatt == null && !scanning && !"error".equals(state)) {
            restoreScreen();
            if (preferred != null) scheduleReconnect(0);
        }
    }

    void permissionDenied() { update("error", "Hãy cấp quyền Bluetooth hoặc Thiết bị ở gần cho WayDial."); }

    String diagnostic() {
        return "ble=" + state + " acknowledged=" + acknowledgedFrames + " signs=" + roadSigns + " detail=" + signDetail
            + " reconnects=" + recoveries + " recoveryMs=" + lastRecovery + " retry=" + retries;
    }

    void report() {
        if (destroyed) return;
        try {
            JSONObject status = new JSONObject();
            status.put("state", state);
            status.put("message", message);
            status.put("canUpdate", "ready".equals(state) && otaControl != null && otaData != null);
            JSONArray devices = new JSONArray();
            for (Map.Entry<String, Device> item : found.entrySet()) {
                devices.put(new JSONObject().put("address", item.getKey()).put("name", item.getValue().name));
            }
            status.put("devices", devices);
            listener.status(status);
        } catch (JSONException ignored) {}
    }

    private void update(String next, String text) {
        state = next;
        message = text;
        report();
    }

    void scan() {
        if (destroyed || "ready".equals(state) || "connecting".equals(state) || "pairing".equals(state)) return;
        if (adapter == null) {
            update("error", "Điện thoại chưa hỗ trợ Bluetooth LE.");
            return;
        }
        try {
            if (!adapter.isEnabled()) {
                update("error", "Bật Bluetooth trên điện thoại rồi quét lại.");
                return;
            }
            main.removeCallbacks(reconnectTask);
            stopScan();
            closeGatt();
            scanner = adapter.getBluetoothLeScanner();
            if (scanner == null) {
                update("error", "Bluetooth LE chưa sẵn sàng.");
                return;
            }
            found.clear();
            ScanFilter filter = new ScanFilter.Builder().setServiceUuid(new ParcelUuid(SERVICE)).build();
            scanning = true;
            scanner.startScan(Collections.singletonList(filter),
                new ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build(), scanEvents);
            update("scanning", "Đang tìm đồng hồ WayDial trong 12 giây…");
            main.postDelayed(scanTimeout, 12000);
        } catch (SecurityException | IllegalStateException error) {
            stopScan();
            update("error", "Chưa quét được Bluetooth. Kiểm tra quyền và thử lại.");
        }
    }

    private void stopScan() {
        main.removeCallbacks(scanTimeout);
        if (scanning && scanner != null) {
            try { scanner.stopScan(scanEvents); } catch (SecurityException | IllegalStateException ignored) {}
        }
        scanning = false;
        scanner = null;
    }

    private void finishScan() {
        stopScan();
        update("idle", found.isEmpty() ? "Chưa tìm thấy đồng hồ. Kiểm tra nguồn rồi quét lại." :
            "Chọn đồng hồ WayDial trong danh sách.");
    }

    void select(String address) {
        Device device = found.get(address);
        if (device == null || !active || destroyed) return;
        retries = 0;
        lostAt = -1;
        allowPairing = true;
        preferred = device;
        connect(device, false);
    }

    private void restoreScreen() {
        if (preferred != null || adapter == null) return;
        String address = preferences.getString(SCREEN_ADDRESS, "");
        if (!BluetoothAdapter.checkBluetoothAddress(address)) return;
        try {
            BluetoothDevice device = adapter.getRemoteDevice(address);
            if (device.getBondState() == BluetoothDevice.BOND_BONDED) {
                allowPairing = false;
                preferred = new Device(device, preferences.getString(SCREEN_NAME, "WayDial ESP32"));
            } else if (adapter.isEnabled()) preferences.edit().remove(SCREEN_ADDRESS).remove(SCREEN_NAME).apply();
        } catch (SecurityException ignored) { permissionDenied(); }
    }

    private void connect(Device target, boolean autoConnect) {
        if (destroyed || !active) return;
        main.removeCallbacks(reconnectTask);
        stopScan();
        closeGatt();
        try {
            if (adapter == null || !adapter.isEnabled()) {
                update("lost", "Bluetooth đang tắt. WayDial sẽ kết nối lại khi bật.");
                return;
            }
            update(autoConnect ? "lost" : "connecting", autoConnect
                ? "Đang chờ " + target.name + " vào vùng kết nối…" : "Đang kết nối " + target.name + "…");
            gatt = target.device.connectGatt(context, autoConnect, gattEvents, BluetoothDevice.TRANSPORT_LE);
            if (gatt == null) {
                connectionFailed("Chưa kết nối được đồng hồ.", true);
                return;
            }
            main.postDelayed(connectTimeout, autoConnect ? AUTO_CONNECT_MS : DIRECT_CONNECT_MS);
        } catch (SecurityException error) { permissionDenied(); }
    }

    void disconnect() {
        preferred = null;
        retries = 0;
        lostAt = -1;
        allowPairing = false;
        preferences.edit().remove(SCREEN_ADDRESS).remove(SCREEN_NAME).apply();
        main.removeCallbacks(reconnectTask);
        stopScan();
        queued = null;
        closeGatt();
        update("idle", "Đã ngắt kết nối đồng hồ.");
    }

    private void ready() {
        main.removeCallbacks(connectTimeout);
        waitingForBond = false;
        allowPairing = false;
        session = ThreadLocalRandom.current().nextInt();
        sequence = 0;
        queued = null;
        String address = preferred.device.getAddress();
        if (!address.equals(preferences.getString(SCREEN_ADDRESS, ""))) {
            preferences.edit().putString(SCREEN_ADDRESS, address).putString(SCREEN_NAME, preferred.name).apply();
        }
        update("ready", "Đã kết nối " + preferred.name + ".");
        // The route shape makes packets up to 85 bytes; one write at a larger MTU beats a long write.
        // Ask for the same 517 the firmware update uses: the MTU can be exchanged only once per
        // connection, and the update then reuses it instead of falling back to long writes.
        if (routeShape && gatt != null) {
            try { gatt.requestMtu(517); } catch (SecurityException ignored) {}
        }
    }

    void publish(boolean guidance, int maneuver, int meters, int speedTenths, int speedLimit, int roadAlerts,
                 short[] shape, NavEngine.Frame frame, int sign, int signMeters) {
        if (!active || !isReady()) return;
        // Older firmware drops the whole packet, turn included, when byte 3 or the sign flags are set.
        if (!roadSigns) speedLimit = roadAlerts = 0;
        byte[] packet = NavPacket.encode(session, ++sequence, guidance, maneuver, meters, speedTenths,
            speedLimit, roadAlerts);
        // Older firmware rejects anything longer than 20 bytes.
        if (routeShape && guidance) packet = NavPacket.withShape(packet, shape);
        if (shownMap != null && frame != null) packet = NavPacket.withPose(packet, shownMap.pose(frame));
        if (signDetail && roadSigns && roadAlerts != 0)
            packet = NavPacket.withSign(packet, sign, signMeters, negotiatedMtu);
        enqueue(packet);
    }

    boolean showsMap() { return isReady() && mapCharacteristic != null && negotiatedMtu >= 100; }

    /** 0 motorcycle, 1 car, 2 taxi: the rider's choice, kept on the phone and by the screen. */
    int vehicle() { return preferences.getInt(VEHICLE_KEY, 0); }

    void chooseVehicle(int vehicle) {
        preferences.edit().putInt(VEHICLE_KEY, vehicle).apply();
        flush();
        report();
    }

    void onTap(java.util.function.IntConsumer listener) { tapped = listener; }

    /** Sends a message whose first byte is its kind, replacing an unsent one of that kind. */
    void sendExtra(byte[] message) {
        if (!isReady() || extrasCharacteristic == null) return;
        outbox.put(message[0], message);
        flush();
    }

    boolean hasFaces() { return extrasCharacteristic != null; }

    int dial() { return preferences.getInt(DIAL_KEY, 0); }

    void chooseDial(int dial) {
        preferences.edit().putInt(DIAL_KEY, dial).apply();
        sendExtra(new byte[] {4, (byte) dial});
        report();
    }

    /** Shows a new picture as the watch face. It waits on the phone until the screen has it all. */
    void choosePicture() {
        preferences.edit().putInt(DIAL_KEY, PHOTO).putBoolean(PICTURE_KEY, true).apply();
        loadPicture();
        flush();
        report();
    }

    java.io.File pictureFile() { return new java.io.File(context.getFilesDir(), "face.z"); }

    /** How much of the picture has gone, or -1 when none is waiting. */
    int picturePercent() {
        return !preferences.getBoolean(PICTURE_KEY, false) ? -1 : picture == null ? 0
            : Math.min(100, pictureChunk * pictureBytes() * 100 / picture.length);
    }

    private int pictureBytes() { return Math.min(480, negotiatedMtu - 3) - 5; }

    private void loadPicture() {
        picture = null;
        pictureChunk = 0;
        if (extrasCharacteristic == null || !preferences.getBoolean(PICTURE_KEY, false)) return;
        try { picture = java.nio.file.Files.readAllBytes(pictureFile().toPath()); }
        catch (java.io.IOException missing) { preferences.edit().putBoolean(PICTURE_KEY, false).apply(); }
    }

    /** The first message that fits one packet; longer ones wait for the packet size to be agreed. */
    private byte[] nextExtra() {
        for (byte[] message : outbox.values()) if (message.length <= Math.max(23, negotiatedMtu) - 3) return message;
        return null;
    }

    private byte[] nextPictureChunk() {
        if (picture == null || negotiatedMtu < 100) return null;
        int size = pictureBytes(), count = (picture.length + size - 1) / size, from = pictureChunk * size;
        int length = Math.min(size, picture.length - from);
        return ByteBuffer.allocate(5 + length).order(ByteOrder.LITTLE_ENDIAN).put((byte) 5)
            .putShort((short) pictureChunk).putShort((short) count).put(picture, from, length).array();
    }

    /** After a write of anything but navigation or map. The turn matters more than any of these. */
    private void onExtraWrite(int status) {
        main.removeCallbacks(writeTimeout);
        sending = false;
        boolean done = status == BluetoothGatt.GATT_SUCCESS;
        if (done) busyWrites = 0;
        else Log.w(TAG, sentKind + " write refused, status=" + status);
        switch (sentKind) {
            case VEHICLE:
                if (done) shownVehicle = sentVehicle;
                else vehicleCharacteristic = null;
                break;
            case TAPS: tapSwitch = null; break;
            case EXTRA: outbox.values().remove(sentExtra); break;
            default:
                // A picture chosen during this write has started again from its first part.
                if (!done) picture = null;
                else if (picture != null && sentExtra == picture && ++pictureChunk * pictureBytes() >= picture.length) {
                    Log.i(TAG, "Watch face sent, " + picture.length + " bytes");
                    picture = null;
                    preferences.edit().putBoolean(PICTURE_KEY, false).apply();
                    outbox.put((byte) 4, new byte[] {4, (byte) dial()});
                }
                if (pictureChunk % 8 == 0 || picture == null) report();
        }
        if (upgrade == Upgrade.WAIT_NAV) prepareTransfer();
        else flush();
    }

    /** Sends a map patch between navigation packets, which always go first. */
    void sendMap(MapPatch patch) {
        latestMap = patch;
        mapChunk = 0;
        flush();
    }

    String mapDiagnostic() {
        return "faces=" + hasFaces() + " taps=" + (hasFaces() && tapSwitch == null) + " dial=" + dial() + " picture=" + picturePercent() + " vehicle=" + vehicle() + " shownVehicle=" + shownVehicle + " mtu=" + negotiatedMtu + " mapReady=" + (mapCharacteristic != null) + " map=" + (shownMap == null ? "none" : String.valueOf(shownMap.id))
            + (latestMap == null ? "" : " mapBytes=" + latestMap.data.length)
            + (latestMap == shownMap ? "" : " mapChunk=" + mapChunk + "/" + mapChunks);
    }

    private byte[] nextMapChunk() {
        if (!showsMap() || latestMap == null || latestMap == shownMap || (mapChunk > 0 && mapChunk == mapChunks)) return null;
        if (mapChunk == 0) {
            mapBytes = Math.min(480, negotiatedMtu - 3) - MAP_HEADER;
            mapChunks = (latestMap.data.length + mapBytes - 1) / mapBytes;
            if (mapChunks > MAP_MAX_CHUNKS) return null;
        }
        int from = mapChunk * mapBytes, size = Math.min(mapBytes, latestMap.data.length - from);
        return ByteBuffer.allocate(MAP_HEADER + size).put((byte) latestMap.id).put((byte) mapChunk)
            .put((byte) mapChunks).put(latestMap.data, from, size).array();
    }

    private void onMapWrite(int status) {
        main.removeCallbacks(writeTimeout);
        sending = false;
        if (status == BluetoothGatt.GATT_SUCCESS) {
            busyWrites = 0;
            // A patch that arrived during this write has restarted the count at 0.
            if (sentMap == latestMap && ++mapChunk == mapChunks) {
                MapPatch sent = latestMap;
                // The screen unpacks a patch beside its drawing; name it only once it is ready.
                main.postDelayed(() -> {
                    if (sent == latestMap && mapChunk > 0 && mapChunk == mapChunks && mapCharacteristic != null) shownMap = sent;
                }, MAP_UNPACK_MS);
            }
        } else {
            // The turn matters more than the map: carry on without it on this connection.
            Log.w(TAG, "Map write refused, status=" + status);
            mapCharacteristic = null;
            shownMap = null;
        }
        if (upgrade == Upgrade.WAIT_NAV) prepareTransfer();
        else flush();
    }

    void firmwarePickerError(String text) { update(state, text); }

    boolean isReady() { return "ready".equals(state); }

    boolean canUpdate() { return isReady() && otaControl != null && otaData != null; }

    void beginUpdate(byte[] image) {
        if (!canUpdate() || !active || gatt == null) {
            firmwarePickerError("Kết nối lại đồng hồ hỗ trợ cập nhật rồi thử lại.");
            return;
        }
        queued = null;
        main.removeCallbacks(retryWrite);
        updateImage = image;
        otaOffset = 0;
        otaPercent = -1;
        upgrade = Upgrade.WAIT_NAV;
        update("updating", "Đang chuẩn bị cập nhật đồng hồ. Giữ app mở và đừng rút nguồn đồng hồ.");
        if (!sending) prepareTransfer();
    }

    private void prepareTransfer() {
        if (upgrade != Upgrade.WAIT_NAV) return;
        upgrade = Upgrade.MTU;
        try {
            gatt.requestConnectionPriority(BluetoothGatt.CONNECTION_PRIORITY_HIGH);
            if (negotiatedMtu > 23) startTransfer(negotiatedMtu - 3);
            else if (gatt.requestMtu(517)) main.postDelayed(mtuTimeout, 3000);
            else startTransfer(20);
        } catch (SecurityException error) { updateFailed("Bluetooth chưa được cấp quyền."); }
    }

    private void startTransfer(int payloadSize) {
        if (upgrade != Upgrade.MTU) return;
        main.removeCallbacks(mtuTimeout);
        otaChunk = Math.min(480, Math.max(20, payloadSize));
        otaWrite(Upgrade.BEGIN, otaControl, new byte[]{1});
    }

    private void otaWrite(Upgrade phase, BluetoothGattCharacteristic target, byte[] bytes) {
        upgrade = phase;
        try {
            if (!write(target, bytes)) { updateFailed("Không gửi được dữ liệu cập nhật."); return; }
        } catch (SecurityException error) { updateFailed("Bluetooth chưa được cấp quyền."); return; }
        main.postDelayed(otaTimeout, 10000);
    }

    private void otaRead(Upgrade phase) {
        upgrade = phase;
        try {
            if (!gatt.readCharacteristic(otaControl)) { updateFailed("Không đọc được trạng thái cập nhật."); return; }
        } catch (SecurityException error) { updateFailed("Bluetooth chưa được cấp quyền."); return; }
        main.postDelayed(otaTimeout, 10000);
    }

    private void nextData(int end, Upgrade phase) {
        int next = Math.min(end, otaOffset + otaChunk);
        byte[] bytes = Arrays.copyOfRange(updateImage, otaOffset, next);
        otaOffset = next;
        otaWrite(phase, otaData, bytes);
    }

    private void onOtaWrite(BluetoothGattCharacteristic characteristic, int status) {
        boolean dataWrite = upgrade == Upgrade.HEADER || upgrade == Upgrade.IMAGE;
        if (characteristic != (dataWrite ? otaData : otaControl)) return;
        main.removeCallbacks(otaTimeout);
        if (status != BluetoothGatt.GATT_SUCCESS) { updateFailed("Đồng hồ từ chối ghi dữ liệu cập nhật."); return; }
        switch (upgrade) {
            case BEGIN: nextData(FirmwarePackage.HEADER_BYTES, Upgrade.HEADER); break;
            case HEADER:
                if (otaOffset < FirmwarePackage.HEADER_BYTES) nextData(FirmwarePackage.HEADER_BYTES, Upgrade.HEADER);
                else otaRead(Upgrade.CHECK_HEADER);
                break;
            case IMAGE:
                int percent = (otaOffset - FirmwarePackage.HEADER_BYTES) * 100
                    / (updateImage.length - FirmwarePackage.HEADER_BYTES);
                if (percent / 5 != otaPercent / 5 || otaPercent < 0) {
                    otaPercent = percent;
                    update("updating", "Đã truyền " + percent + "%. Giữ app mở và đừng rút nguồn đồng hồ.");
                }
                if (otaOffset < updateImage.length) nextData(updateImage.length, Upgrade.IMAGE);
                else otaWrite(Upgrade.FINISH, otaControl, new byte[]{2});
                break;
            case FINISH: otaRead(Upgrade.VERIFY); break;
            case REBOOT:
                retries = 0;
                servicesRefreshed = false;
                connectionFailed("Ảnh đã được đồng hồ xác minh. Đang kết nối lại sau khi khởi động.", true);
                break;
            default: break;
        }
    }

    private void onOtaStatus(byte[] bytes, int status) {
        if (upgrade != Upgrade.CHECK_HEADER && upgrade != Upgrade.VERIFY) return;
        main.removeCallbacks(otaTimeout);
        if (status != BluetoothGatt.GATT_SUCCESS || bytes == null || bytes.length != 12 || bytes[0] != 1) {
            updateFailed("Không đọc được xác nhận từ đồng hồ.");
            return;
        }
        ByteBuffer reply = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
        int written = reply.getInt(4), total = reply.getInt(8);
        if (upgrade == Upgrade.CHECK_HEADER && bytes[1] == 2 && written == 0 &&
            total == updateImage.length - FirmwarePackage.HEADER_BYTES) {
            nextData(updateImage.length, Upgrade.IMAGE);
        } else if (upgrade == Upgrade.VERIFY && bytes[1] == 3 && written == total &&
            total == updateImage.length - FirmwarePackage.HEADER_BYTES) {
            otaWrite(Upgrade.REBOOT, otaControl, new byte[]{3});
        } else {
            updateFailed(bytes[2] == 2 ? "Chữ ký gói cập nhật không khớp với đồng hồ." :
                "Đồng hồ chưa xác minh được gói cập nhật (mã " + (bytes[2] & 255) + ").");
        }
    }

    private void updateFailed(String text) {
        connectionFailed(text, false);
        // Leave the reason readable for a while, then carry on as before.
        scheduleReconnect(8000);
    }

    /** Tries again after an error that stopped the automatic reconnection. */
    void retry() {
        if (!active || gatt != null || scanning) return;
        restoreScreen();
        retries = 0;
        scheduleReconnect(0);
    }

    /** Between a found connection and its end, when the phone must not fall asleep. */
    boolean busy() { return isReady() || "connecting".equals(state) || "pairing".equals(state) || upgrade != null; }

    boolean knowsScreen() { return preferred != null; }

    /** Progress of the running update, or -1 while it is being prepared or checked. */
    int updatePercent() { return upgrade == Upgrade.IMAGE ? otaPercent : -1; }

    void clearScreen() {
        queued = null;
        if ("ready".equals(state)) enqueue(NavPacket.encode(session, ++sequence, false, 0, 0, -1, 0, 0));
    }

    private void enqueue(byte[] bytes) {
        queued = bytes;
        queuedAt = SystemClock.elapsedRealtime();
        flush();
    }

    private void flush() {
        if (sending || gatt == null || packetCharacteristic == null || !"ready".equals(state)) return;
        main.removeCallbacks(retryWrite);
        if (queued != null && SystemClock.elapsedRealtime() - queuedAt > FRAME_MAX_AGE_MS) queued = null;
        Kind kind;
        byte[] bytes = queued;
        BluetoothGattCharacteristic target = packetCharacteristic;
        byte[] extra = nextExtra();
        if (bytes != null) kind = Kind.NAV;
        else if (tapSwitch != null) {
            kind = Kind.TAPS;
            bytes = android.bluetooth.BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE;
        } else if (extra != null) {
            kind = Kind.EXTRA;
            target = extrasCharacteristic;
            bytes = extra;
        } else if (vehicleCharacteristic != null && shownVehicle != vehicle()) {
            kind = Kind.VEHICLE;
            target = vehicleCharacteristic;
            bytes = new byte[] {(byte) vehicle()};
        } else if ((bytes = nextMapChunk()) != null) {
            kind = Kind.MAP;
            target = mapCharacteristic;
        } else {
            kind = Kind.PICTURE;
            target = extrasCharacteristic;
            bytes = nextPictureChunk();
        }
        if (bytes == null) return;
        boolean isMap = kind == Kind.MAP;
        queued = null;
        sentKind = kind;
        sentExtra = kind == Kind.PICTURE ? picture : bytes;
        if (kind == Kind.VEHICLE) sentVehicle = bytes[0];
        if (isMap) sentMap = latestMap;
        int result;
        try { result = kind == Kind.TAPS ? switchStatus(tapSwitch, bytes) : writeStatus(target, bytes); }
        catch (SecurityException error) {
            connectionFailed("Bluetooth chưa được cấp quyền.", false);
            return;
        }
        if (result == BluetoothStatusCodes.ERROR_GATT_WRITE_REQUEST_BUSY && busyWrites++ < 3) {
            if (kind == Kind.NAV) queued = bytes;
            main.postDelayed(retryWrite, 125);
            return;
        }
        if (result != BluetoothStatusCodes.SUCCESS) {
            connectionFailed("Chưa gửi được dữ liệu. Đang nối lại.", true);
            return;
        }
        if (kind == Kind.NAV) {
            pendingSeq = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).getInt(8);
            pendingLimit = (bytes[1] & 0x80) == 0 ? 0 : bytes[3] & 255;
            int tail=bytes.length-5;
            boolean detail=tail>=NavPacket.SIZE && bytes[tail]==0x57 && bytes[tail+1]==0x53;
            pendingSign=detail ? bytes[tail+2]&255 : 0;
            pendingMeters=detail ? (bytes[tail+3]&255) | ((bytes[tail+4]&255)<<8) : 0;
        }
        sending = true;
        main.postDelayed(writeTimeout, 3500);
    }

    private boolean write(BluetoothGattCharacteristic target, byte[] bytes) {
        return writeStatus(target, bytes) == BluetoothStatusCodes.SUCCESS;
    }

    private int switchStatus(android.bluetooth.BluetoothGattDescriptor target, byte[] bytes) {
        if (Build.VERSION.SDK_INT >= 33) return gatt.writeDescriptor(target, bytes);
        return target.setValue(bytes) && gatt.writeDescriptor(target)
            ? BluetoothStatusCodes.SUCCESS : BluetoothStatusCodes.ERROR_UNKNOWN;
    }

    private int writeStatus(BluetoothGattCharacteristic target, byte[] bytes) {
        if (Build.VERSION.SDK_INT >= 33) {
            return gatt.writeCharacteristic(target, bytes, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT);
        }
        target.setWriteType(BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT);
        return target.setValue(bytes) && gatt.writeCharacteristic(target)
            ? BluetoothStatusCodes.SUCCESS : BluetoothStatusCodes.ERROR_UNKNOWN;
    }

    /** BluetoothGatt.refresh() is not public API; without it only the new features stay hidden. */
    private boolean refreshServices(BluetoothGatt client) {
        try {
            if (!Boolean.TRUE.equals(BluetoothGatt.class.getMethod("refresh").invoke(client))) return false;
        } catch (ReflectiveOperationException | RuntimeException error) {
            Log.w(TAG, "Stored services not refreshed", error);
            return false;
        }
        Log.i(TAG, "Reading the services from the screen again");
        main.removeCallbacks(connectTimeout);
        main.postDelayed(connectTimeout, DISCOVERY_MS);
        main.postDelayed(() -> {
            if (client != gatt || destroyed) return;
            try {
                if (!client.discoverServices()) connectionFailed("Không đọc được dịch vụ của đồng hồ.", true);
            } catch (SecurityException error) { connectionFailed("Bluetooth chưa được cấp quyền.", false); }
        }, 600);
        return true;
    }

    private void closeGatt() {
        main.removeCallbacks(connectTimeout);
        main.removeCallbacks(writeTimeout);
        main.removeCallbacks(retryWrite);
        main.removeCallbacks(otaTimeout);
        main.removeCallbacks(mtuTimeout);
        waitingForBond = false;
        busyWrites = 0;
        sending = false;
        queued = null;
        packetCharacteristic = null;
        roadSigns = false;
        signDetail = false;
        routeShape = false;
        mapCharacteristic = vehicleCharacteristic = null;
        shownVehicle = -1;
        extrasCharacteristic = null;
        tapSwitch = null;
        outbox.clear();
        picture = null;
        shownMap = null;
        mapChunk = 0;
        negotiatedMtu = 0;
        otaControl = otaData = null;
        upgrade = null;
        updateImage = null;
        BluetoothGatt old = gatt;
        gatt = null;
        if (old != null) {
            try {
                old.disconnect();
                old.close();
            } catch (SecurityException ignored) {}
        }
    }

    private void scheduleReconnect(long delay) {
        main.removeCallbacks(reconnectTask);
        if (!active || preferred == null || adapter == null) return;
        try {
            if (adapter.isEnabled()) main.postDelayed(reconnectTask, delay);
            else update("lost", "Bluetooth đang tắt. WayDial sẽ kết nối lại khi bật.");
        } catch (SecurityException error) { permissionDenied(); }
    }

    private void reconnect() {
        if (!active || preferred == null || gatt != null || scanning) return;
        boolean autoConnect = retries >= 2;
        retries = Math.min(retries + 1, RETRY_DELAYS_MS.length - 1);
        connect(preferred, autoConnect);
    }

    private void onConnectTimeout() {
        connectionFailed(waitingForBond ? "Ghép nối đã hết thời gian."
            : "Đồng hồ chưa phản hồi. WayDial sẽ kết nối lại.", !waitingForBond);
    }

    private void connectionFailed(String text, boolean retry) {
        if (retry && isReady() && lostAt < 0) lostAt = SystemClock.elapsedRealtime();
        main.removeCallbacks(reconnectTask);
        closeGatt();
        boolean willRetry = retry && preferred != null;
        update(willRetry ? "lost" : "error", text);
        if (willRetry) scheduleReconnect(RETRY_DELAYS_MS[retries]);
    }

    void close() {
        destroyed = true;
        main.removeCallbacksAndMessages(null);
        stopScan();
        closeGatt();
        context.unregisterReceiver(bondEvents);
    }

    private final class ScanEvents extends ScanCallback {
        @Override public void onScanResult(int callbackType, ScanResult result) {
            main.post(() -> {
                if (!scanning || destroyed) return;
                BluetoothDevice discovered = result.getDevice();
                String address = discovered.getAddress();
                if (found.containsKey(address)) return;
                String name = result.getScanRecord() == null ? null : result.getScanRecord().getDeviceName();
                found.put(address, new Device(discovered, name));
                report();
            });
        }

        @Override public void onScanFailed(int errorCode) {
            main.post(() -> {
                if (!scanning) return;
                stopScan();
                update("error", "Quét Bluetooth chưa thành công. Hãy thử lại.");
            });
        }
    }

    private final class GattEvents extends BluetoothGattCallback {
        @Override public void onServiceChanged(BluetoothGatt client) {
            main.post(() -> {
                if (client == gatt && "ready".equals(state) && otaControl == null) {
                    connectionFailed("Đồng hồ vừa cập nhật dịch vụ Bluetooth. Đang kết nối lại.", true);
                }
            });
        }

        @Override
        public void onConnectionStateChange(BluetoothGatt client, int status, int connection) {
            main.post(() -> {
                if (client != gatt || destroyed) return;
                if (status == BluetoothGatt.GATT_SUCCESS && connection == BluetoothProfile.STATE_CONNECTED) {
                    try {
                        // Reported so the service keeps the phone awake until the screen is ready.
                        update("connecting", "Đang kết nối " + preferred.name + "…");
                        main.removeCallbacks(connectTimeout);
                        main.postDelayed(connectTimeout, DISCOVERY_MS);
                        if (!client.discoverServices()) connectionFailed("Không đọc được dịch vụ của đồng hồ.", true);
                    } catch (SecurityException error) { connectionFailed("Bluetooth chưa được cấp quyền.", false); }
                } else if (connection == BluetoothProfile.STATE_DISCONNECTED || status != BluetoothGatt.GATT_SUCCESS) {
                    Log.i(TAG, "GATT disconnected, status=" + status);
                    if (upgrade == Upgrade.REBOOT) connectionFailed("Đồng hồ đang khởi động lại.", true);
                    else if (upgrade != null) updateFailed("Mất kết nối khi cập nhật. Có thể ghép lại và thử lại.");
                    else connectionFailed(waitingForBond ? "Ghép nối chưa hoàn tất. Hãy quét lại." : "Đồng hồ mất kết nối.", !waitingForBond);
                }
            });
        }

        @Override
        public void onServicesDiscovered(BluetoothGatt client, int status) {
            main.post(() -> {
                if (client != gatt || destroyed) return;
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    connectionFailed("Chưa đọc được dịch vụ Bluetooth. Đang nối lại.", true);
                    return;
                }
                BluetoothGattService service = client.getService(SERVICE);
                packetCharacteristic = service == null ? null : service.getCharacteristic(PACKET);
                otaControl = service == null ? null : service.getCharacteristic(OTA_CONTROL);
                otaData = service == null ? null : service.getCharacteristic(OTA_DATA);
                roadSigns = service != null && service.getCharacteristic(FEATURES) != null;
                signDetail = service != null && service.getCharacteristic(SIGN_DETAIL) != null;
                routeShape = service != null && service.getCharacteristic(ROUTE) != null;
                mapCharacteristic = service == null ? null : service.getCharacteristic(MAP);
                vehicleCharacteristic = service == null ? null : service.getCharacteristic(VEHICLE);
                extrasCharacteristic = service == null ? null : service.getCharacteristic(EXTRAS);
                BluetoothGattCharacteristic taps = service == null ? null : service.getCharacteristic(TAPS);
                tapSwitch = taps == null ? null : taps.getDescriptor(NOTIFY);
                try { if (tapSwitch != null && !client.setCharacteristicNotification(taps, true)) tapSwitch = null; }
                catch (SecurityException error) { tapSwitch = null; }
                if (extrasCharacteristic != null) outbox.put((byte) 4, new byte[] {4, (byte) dial()});
                loadPicture();
                // Android keeps the service list of a bonded screen, even across firmware updates, so
                // missing features may only mean an old list. Read it from the screen once.
                if ((mapCharacteristic == null || !signDetail || vehicleCharacteristic == null || extrasCharacteristic == null) && !servicesRefreshed) {
                    servicesRefreshed = true;
                    if (refreshServices(client)) return;
                }
                if (packetCharacteristic == null ||
                    (packetCharacteristic.getProperties() & BluetoothGattCharacteristic.PROPERTY_WRITE) == 0) {
                    connectionFailed("Đồng hồ chưa có phần mềm WayDial Bluetooth phù hợp.", false);
                    return;
                }
                try {
                    int bond = client.getDevice().getBondState();
                    if (bond == BluetoothDevice.BOND_BONDED) {
                        ready();
                    } else if (!allowPairing) {
                        connectionFailed("Đồng hồ đã mất ghép nối. Hãy quét và ghép nối lại.", false);
                    } else {
                        waitingForBond = true;
                        update("pairing", "Nhập mã 6 số trên đồng hồ tròn khi điện thoại hỏi.");
                        main.removeCallbacks(connectTimeout);
                        main.postDelayed(connectTimeout, 60000);
                        if (bond != BluetoothDevice.BOND_BONDING && !client.getDevice().createBond()) {
                            connectionFailed("Điện thoại chưa bắt đầu ghép nối được.", false);
                        }
                    }
                } catch (SecurityException error) { connectionFailed("Bluetooth chưa được cấp quyền.", false); }
            });
        }

        @Override
        public void onCharacteristicWrite(BluetoothGatt client, BluetoothGattCharacteristic characteristic, int status) {
            main.post(() -> {
                if (client != gatt || destroyed) return;
                if (upgrade != null && (characteristic == otaControl || characteristic == otaData)) {
                    onOtaWrite(characteristic, status);
                    return;
                }
                if (characteristic == mapCharacteristic && mapCharacteristic != null) {
                    onMapWrite(status);
                    return;
                }
                if (characteristic != packetCharacteristic
                    && (characteristic == vehicleCharacteristic || characteristic == extrasCharacteristic)) {
                    onExtraWrite(status);
                    return;
                }
                if (characteristic != packetCharacteristic) return;
                main.removeCallbacks(writeTimeout);
                sending = false;
                if (status == BluetoothGatt.GATT_SUCCESS) {
                    retries = 0;
                    busyWrites = 0;
                    acknowledgedFrames++;
                    ackSeq = pendingSeq;
                    ackLimit = pendingLimit;
                    ackSign = pendingSign;
                    ackMeters = pendingMeters;
                    if (lostAt >= 0) {
                        lastRecovery = SystemClock.elapsedRealtime() - lostAt;
                        lostAt = -1;
                        recoveries++;
                        Log.i(TAG, "Navigation write acknowledged after reconnect in " + lastRecovery + " ms");
                    }
                    if (upgrade == Upgrade.WAIT_NAV) prepareTransfer();
                    else flush();
                }
                else if (status == BluetoothGatt.GATT_INSUFFICIENT_AUTHENTICATION ||
                         status == BluetoothGatt.GATT_INSUFFICIENT_ENCRYPTION) {
                    boolean retry = retries < 2;
                    connectionFailed(retry ? "Đang khôi phục liên kết Bluetooth đã ghép nối."
                        : "Không xác thực được đồng hồ. Hãy quét và ghép nối lại.", retry);
                } else if (upgrade == null && status == BluetoothGatt.GATT_CONNECTION_CONGESTED && busyWrites++ < 3) {
                    main.postDelayed(retryWrite, 125);
                } else connectionFailed("Gửi dữ liệu đến đồng hồ chưa thành công.", true);
            });
        }

        @Override public void onDescriptorWrite(BluetoothGatt client, android.bluetooth.BluetoothGattDescriptor descriptor, int status) {
            main.post(() -> { if (client == gatt && !destroyed && sending && sentKind == Kind.TAPS) onExtraWrite(status); });
        }

        @Override public void onCharacteristicChanged(BluetoothGatt client, BluetoothGattCharacteristic characteristic, byte[] value) {
            if (!TAPS.equals(characteristic.getUuid()) || value == null || value.length != 1) return;
            main.post(() -> { if (client == gatt && isReady()) tapped.accept(value[0]); });
        }

        @Override public void onCharacteristicChanged(BluetoothGatt client, BluetoothGattCharacteristic characteristic) {
            byte[] value = characteristic.getValue();
            onCharacteristicChanged(client, characteristic, value == null ? null : value.clone());
        }

        @Override public void onMtuChanged(BluetoothGatt client, int mtu, int status) {
            main.post(() -> {
                if (client != gatt) return;
                if (status == BluetoothGatt.GATT_SUCCESS) negotiatedMtu = mtu;
                if (upgrade == Upgrade.MTU) startTransfer(status == BluetoothGatt.GATT_SUCCESS ? mtu - 3 : 20);
            });
        }

        @Override public void onCharacteristicRead(BluetoothGatt client, BluetoothGattCharacteristic characteristic,
                                                     byte[] value, int status) {
            main.post(() -> { if (client == gatt && characteristic == otaControl) onOtaStatus(value, status); });
        }

        @Override public void onCharacteristicRead(BluetoothGatt client, BluetoothGattCharacteristic characteristic, int status) {
            byte[] value = characteristic.getValue();
            onCharacteristicRead(client, characteristic, value == null ? null : value.clone(), status);
        }
    }

    private final class BondEvents extends BroadcastReceiver {
        @Override public void onReceive(Context unused, Intent intent) {
            if (destroyed) return;
            String action = intent.getAction();
            if (BluetoothAdapter.ACTION_STATE_CHANGED.equals(action)) {
                int radio = intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR);
                if (radio == BluetoothAdapter.STATE_TURNING_OFF || radio == BluetoothAdapter.STATE_OFF) {
                    stopScan();
                    if (upgrade != null) updateFailed("Bluetooth đã tắt khi đang cập nhật đồng hồ.");
                    else if (preferred != null) connectionFailed("Bluetooth đang tắt. WayDial sẽ kết nối lại khi bật.", true);
                } else if (radio == BluetoothAdapter.STATE_ON && active && gatt == null) {
                    restoreScreen();
                    if (preferred != null) {
                        retries = 0;
                        scheduleReconnect(0);
                    }
                }
                return;
            }

            if (!BluetoothDevice.ACTION_BOND_STATE_CHANGED.equals(action) || !waitingForBond || gatt == null) return;
            BluetoothDevice device = Build.VERSION.SDK_INT >= 33
                ? intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE, BluetoothDevice.class)
                : intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE);
            if (!gatt.getDevice().equals(device)) return;
            try {
                if (device.getBondState() == BluetoothDevice.BOND_BONDED) ready();
                else if (device.getBondState() == BluetoothDevice.BOND_NONE &&
                    intent.getIntExtra(BluetoothDevice.EXTRA_PREVIOUS_BOND_STATE, BluetoothDevice.BOND_NONE)
                    == BluetoothDevice.BOND_BONDING) connectionFailed("Ghép nối chưa được xác nhận.", false);
            } catch (SecurityException error) { connectionFailed("Bluetooth chưa được cấp quyền.", false); }
        }
    }
}
