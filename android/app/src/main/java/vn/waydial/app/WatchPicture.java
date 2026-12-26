package vn.waydial.app;

import android.content.ContentResolver;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.net.Uri;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.zip.Deflater;
import java.util.zip.DeflaterOutputStream;

/** Turns any picture into the round screen's 240 x 240 RGB565 pixels. */
final class WatchPicture {
    private static final int SIZE = 240;

    static Bitmap square(ContentResolver files, Uri chosen) throws IOException {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        try (InputStream input = files.openInputStream(chosen)) { BitmapFactory.decodeStream(input, null, options); }
        int least = Math.min(options.outWidth, options.outHeight);
        if (least <= 0) throw new IOException("Not a picture");
        options.inJustDecodeBounds = false;
        options.inSampleSize = Integer.highestOneBit(Math.max(1, least / (SIZE * 2)));
        Bitmap whole;
        try (InputStream input = files.openInputStream(chosen)) { whole = BitmapFactory.decodeStream(input, null, options); }
        if (whole == null) throw new IOException("Not a picture");
        int turn = 0;
        try (InputStream input = files.openInputStream(chosen)) {
            switch (new android.media.ExifInterface(input).getAttributeInt(android.media.ExifInterface.TAG_ORIENTATION, 1)) {
                case 3: turn = 180; break;
                case 6: turn = 90; break;
                case 8: turn = 270; break;
                default: break;
            }
        } catch (IOException none) { /* Not every kind of picture says which way is up. */ }
        float scale = (float) SIZE / Math.min(whole.getWidth(), whole.getHeight());
        Matrix place = new Matrix();
        place.postTranslate(-whole.getWidth() / 2f, -whole.getHeight() / 2f);
        place.postRotate(turn);
        place.postScale(scale, scale);
        place.postTranslate(SIZE / 2f, SIZE / 2f);
        Bitmap small = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(small);
        canvas.drawColor(0xff000000);
        canvas.drawBitmap(whole, place, new Paint(Paint.FILTER_BITMAP_FLAG | Paint.ANTI_ALIAS_FLAG));
        return small;
    }

    static byte[] pack(Bitmap picture) throws IOException {
        int[] colors = new int[SIZE * SIZE];
        picture.getPixels(colors, 0, SIZE, 0, 0, SIZE, SIZE);
        byte[] pixels = new byte[colors.length * 2];
        for (int y = 0, i = 0; y < SIZE; y++) for (int x = 0; x < SIZE; x++, i++) {
            int dx = 2 * x + 1 - SIZE, dy = 2 * y + 1 - SIZE;
            // The corners are behind the round edge.
            int color = dx * dx + dy * dy > 242 * 242 ? 0 : colors[i];
            int value = (color >> 8 & 0xf800) | (color >> 5 & 0x07e0) | (color >> 3 & 0x001f);
            pixels[2 * i] = (byte) value;
            pixels[2 * i + 1] = (byte) (value >> 8);
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        Deflater best = new Deflater(9);
        try (DeflaterOutputStream packed = new DeflaterOutputStream(out, best)) { packed.write(pixels); }
        finally { best.end(); }
        return out.toByteArray();
    }

    private WatchPicture() {}
}
