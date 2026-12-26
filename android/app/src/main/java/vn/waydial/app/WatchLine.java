package vn.waydial.app;

import java.util.ArrayList;
import java.util.List;

/**
 * What a watch shows, as the one short line described in watch/shared/feed.js:
 * speed|limit|over|turn|turn metres|sign|sign metres|second sign|second metres|street
 * Free of Android so it can be tested on the computer.
 */
final class WatchLine {
    static final class Alert {
        final int type, meters, value;
        /** meters is below 0 when Waze Mod did not say. */
        Alert(int type, int meters, int value) { this.type = type; this.meters = meters; this.value = value; }
    }

    /** The watch hides what is older than 5 s. A parked ride is read every 1.7 s, and each reading is sent, so one may get lost. */
    private static final long REPEAT_MS = 1500, GAP_MS = 250;
    private static final int STREET = 40;
    private String sent = "";
    private long sentAt = Long.MIN_VALUE / 2;

    /** The line itself when it is time to send it, otherwise null. */
    String due(String line, long now) {
        long since = now - sentAt;
        if (since < GAP_MS || line.equals(sent) && since < REPEAT_MS) return null;
        sent = line;
        sentAt = now;
        return line;
    }

    /** vehicle: 0 motorcycle, 1 car, 2 taxi. turnMeters is below 0 when unknown. */
    static String of(int speed, int limit, boolean overspeed, int turn, int turnMeters, String street,
            List<Alert> alerts, int vehicle) {
        speed = Math.max(0, Math.min(999, speed));
        limit = Math.max(0, limit);
        int arrow = turnMeters < 0 || turnMeters > 900000 ? 0 : turn(turn, turnMeters);
        Alert main = null, small = null;
        List<Alert> shown = new ArrayList<>();
        for (Alert alert : alerts) if (!sign(alert, vehicle).isEmpty()) shown.add(alert);
        for (Alert alert : shown) if (large(alert) && (main == null || distance(alert) < distance(main))) main = alert;
        for (Alert alert : shown) {
            if (alert == main) continue;
            if (small == null || large(alert) && !large(small)
                    || large(alert) == large(small) && distance(alert) < distance(small)) small = alert;
        }
        return speed + "|" + limit + "|" + (overspeed && limit > 0 && speed > limit ? 1 : 0)
            + "|" + arrow + "|" + (arrow == 0 ? 0 : rounded(turnMeters))
            + "|" + part(main, vehicle) + "|" + part(small, vehicle)
            + "|" + (arrow == 0 ? "" : clean(street));
    }

    private static String part(Alert alert, int vehicle) {
        return alert == null ? "|" : sign(alert, vehicle) + "|" + rounded(Math.max(0, alert.meters));
    }

    private static int distance(Alert alert) { return alert.meters < 0 ? Integer.MAX_VALUE : alert.meters; }

    /** Steps of 10 m, then 100 m: a finer distance is already wrong when it reaches the wrist. */
    static int rounded(int meters) {
        int step = meters < 1000 ? 10 : 100;
        return (int) ((meters + step / 2L) / step * step);
    }

    private static String clean(String street) {
        if (street == null) return "";
        String text = street.replaceAll("[|\\p{Cntrl}]+", " ").trim();
        return text.length() <= STREET ? text : text.substring(0, text.offsetByCodePoints(0, text.codePointCount(0, STREET))).trim();
    }

    /** Data API turn codes to the watch's arrows, as firmware/src/hlp.rs does for the round screen. */
    private static int turn(int code, int meters) {
        switch (code) {
            case 1: return 1;
            case 2: case 4: case 6: case 13: case 15: return 2;
            case 3: case 5: case 7: case 14: case 16: return 3;
            case 8: return 4;
            case 9: return 5;
            case 10: case 11: case 12: case 19: case 20: return 6;
            // "Arrival" is the next instruction all along the last road, not only at the end.
            case 17: return meters > 25 ? 1 : 7;
            default: return 0;
        }
    }

    /** Cameras, new limits and prohibitions come first, as on the round screen. */
    private static boolean large(Alert alert) {
        switch (alert.type) {
            case 2: case 3: case 40: case 42: case 43: case 44: case 45: case 46:
            case 7: case 8: case 9: case 26: case 27: case 28: case 29: case 30: case 31: case 38: case 39:
            case 65: case 66: case 67: case 68: case 69: case 70: case 71: case 72: case 73: case 74: return true;
            default: return false;
        }
    }

    /** Limits the watch has a picture of; any other would leave an empty place. */
    private static boolean pictured(int limit) { return limit == 5 || limit >= 10 && limit <= 120 && limit % 10 == 0; }

    /** The sign numbers of firmware/src/views.rs, or empty for what this rider need not see. */
    private static String sign(Alert alert, int vehicle) {
        boolean motorcycle = vehicle == 0;
        switch (alert.type) {
            case 2: case 3: case 40: case 42: case 43: case 44: case 45: case 46: return "6";
            case 7: case 38: return "21";
            case 8: return pictured(alert.value) ? "L" + alert.value : "";
            case 9: return "8";
            case 11: return "10";
            case 14: return "11";
            case 26: return motorcycle ? "" : "14";
            case 27: return motorcycle ? "15" : "";
            case 28: return "4";
            case 29: return "5";
            case 30: return "7";
            case 31: return "9";
            case 39: return "22";
            case 56: return "12";
            case 65: return "20";
            case 66: return "16";
            case 67: return "19";
            case 68: return "18";
            case 69: return motorcycle ? "" : "16";
            case 70: return motorcycle ? "" : "17";
            case 71: return "17";
            case 72: return motorcycle ? "" : "4";
            case 73: return motorcycle ? "" : "5";
            case 74: return motorcycle ? "" : "7";
            case 75: return "13";
            case 80: case 81: return "1";
            // Jams, services, exits, the ends of zones, lane and direction signs, fake cameras: not a danger,
            // and there is no picture that says so.
            case 6: case 10: case 12: case 19: case 20: case 21: case 22: case 23: case 24: case 25:
            case 32: case 33: case 34: case 35: case 36: case 37: case 41: case 64: return "";
            default: return alert.type > 0 ? "0" : "";
        }
    }
}
