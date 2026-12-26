package vn.waydial.app;

import android.content.Context;
import android.location.Location;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.URL;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.text.Normalizer;
import java.util.Arrays;
import java.util.Locale;
import java.util.TimeZone;
import javax.net.ssl.HttpsURLConnection;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** The time, the weather and the music for the screen's views of the same names. */
final class Extras {
    private static final long CLOCK_MS = 600000, WEATHER_MS = 1800000, RETRY_MS = 120000, STALE_MS = 7200000;
    private static final int SUN = 0, PARTLY = 1, CLOUD = 2, RAIN = 3, STORM = 4, FOG = 5, NIGHT = 6;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final WayDialBle screen;
    final Music music;
    private boolean connected, asking;
    private long clockAt;
    private int offset;
    private byte[] weather;
    private long weatherAt = -STALE_MS, askAt;

    Extras(Context context, WayDialBle screen) {
        this.screen = screen;
        music = new Music(context, screen::sendExtra);
        screen.onTap(music::tap);
    }

    /** Called about once a second while the screen is connected. */
    void tick(Location place) {
        long now = SystemClock.elapsedRealtime();
        if (!connected && weather != null && now - weatherAt < STALE_MS) screen.sendExtra(weather);
        long clock = System.currentTimeMillis();
        int zone = TimeZone.getDefault().getOffset(clock);
        if (!connected || zone != offset || now - clockAt > CLOCK_MS) {
            offset = zone;
            clockAt = now;
            screen.sendExtra(ByteBuffer.allocate(5).order(ByteOrder.LITTLE_ENDIAN).put((byte) 1)
                .putInt((int) ((clock + zone + 500) / 1000)).array());
        }
        connected = true;
        music.tick();
        if (place != null && !asking && now >= askAt && now - weatherAt > WEATHER_MS) ask(place.getLatitude(), place.getLongitude());
    }

    void stop() {
        if (!connected) return;
        connected = false;
        music.stop();
    }

    private void ask(double lat, double lon) {
        asking = true;
        String place = Places.near(lat, lon);
        new Thread(() -> {
            byte[] answer = null;
            try { answer = pack(new JSONObject(fetch(lat, lon)), place); }
            catch (java.io.IOException | JSONException | RuntimeException error) { Log.w("WayDial", "No weather: " + error); }
            byte[] found = answer;
            main.post(() -> {
                asking = false;
                askAt = SystemClock.elapsedRealtime() + RETRY_MS;
                if (found == null) return;
                weather = found;
                weatherAt = SystemClock.elapsedRealtime();
                if (connected) screen.sendExtra(found);
            });
        }, "WayDialWeather").start();
    }

    /** One decimal, about 11 km: enough for the weather, and no more than it needs to know. */
    static String address(double lat, double lon) {
        return String.format(Locale.ROOT, "https://api.open-meteo.com/v1/forecast?latitude=%.1f&longitude=%.1f"
            + "&current=temperature_2m,weather_code,is_day&hourly=temperature_2m,weather_code,is_day"
            + "&daily=temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=2", lat, lon);
    }

    private static String fetch(double lat, double lon) throws java.io.IOException {
        HttpsURLConnection connection = (HttpsURLConnection) new URL(address(lat, lon)).openConnection();
        try {
            connection.setConnectTimeout(10000);
            connection.setReadTimeout(10000);
            connection.setRequestProperty("User-Agent", "WayDial");
            if (connection.getResponseCode() != 200) throw new java.io.IOException("HTTP " + connection.getResponseCode());
            try (InputStream input = connection.getInputStream()) {
                ByteArrayOutputStream all = new ByteArrayOutputStream();
                byte[] part = new byte[8192];
                for (int size; (size = input.read(part)) > 0 && all.size() < 200000; ) all.write(part, 0, size);
                return all.toString("UTF-8");
            }
        } finally { connection.disconnect(); }
    }

    /** The answer as the screen's weather message, with the hours 3, 6 and 9 from now. */
    static byte[] pack(JSONObject answer, String place) throws JSONException {
        JSONObject now = answer.getJSONObject("current"), hourly = answer.getJSONObject("hourly"), daily = answer.getJSONObject("daily");
        int code = now.getInt("weather_code");
        boolean day = now.getInt("is_day") != 0;
        ByteBuffer out = ByteBuffer.allocate(300).order(ByteOrder.LITTLE_ENDIAN);
        out.put((byte) 2).put((byte) sky(code, day)).put(degrees(now.getDouble("temperature_2m")))
            .put(degrees(daily.getJSONArray("temperature_2m_min").getDouble(0)))
            .put(degrees(daily.getJSONArray("temperature_2m_max").getDouble(0)))
            .put((byte) daily.getJSONArray("precipitation_probability_max").optInt(0));
        JSONArray times = hourly.getJSONArray("time");
        String hour = now.getString("time").substring(0, 13);
        int at = 0;
        while (at < times.length() && !times.getString(at).startsWith(hour)) at++;
        for (int i = at + 3; i <= at + 9; i += 3) {
            out.put(Byte.parseByte(times.getString(i).substring(11, 13)))
                .put((byte) sky(hourly.getJSONArray("weather_code").getInt(i), hourly.getJSONArray("is_day").getInt(i) != 0))
                .put(degrees(hourly.getJSONArray("temperature_2m").getDouble(i)));
        }
        put(out, place);
        put(out, name(code, day));
        return Arrays.copyOf(out.array(), out.position());
    }

    private static byte degrees(double value) { return (byte) Math.max(-99, Math.min(99, Math.round(value))); }

    /** WMO weather codes. */
    private static int sky(int code, boolean day) {
        if (code <= 2) return !day ? NIGHT : code == 0 ? SUN : PARTLY;
        if (code >= 95) return STORM;
        if (code == 45 || code == 48) return FOG;
        return code >= 51 && code <= 67 || code >= 80 && code <= 82 ? RAIN : CLOUD;
    }

    private static String name(int code, boolean day) {
        switch (code) {
            case 0: return day ? "Trời nắng" : "Trời quang";
            case 1: return "Ít mây";
            case 2: return "Có mây";
            case 3: return "Nhiều mây";
            case 45: case 48: return "Sương mù";
            case 51: case 53: case 55: case 56: case 57: return "Mưa phùn";
            case 61: case 66: return "Mưa nhỏ";
            case 63: return "Mưa vừa";
            case 65: case 67: return "Mưa to";
            case 80: return "Mưa rào nhẹ";
            case 81: return "Mưa rào";
            case 82: return "Mưa rào to";
            case 95: return "Mưa dông";
            case 96: case 99: return "Dông, mưa đá";
            default: return code >= 71 && code <= 86 ? "Có tuyết" : "Nhiều mây";
        }
    }

    /** A length byte, then at most 120 bytes of UTF-8 cut between letters. */
    static void put(ByteBuffer out, String text) {
        // The screen's letters are whole, not a letter and a separate accent.
        String whole = Normalizer.normalize(text, Normalizer.Form.NFC).trim();
        int end = whole.length();
        while (whole.substring(0, end).getBytes(StandardCharsets.UTF_8).length > 120) end = whole.offsetByCodePoints(end, -1);
        byte[] bytes = whole.substring(0, end).getBytes(StandardCharsets.UTF_8);
        out.put((byte) bytes.length).put(bytes);
    }

    String diagnostic() {
        return music.diagnostic() + " weather=" + (weather == null ? "none" : (SystemClock.elapsedRealtime() - weatherAt) / 60000 + "min");
    }
}
