package vn.waydial.app;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.Paint;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.zip.Deflater;
import java.util.zip.DeflaterOutputStream;
import org.json.JSONException;

/**
 * A square of the map seen from above, north up, for the round screen. The ESP32 keeps it, tilts
 * it and scrolls it under the rider, so a new one is needed only every hundred metres or so.
 */
final class MapPatch {
    static final int SIZE = 448;
    static final double METERS_PER_PIXEL = 1;
    static final int ZOOM = 14;
    /** The view reaches further ahead than behind, so the patch is centred ahead of the rider. */
    static final double LEAD_METERS = 90;
    /** One grid cell is about 36 m. */
    private static final int GRID_PER_TILE = 64;
    private static final double EQUATOR_METERS = 40075016.686;

    interface Tiles { MapTile get(int x, int y) throws IOException, JSONException; }

    final int id;
    final NavEngine.Point center;
    /** zlib of SIZE × SIZE four-bit pixels, high nibble first. */
    final byte[] data;

    private MapPatch(int id, NavEngine.Point center, byte[] data) {
        this.id = id & 255;
        this.center = center;
        this.data = data;
    }

    static double tileX(double lon) { return (lon + 180) / 360 * (1 << ZOOM); }

    static double tileY(double lat) {
        double r = Math.toRadians(lat);
        return (1 - Math.log(Math.tan(r) + 1 / Math.cos(r)) / Math.PI) / 2 * (1 << ZOOM);
    }

    private static double pixelsPerTile(double lat) {
        return EQUATOR_METERS / (1 << ZOOM) * Math.cos(Math.toRadians(lat)) / METERS_PER_PIXEL;
    }

    static MapPatch draw(int id, NavEngine.Point center, Tiles tiles) throws IOException, JSONException {
        double scale = pixelsPerTile(center.lat);
        double left = tileX(center.lon) - SIZE / 2.0 / scale, top = tileY(center.lat) - SIZE / 2.0 / scale;
        double span = SIZE / scale;
        Bitmap bitmap = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888);
        try {
            bitmap.eraseColor(Color.BLACK);
            Canvas canvas = new Canvas(bitmap);
            Paint paint = new Paint();
            // Pixels are kinds, not colours, so edges must not be blended here.
            paint.setAntiAlias(false);
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setStrokeJoin(Paint.Join.ROUND);
            drawGrid(canvas, paint, left, top, span, scale);
            for (int kind : MapTile.ORDER) {
                paint.setColor(Color.rgb(kind, 0, 0));
                for (int x = (int) Math.floor(left); x <= (int) Math.floor(left + span); x++) {
                    for (int y = (int) Math.floor(top); y <= (int) Math.floor(top + span); y++) {
                        Matrix place = new Matrix();
                        place.setScale((float) scale, (float) scale);
                        place.postTranslate((float) ((x - left) * scale), (float) ((y - top) * scale));
                        tiles.get(x, y).draw(canvas, paint, place, (float) (1 / METERS_PER_PIXEL), kind);
                    }
                }
            }
            int[] pixels = new int[SIZE * SIZE];
            bitmap.getPixels(pixels, 0, SIZE, 0, 0, SIZE, SIZE);
            byte[] packed = new byte[pixels.length / 2];
            for (int i = 0; i < packed.length; i++) {
                packed[i] = (byte) (Color.red(pixels[2 * i]) << 4 | Color.red(pixels[2 * i + 1]));
            }
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            Deflater deflater = new Deflater(Deflater.BEST_COMPRESSION);
            try (DeflaterOutputStream stream = new DeflaterOutputStream(bytes, deflater)) { stream.write(packed); }
            finally { deflater.end(); }
            return new MapPatch(id, center, bytes.toByteArray());
        } finally { bitmap.recycle(); }
    }

    /** Faint lines fixed to the ground, so land without any map data still visibly moves past. */
    private static void drawGrid(Canvas canvas, Paint paint, double left, double top, double span, double scale) {
        paint.setColor(Color.rgb(MapTile.GRID, 0, 0));
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(2);
        for (int i = 0; i <= span * GRID_PER_TILE; i++) {
            float x = (float) ((Math.ceil(left * GRID_PER_TILE) + i - left * GRID_PER_TILE) / GRID_PER_TILE * scale);
            float y = (float) ((Math.ceil(top * GRID_PER_TILE) + i - top * GRID_PER_TILE) / GRID_PER_TILE * scale);
            canvas.drawLine(x, 0, x, SIZE, paint);
            canvas.drawLine(0, y, SIZE, y, paint);
        }
    }

    /** Where the rider is on this patch: id, x and y in 1/64 pixel, heading in 1/65536 turn. */
    byte[] pose(NavEngine.Frame frame) {
        double scale = pixelsPerTile(center.lat);
        double x = SIZE / 2.0 + (tileX(frame.origin.lon) - tileX(center.lon)) * scale;
        double y = SIZE / 2.0 + (tileY(frame.origin.lat) - tileY(center.lat)) * scale;
        if (!(x >= 0 && x <= SIZE && y >= 0 && y <= SIZE)) return null;
        return ByteBuffer.allocate(7).order(ByteOrder.LITTLE_ENDIAN).put((byte) id)
            .putShort((short) Math.round(x * 64)).putShort((short) Math.round(y * 64))
            .putShort((short) Math.round(frame.heading / (2 * Math.PI) * 65536)).array();
    }
}
