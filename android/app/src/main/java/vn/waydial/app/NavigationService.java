package vn.waydial.app;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.os.Binder;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;
import java.io.FileDescriptor;
import java.io.PrintWriter;
import org.json.JSONObject;

/**
 * Gives the round screen what Waze Mod cannot: the map around the rider and the road to the next
 * turn. Runs by itself once started, and uses GPS only while the screen is connected.
 */
public final class NavigationService extends Service implements LocationListener {
    private static final String RUN = "vn.waydial.app.RUN", STOP = "vn.waydial.app.STOP";
    private static final int NOTICE = 301;
    private static final String CHANNEL = "waydial_navigation";
    private static final long TICK_MS = 850, HOLD_MS = 30000, PARKED_MS = 300000, LINE_MS = 5000;
    /** Less accurate than this, a position says too little to draw a map around. */
    private static final double MAP_ACCURACY = 100;
    /** Below this speed the GPS bearing is noise, so the map keeps its last heading. */
    private static final double TURN_MAP_SPEED = 1.5;

    interface Listener { void changed(); }

    final class Link extends Binder {
        NavigationService service() { return NavigationService.this; }
    }

    private final Link binder = new Link();
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable tick = this::heartbeat;
    final WazeLink waze = new WazeLink(this);
    WayDialBle bluetooth;
    private Extras extras;
    private final WatchFeed watch = new WatchFeed();
    /** Newest report from WayDialBle: state, message, canUpdate, devices. */
    JSONObject screen = new JSONObject();
    private Listener listener;
    private MapSource map;
    private OfflineRoad offlineRoad;
    private RoadPath roadPath;
    private LocationManager locator;
    private PowerManager.WakeLock wakeLock;
    private boolean running, locating, listening, headingKnown;
    private NavEngine.Fix fix;
    private OfflineRoad.Ahead ahead;
    /** Where the map stands, held through short GPS dropouts. */
    private NavEngine.Frame frame;
    private long frameAt;
    private double frameAccuracy;
    private boolean parked;
    /** The road line shown last, kept while GPS drops out. */
    private RoadPath.Path line;
    private int lineTurn, lineMeters;
    private long lineAt;
    private volatile String diagnostic = "waiting";

    static void run(android.content.Context context) {
        context.startForegroundService(new Intent(context, NavigationService.class).setAction(RUN));
    }

    @Override public void onCreate() {
        super.onCreate();
        waze.restore();
        waze.reader = (snapshot, at) -> { if (running) watch.read(snapshot, at, bluetooth.vehicle()); };
        // Left behind by 0.7.0, whose warnings buzzed the wrist.
        getSystemService(NotificationManager.class).deleteNotificationChannel("waydial_wrist");
        locator = getSystemService(LocationManager.class);
        wakeLock = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "WayDial:Navigation");
        wakeLock.setReferenceCounted(false);
        bluetooth = new WayDialBle(this, state -> {
            screen = state;
            follow();
            changed();
        });
        extras = new Extras(this, bluetooth);
        map = new MapSource(this, bluetooth::sendMap);
        try (android.content.res.AssetFileDescriptor file = getAssets().openFd("hanoi.wdh");
             java.io.FileInputStream input = file.createInputStream()) {
            offlineRoad = new OfflineRoad(input.getChannel().map(java.nio.channels.FileChannel.MapMode.READ_ONLY,
                file.getStartOffset(), file.getLength()));
            roadPath = new RoadPath(offlineRoad);
        } catch (java.io.IOException invalid) { Log.w("WayDial", "Offline road data unavailable", invalid); }
        getSystemService(NotificationManager.class).createNotificationChannel(
            new NotificationChannel(CHANNEL, "Bản đồ cho đồng hồ", NotificationManager.IMPORTANCE_LOW));
    }

    @Override public IBinder onBind(Intent intent) { return binder; }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        if (intent != null && STOP.equals(intent.getAction())) {
            running = false;
            bluetooth.clearScreen();
            // Let the empty packet leave before the connection closes.
            main.postDelayed(() -> { if (!running) halt(); }, 400);
            return START_NOT_STICKY;
        }
        // Android refuses GPS to a service it restarted itself; the rider then has to open the app.
        if (!foreground(granted(Manifest.permission.ACCESS_FINE_LOCATION)) && !foreground(false)) {
            halt();
            return START_NOT_STICKY;
        }
        running = true;
        bluetooth.setActive(true);
        bluetooth.retry();
        follow();
        changed();
        return START_STICKY;
    }

    private boolean foreground(boolean location) {
        locating = location;
        try {
            if (Build.VERSION.SDK_INT >= 29) startForeground(NOTICE, notification(),
                ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
                    | (location ? ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION : 0));
            else startForeground(NOTICE, notification());
            return true;
        } catch (RuntimeException denied) {
            Log.w("WayDial", "Background start refused, location=" + location, denied);
            return false;
        }
    }

    private void halt() {
        running = false;
        follow();
        bluetooth.setActive(false);
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
        changed();
    }

    private Notification notification() {
        int options = PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE;
        Intent open = new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
        Intent stop = new Intent(this, NavigationService.class).setAction(STOP);
        return new Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_menu_directions)
            .setContentTitle(locating ? "WayDial chạy ngầm" : "Bản đồ đồng hồ đang tạm dừng")
            .setContentText(locating ? "Tự gửi bản đồ khi đồng hồ kết nối. GPS chỉ bật lúc đó."
                : "Chạm để mở WayDial và bật lại bản đồ.")
            .setContentIntent(PendingIntent.getActivity(this, 0, open, options))
            .addAction(new Notification.Action.Builder(null, "Dừng",
                PendingIntent.getService(this, 1, stop, options)).build())
            .setOnlyAlertOnce(true).setOngoing(true).setCategory(Notification.CATEGORY_SERVICE).build();
    }

    void attach(Listener next) { listener = next; }
    void detach(Listener prior) { if (listener == prior) listener = null; }
    private void changed() { if (listener != null) listener.changed(); }

    boolean running() { return running; }
    boolean hasFix() { return fix != null && fix.usable(SystemClock.elapsedRealtime()); }
    boolean sendsMap() { return listening && held(SystemClock.elapsedRealtime()) && bluetooth.showsMap(); }
    boolean granted(String permission) { return checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED; }

    /** Matches GPS, the Waze link and the wake lock to whether the screen is connected. */
    private void follow() {
        boolean wanted = running && bluetooth != null && bluetooth.isReady();
        if (wanted && !listening && locating) {
            try {
                locator.requestLocationUpdates(LocationManager.GPS_PROVIDER, 1000, 0, this);
                listening = true;
                // Fills in where satellites are out of sight, as Waze does.
                if (Build.VERSION.SDK_INT >= 31 && locator.hasProvider(LocationManager.FUSED_PROVIDER))
                    locator.requestLocationUpdates(LocationManager.FUSED_PROVIDER, 1000, 0, this);
            } catch (SecurityException | IllegalArgumentException error) { Log.w("WayDial", "No GPS", error); }
        } else if (!wanted && listening) {
            locator.removeUpdates(this);
            listening = false;
            lostFix();
        }
        if (running && bluetooth != null && bluetooth.busy()) wakeLock.acquire();
        else if (wakeLock.isHeld()) wakeLock.release();
        if (!wanted) waze.sync(false);
        if (!wanted && extras != null) extras.stop();
        main.removeCallbacks(tick);
        if (wanted) main.post(tick);
    }

    /** Good enough for the weather, also indoors. */
    private Location lastPlace() {
        Location best = null;
        try {
            for (String provider : locator.getProviders(true)) {
                Location next = locator.getLastKnownLocation(provider);
                if (next != null && (best == null || next.getElapsedRealtimeNanos() > best.getElapsedRealtimeNanos())) best = next;
            }
        } catch (SecurityException denied) { return null; }
        return best;
    }

    private void lostFix() {
        fix = null;
        ahead = null;
        if (offlineRoad != null) offlineRoad.reset();
    }

    @Override public void onLocationChanged(Location location) {
        NavEngine.Fix next;
        try { next = new NavEngine.Fix(location); } catch (IllegalArgumentException invalid) { return; }
        long now = SystemClock.elapsedRealtime();
        if (!next.fresh(now) || !(next.accuracy > 0) || (fix != null && next.time <= fix.time)) return;
        if (!LocationManager.GPS_PROVIDER.equals(location.getProvider()) && fix != null && fix.usable(now)) return;
        fix = next;
        ahead = offlineRoad == null ? null : offlineRoad.update(
            fix.lat, fix.lon, fix.bearing, fix.accuracy, fix.kmh(now), fix.time);
    }

    @Override public void onProviderDisabled(String provider) {}
    @Override public void onProviderEnabled(String provider) {}
    @Override public void onStatusChanged(String provider, int value, Bundle extras) {}

    private void heartbeat() {
        long now = SystemClock.elapsedRealtime();
        if (fix != null && !fix.fresh(now)) lostFix();
        waze.sync(true);
        extras.tick(lastPlace());
        double speed = fix == null ? Double.NaN : fix.kmh(now);
        boolean validSpeed = Double.isFinite(speed);
        // The screen prefers Waze Mod's own limit and alerts; these fill in where it has none.
        int limit = offlineRoad == null || fix == null ? 0 : offlineRoad.speedLimit(fix.time, now);
        OfflineRoad.Ahead sign = ahead != null && now - ahead.time <= 3000
            && (ahead.crossing() || ahead.warnOnDial()) ? ahead : null;
        int alerts = sign == null ? 0 : sign.camera() ? NavPacket.ALERT_CAMERA : NavPacket.ALERT_HAZARD;

        NavEngine.Frame place = place(now);
        int wazeTurn = waze.turn(now), meters = 0;
        short[] shape = null;
        String path = "none";
        if (wazeTurn == 0) {
            if (roadPath != null) roadPath.reset();
        } else {
            meters = waze.turnMeters(now, validSpeed ? speed / 3.6 : 0);
            // Without a new position only a parked rider is still where the last one was.
            boolean known = place != null && (parked || now - frameAt < TICK_MS * 2);
            RoadPath.Path found = roadPath == null || !known ? null : roadPath.find(place.origin.lat, place.origin.lon,
                headingKnown ? place.heading : Double.NaN, wazeTurn, meters, frameAccuracy);
            path = found != null ? "drawn" : known ? "unmatched" : "noPosition";
            if (found != null) {
                line = found;
                lineTurn = wazeTurn;
                lineMeters = meters;
                lineAt = now;
            } else if (place != null && line != null && lineTurn == wazeTurn
                    && (now - lineAt <= LINE_MS || Math.abs(meters - lineMeters) <= 25)) {
                found = line;
                path = "held";
            }
            if (found != null) {
                NavEngine.Route road = new NavEngine.Route(found.points);
                place = road.frame(found.along);
                shape = road.shape(found.along, place);
                frame = place;
            }
        }
        if (place != null && bluetooth.showsMap()) map.update(place);
        bluetooth.publish(wazeTurn != 0, dialTurn(wazeTurn, meters), meters,
            validSpeed ? (int) Math.round(speed * 10) : -1, limit, alerts,
            shape, place, sign == null ? 0 : sign.signType(), sign == null ? 0 : sign.meters);
        diagnostic = "gps=" + listening + " fresh=" + hasFix() + " speed=" + (validSpeed ? Math.round(speed) : -1)
            + " osmLimit=" + limit + " osmSign=" + (sign != null) + " wake=" + wakeLock.isHeld()
            + " waze=" + waze.fresh(now) + " wazePath=" + path
            + " place=" + (frame == null ? "none" : Math.round(frameAccuracy) + "m/" + (now - frameAt) / 1000 + "s" + (parked ? "/parked" : ""));
        changed();
        main.postDelayed(tick, TICK_MS);
    }

    /** Position and heading from GPS alone. */
    private NavEngine.Frame place(long now) {
        if (fix != null && fix.fresh(now) && fix.accuracy <= MAP_ACCURACY) {
            boolean moving = fix.speed >= TURN_MAP_SPEED && Double.isFinite(fix.bearing);
            // Parked, a worse position that agrees with a better one is only noise.
            boolean noise = !moving && held(now) && parked && fix.accuracy > frameAccuracy + 5
                && NavEngine.distance(frame.origin, fix) <= fix.accuracy;
            headingKnown |= moving;
            if (!noise) {
                frame = new NavEngine.Frame(fix, moving ? Math.toRadians(fix.bearing) : frame == null ? 0 : frame.heading);
                frameAccuracy = fix.accuracy;
            }
            parked = !moving;
            frameAt = now;
        }
        return held(now) ? frame : null;
    }

    private boolean held(long now) { return frame != null && now - frameAt <= (parked ? PARKED_MS : HOLD_MS); }

    /** Data API turn code to the round screen's. */
    private static int dialTurn(int turn, int meters) {
        switch (turn) {
            case 2: case 4: case 6: case 13: case 15: return 1;
            case 3: case 5: case 7: case 14: case 16: return 2;
            case 8: return 5;
            case 9: return 6;
            case 10: case 11: case 12: case 19: case 20: return 3;
            case RoadPath.ARRIVE: return meters <= 25 ? 4 : 0;
            default: return 0;
        }
    }

    @Override protected void dump(FileDescriptor fd, PrintWriter writer, String[] args) {
        writer.println("running=" + running + " " + diagnostic + " " + bluetooth.diagnostic() + " " + bluetooth.mapDiagnostic() + " " + extras.diagnostic() + " " + watch.diagnostic());
        writer.println("wazeFields=" + waze.fields());
    }

    @Override public void onDestroy() {
        running = false;
        listener = null;
        follow();
        main.removeCallbacksAndMessages(null);
        map.close();
        bluetooth.close();
        super.onDestroy();
    }
}
