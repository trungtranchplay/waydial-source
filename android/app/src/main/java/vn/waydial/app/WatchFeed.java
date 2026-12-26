package vn.waydial.app;

import android.os.Bundle;
import android.os.Parcelable;
import android.os.SystemClock;
import java.util.ArrayList;
import java.util.List;

/** Turns Waze Mod's snapshots into lines for a watch and hands them to its link, once there is one. */
final class WatchFeed {
    interface Link { void send(String line); }
    /** Link to a watch; null, as none is connected yet. */
    Link link;
    private final WatchLine pace = new WatchLine();
    private int made;

    void read(Bundle snapshot, long at, int vehicle) {
        long now = SystemClock.elapsedRealtime();
        if (now - at > 3000) return;
        List<WatchLine.Alert> alerts = new ArrayList<>();
        Parcelable[] items = snapshot.getParcelableArray("alerts");
        if (items != null) for (Parcelable item : items) {
            if (!(item instanceof Bundle)) continue;
            Bundle alert = (Bundle) item;
            alerts.add(new WatchLine.Alert(alert.getInt("type"), alert.getInt("distance_m", -1), alert.getInt("value")));
        }
        boolean guided = snapshot.getBoolean("navigating");
        String line = pace.due(WatchLine.of(snapshot.getInt("speed"), snapshot.getInt("speed_limit"),
            snapshot.getBoolean("overspeed"), guided ? snapshot.getInt("turn") : 0,
            snapshot.getInt("turn_distance_m", -1), snapshot.getString("next_street"), alerts, vehicle), now);
        if (line == null) return;
        made++;
        if (link != null) link.send(line);
    }

    /** Counts only: a line holds the rider's street and speed. */
    String diagnostic() { return "watchLines=" + made + " watchLink=" + (link != null); }
}
