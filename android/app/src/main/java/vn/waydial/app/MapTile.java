package vn.waydial.app;

import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** One OpenMapTiles vector tile, reduced to the shapes the round screen can show. No labels. */
final class MapTile {
    /** Pixel values of a map patch; the firmware holds the matching colours. */
    static final int LAND = 0, GREEN = 1, WATER = 2, BUILDING = 3, PATH = 4, MINOR = 5, MIDDLE = 6, MAJOR = 7,
        ROAD_EDGE = 8, BUILDING_EDGE = 9, BUILT_UP = 10, GRID = 11;
    /** Bottom to top. Edges come before every road, so roads that meet run into each other. */
    static final int[] ORDER = {BUILT_UP, GREEN, WATER, BUILDING, BUILDING_EDGE, ROAD_EDGE, PATH, MINOR, MIDDLE, MAJOR};
    private static final float EDGE_PIXELS = 1.5f;

    private static final int LINE = 2, POLYGON = 3;

    private static final class Shape {
        final int kind;
        /** Line width in metres, 0 for a filled area. */
        final float width;
        final Path path;
        final RectF bounds = new RectF();

        Shape(int kind, float width, Path path) {
            this.kind = kind;
            this.width = width;
            this.path = path;
            path.computeBounds(bounds, true);
        }
    }

    private final List<Shape> shapes = new ArrayList<>();

    MapTile(byte[] data) throws IOException {
        try {
            Reader tile = new Reader(data, 0, data.length);
            while (tile.next()) {
                if (tile.field == 3 && tile.wire == 2) layer(tile.message());
                else tile.skip();
            }
        } catch (IndexOutOfBoundsException broken) {
            throw new IOException("Broken map tile", broken);
        }
        // Areas first, then roads from narrow to wide, so main roads stay unbroken.
        shapes.sort((a, b) -> a.kind != b.kind ? a.kind - b.kind : Float.compare(a.width, b.width));
    }

    /** Draws shapes of one kind; the matrix maps tile units (0..1 across the tile) to pixels. */
    void draw(Canvas canvas, Paint paint, Matrix toPixels, float pixelsPerMeter, int kind) {
        RectF seen = new RectF();
        Path placed = new Path();
        boolean roadEdges = kind == ROAD_EDGE, outline = kind == BUILDING_EDGE;
        for (Shape shape : shapes) {
            if (roadEdges ? shape.kind < PATH || shape.kind > MAJOR : shape.kind != (outline ? BUILDING : kind)) continue;
            toPixels.mapRect(seen, shape.bounds);
            float width = outline ? 1 : shape.width * pixelsPerMeter + (roadEdges ? 2 * EDGE_PIXELS : 0);
            seen.inset(-width - 1, -width - 1);
            if (seen.right < 0 || seen.bottom < 0 || seen.left > canvas.getWidth() || seen.top > canvas.getHeight()) continue;
            shape.path.transform(toPixels, placed);
            paint.setStyle(width > 0 ? Paint.Style.STROKE : Paint.Style.FILL);
            paint.setStrokeWidth(width);
            canvas.drawPath(placed, paint);
        }
    }

    private void layer(Reader layer) throws IOException {
        String name = "";
        int extent = 4096;
        List<String> keys = new ArrayList<>(), values = new ArrayList<>();
        List<Reader> features = new ArrayList<>();
        while (layer.next()) {
            if (layer.field == 1 && layer.wire == 2) name = layer.text();
            else if (layer.field == 2 && layer.wire == 2) features.add(layer.message());
            else if (layer.field == 3 && layer.wire == 2) keys.add(layer.text());
            else if (layer.field == 4 && layer.wire == 2) {
                String text = "";
                Reader value = layer.message();
                while (value.next()) {
                    if (value.field == 1 && value.wire == 2) text = value.text();
                    else value.skip();
                }
                values.add(text);
            } else if (layer.field == 5 && layer.wire == 0) extent = (int) layer.varint();
            else layer.skip();
        }
        if (extent <= 0) throw new IOException("Broken map tile");
        for (Reader feature : features) feature(name, extent, keys, values, feature);
    }

    private void feature(String layer, int extent, List<String> keys, List<String> values, Reader feature) throws IOException {
        int type = 0;
        String kindName = "";
        Reader geometry = null;
        while (feature.next()) {
            if (feature.field == 2 && feature.wire == 2) {
                Reader tags = feature.message();
                while (tags.more()) {
                    int key = (int) tags.varint(), value = (int) tags.varint();
                    if ("class".equals(keys.get(key))) kindName = values.get(value);
                }
            } else if (feature.field == 3 && feature.wire == 0) type = (int) feature.varint();
            else if (feature.field == 4 && feature.wire == 2) geometry = feature.message();
            else feature.skip();
        }
        if (geometry == null) return;
        int kind = LAND;
        float width = 0;
        switch (layer) {
            case "landuse":
                switch (kindName) {
                    case "residential": case "commercial": case "industrial": case "retail": case "school":
                    case "university": case "hospital": kind = BUILT_UP; break;
                    default: break;
                }
                break;
            case "park": kind = GREEN; break;
            case "landcover": if ("grass".equals(kindName) || "wood".equals(kindName)) kind = GREEN; break;
            case "water": kind = WATER; break;
            case "waterway": kind = WATER; width = "river".equals(kindName) || "canal".equals(kindName) ? 10 : 4; break;
            case "building": kind = BUILDING; break;
            case "transportation":
                switch (kindName) {
                    case "motorway": case "trunk": kind = MAJOR; width = 15; break;
                    case "primary": kind = MAJOR; width = 13; break;
                    case "secondary": kind = MIDDLE; width = 11; break;
                    case "tertiary": kind = MIDDLE; width = 9; break;
                    case "minor": case "busway": kind = MINOR; width = 7; break;
                    case "service": case "track": case "path": kind = PATH; width = 4; break;
                    default: break;
                }
                break;
            default: break;
        }
        if (kind == LAND || type != (width > 0 ? LINE : POLYGON)) return;
        shapes.add(new Shape(kind, width, path(geometry, extent)));
    }

    private static Path path(Reader geometry, float extent) throws IOException {
        Path path = new Path();
        path.setFillType(Path.FillType.EVEN_ODD);
        int x = 0, y = 0;
        while (geometry.more()) {
            int command = (int) geometry.varint(), count = command >>> 3;
            switch (command & 7) {
                case 1: case 2:
                    for (int i = 0; i < count; i++) {
                        x += geometry.signed();
                        y += geometry.signed();
                        if ((command & 7) == 1) path.moveTo(x / extent, y / extent);
                        else path.lineTo(x / extent, y / extent);
                    }
                    break;
                case 7: path.close(); break;
                default: throw new IOException("Broken map geometry");
            }
        }
        return path;
    }

    /** Just enough protobuf to walk a vector tile. */
    private static final class Reader {
        private final byte[] data;
        private final int end;
        private int at;
        int field, wire;

        Reader(byte[] data, int from, int end) {
            if (from < 0 || end < from || end > data.length) throw new IndexOutOfBoundsException();
            this.data = data;
            this.at = from;
            this.end = end;
        }

        boolean more() { return at < end; }

        boolean next() {
            if (at >= end) return false;
            int tag = (int) varint();
            field = tag >>> 3;
            wire = tag & 7;
            return true;
        }

        long varint() {
            long value = 0;
            for (int shift = 0; shift < 64; shift += 7) {
                if (at >= end) throw new IndexOutOfBoundsException();
                byte next = data[at++];
                value |= (long) (next & 127) << shift;
                if (next >= 0) return value;
            }
            throw new IndexOutOfBoundsException();
        }

        int signed() {
            int value = (int) varint();
            return (value >>> 1) ^ -(value & 1);
        }

        Reader message() {
            long size = varint();
            if (size < 0 || size > end - at) throw new IndexOutOfBoundsException();
            Reader inner = new Reader(data, at, at + (int) size);
            at += (int) size;
            return inner;
        }

        String text() {
            Reader inner = message();
            return new String(data, inner.at, inner.end - inner.at, StandardCharsets.UTF_8);
        }

        void skip() {
            if (wire == 0) varint();
            else if (wire == 1) at += 8;
            else if (wire == 2) message();
            else if (wire == 5) at += 4;
            else throw new IndexOutOfBoundsException();
        }
    }
}
