package vn.waydial.app;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import javax.net.ssl.HttpsURLConnection;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Prepares map patches around the rider from OpenFreeMap vector tiles (OpenStreetMap data).
 * update() runs on the main thread; downloads and drawing run on one worker.
 */
final class MapSource {
    private static final String TILE_INDEX = "https://tiles.openfreemap.org/planet";
    private static final double MOVE_METERS = 80;
    private static final long RETRY_MS = 15000;
    private static final int TILES_IN_MEMORY = 6, TILES_ON_DISK = 48, MAX_TILE_BYTES = 4 * 1024 * 1024;

    private final File folder;
    private final Consumer<MapPatch> ready;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    /** Worker only. */
    private final Map<String, MapTile> tiles = new LinkedHashMap<String, MapTile>(8, .75f, true) {
        @Override protected boolean removeEldestEntry(Map.Entry<String, MapTile> eldest) { return size() > TILES_IN_MEMORY; }
    };
    private String address;

    private NavEngine.Point center;
    private boolean drawing;
    private long failedAt = -RETRY_MS;
    private int nextId = (int) (System.nanoTime() & 255);

    MapSource(Context context, Consumer<MapPatch> ready) {
        folder = new File(context.getCacheDir(), "map14");
        this.ready = ready;
    }

    void update(NavEngine.Frame frame) {
        long now = SystemClock.elapsedRealtime();
        if (drawing || now - failedAt < RETRY_MS) return;
        NavEngine.Point wanted = frame.ahead(MapPatch.LEAD_METERS);
        if (center != null && NavEngine.distance(center, wanted) < MOVE_METERS) return;
        drawing = true;
        int id = nextId++;
        worker.submit(() -> {
            MapPatch patch = null;
            try { patch = MapPatch.draw(id, wanted, this::tile); }
            catch (IOException | JSONException | RuntimeException error) { Log.w("WayDialMap", "No map patch", error); }
            MapPatch result = patch;
            main.post(() -> {
                drawing = false;
                if (result == null) {
                    failedAt = SystemClock.elapsedRealtime();
                    return;
                }
                center = wanted;
                ready.accept(result);
            });
        });
    }

    void close() { worker.shutdownNow(); }

    private MapTile tile(int x, int y) throws IOException, JSONException {
        String name = x + "_" + y + ".pbf";
        MapTile tile = tiles.get(name);
        if (tile != null) return tile;
        File file = new File(folder, name);
        if (file.isFile()) {
            try {
                tile = new MapTile(Files.readAllBytes(file.toPath()));
                file.setLastModified(System.currentTimeMillis());
            } catch (IOException broken) { file.delete(); }
        }
        if (tile == null) {
            if (address == null) address = new JSONObject(new String(download(TILE_INDEX), "UTF-8")).getJSONArray("tiles").getString(0);
            byte[] data = download(address.replace("{z}", String.valueOf(MapPatch.ZOOM))
                .replace("{x}", String.valueOf(x)).replace("{y}", String.valueOf(y)));
            tile = new MapTile(data);
            store(file, data);
        }
        tiles.put(name, tile);
        return tile;
    }

    private void store(File file, byte[] data) {
        try {
            Files.createDirectories(folder.toPath());
            File part = new File(folder, "part");
            Files.write(part.toPath(), data);
            if (!part.renameTo(file)) part.delete();
            File[] files = folder.listFiles();
            if (files == null || files.length <= TILES_ON_DISK) return;
            Arrays.sort(files, Comparator.comparingLong(File::lastModified));
            for (int i = 0; i < files.length - TILES_ON_DISK; i++) files[i].delete();
        } catch (IOException full) { Log.w("WayDialMap", "Map tile not cached", full); }
    }

    private static byte[] download(String address) throws IOException {
        URL url = new URL(address);
        if (!"https".equals(url.getProtocol())) throw new IOException("Map source is not HTTPS");
        HttpsURLConnection connection = (HttpsURLConnection) url.openConnection();
        connection.setConnectTimeout(8000);
        connection.setReadTimeout(12000);
        connection.setInstanceFollowRedirects(false);
        connection.setRequestProperty("User-Agent", "WayDial/0.4 (vn.waydial.app; personal beta)");
        try {
            if (connection.getResponseCode() != 200) throw new IOException("Map server said " + connection.getResponseCode());
            try (InputStream stream = connection.getInputStream(); ByteArrayOutputStream body = new ByteArrayOutputStream()) {
                byte[] block = new byte[16384];
                for (int size; (size = stream.read(block)) != -1;) {
                    if (body.size() + size > MAX_TILE_BYTES) throw new IOException("Map tile too large");
                    body.write(block, 0, size);
                }
                return body.toByteArray();
            }
        } finally { connection.disconnect(); }
    }
}
