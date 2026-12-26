package vn.waydial.app;

import android.location.Location;

/** Positions from GPS and the road line drawn on the round screen. */
final class NavEngine {
    static final long MAX_FIX_AGE = 5000;
    private static final double EARTH_METERS = 6371008.8;

    static class Point {
        final double lat, lon;

        Point(double lat, double lon) {
            if (!Double.isFinite(lat) || !Double.isFinite(lon) || Math.abs(lat) > 90 || Math.abs(lon) > 180) {
                throw new IllegalArgumentException("Invalid coordinates");
            }
            this.lat = lat;
            this.lon = lon;
        }
    }

    static final class Fix extends Point {
        final double accuracy, speed, speedAccuracy, bearing;
        final long time;

        Fix(Location sample) {
            super(sample.getLatitude(), sample.getLongitude());
            accuracy = sample.hasAccuracy() ? sample.getAccuracy() : Double.NaN;
            speed = sample.hasSpeed() ? sample.getSpeed() : Double.NaN;
            speedAccuracy = sample.hasSpeedAccuracy() ? sample.getSpeedAccuracyMetersPerSecond() : Double.NaN;
            bearing = sample.hasBearing() ? sample.getBearing() : Double.NaN;
            time = sample.getElapsedRealtimeNanos() / 1000000;
        }

        boolean fresh(long now) { return now >= time && now - time <= MAX_FIX_AGE; }
        boolean usable(long now) { return fresh(now) && accuracy > 0 && accuracy <= 45; }

        double kmh(long now) {
            if (!fresh(now) || !(accuracy > 0 && accuracy <= 35) || !(speed >= 0 && speed <= 75) ||
                (Double.isFinite(speedAccuracy) && (speedAccuracy < 0 || speedAccuracy > 2.5))) return Double.NaN;
            return speed * 3.6;
        }
    }

    static double distance(Point a, Point b) {
        double phi1 = Math.toRadians(a.lat), phi2 = Math.toRadians(b.lat);
        double dy = Math.sin((phi2 - phi1) / 2), dx = Math.sin(Math.toRadians(b.lon - a.lon) / 2);
        return 2 * EARTH_METERS * Math.asin(Math.sqrt(Math.min(1, dy * dy + Math.cos(phi1) * Math.cos(phi2) * dx * dx)));
    }

    /** The rider's place on the route and the route's heading there, in radians from north. */
    static final class Frame {
        final Point origin;
        final double heading;

        Frame(Point origin, double heading) {
            this.origin = origin;
            this.heading = heading;
        }

        Point ahead(double meters) {
            double degrees = meters / (EARTH_METERS * Math.PI / 180);
            return new Point(origin.lat + degrees * Math.cos(heading),
                origin.lon + degrees * Math.sin(heading) / Math.cos(Math.toRadians(origin.lat)));
        }
    }

    static final class Route {
        final Point[] points;
        final double[] cumulative;
        final double meters;

        Route(double[][] line) {
            points = new Point[line.length];
            cumulative = new double[line.length];
            for (int i = 0; i < line.length; i++) {
                points[i] = new Point(line[i][0], line[i][1]);
                if (i > 0) cumulative[i] = cumulative[i - 1] + distance(points[i - 1], points[i]);
            }
            meters = cumulative[line.length - 1];
        }

        static final int SHAPE_POINTS = 16;

        /** Point at a distance along the route. */
        private Point at(double along) {
            along = Math.max(0, Math.min(meters, along));
            int i = 0;
            while (i < points.length - 2 && cumulative[i + 1] < along) i++;
            double span = cumulative[i + 1] - cumulative[i];
            double t = span < .001 ? 0 : (along - cumulative[i]) / span;
            Point a = points[i], b = points[i + 1];
            return new Point(a.lat + (b.lat - a.lat) * t, a.lon + (b.lon - a.lon) * t);
        }

        Frame frame(double along) {
            Point origin = at(along);
            Point ahead = at(along + 15), behind = at(along - 15);
            Point a = distance(origin, ahead) > 1 ? origin : behind, b = distance(origin, ahead) > 1 ? ahead : origin;
            return new Frame(origin, Math.atan2((b.lon - a.lon) * Math.cos(Math.toRadians(origin.lat)), b.lat - a.lat));
        }

        /**
         * The route around the rider for the round screen's tilted map: up to SHAPE_POINTS
         * (right, forward) pairs in half metres, from 25 m behind to 320 m ahead, turned so the
         * route heading points straight up. Sharp corners survive because points are dropped by
         * smallest triangle area rather than resampled.
         */
        short[] shape(double along, Frame frame) {
            double from = Math.max(0, along - 25), to = Math.min(meters, along + 320);
            if (to - from < 2) return null;
            java.util.ArrayList<Point> list = new java.util.ArrayList<>();
            list.add(at(from));
            for (int i = 0; i < points.length; i++) {
                if (cumulative[i] > from && cumulative[i] < to) list.add(points[i]);
            }
            list.add(at(to));
            Point origin = frame.origin;
            double xScale = EARTH_METERS * Math.cos(Math.toRadians(origin.lat)) * Math.PI / 180;
            double yScale = EARTH_METERS * Math.PI / 180;
            double cos = Math.cos(frame.heading), sin = Math.sin(frame.heading);
            java.util.ArrayList<double[]> local = new java.util.ArrayList<>();
            for (Point p : list) {
                double x = (p.lon - origin.lon) * xScale, y = (p.lat - origin.lat) * yScale;
                local.add(new double[] { x * cos - y * sin, x * sin + y * cos });
            }
            while (local.size() > SHAPE_POINTS) {
                int drop = 1;
                double least = Double.MAX_VALUE;
                for (int i = 1; i < local.size() - 1; i++) {
                    double[] p = local.get(i - 1), q = local.get(i), r = local.get(i + 1);
                    double area = Math.abs((q[0] - p[0]) * (r[1] - p[1]) - (r[0] - p[0]) * (q[1] - p[1]));
                    if (area < least) { least = area; drop = i; }
                }
                local.remove(drop);
            }
            short[] shape = new short[local.size() * 2];
            for (int i = 0; i < local.size(); i++) {
                shape[2 * i] = (short) Math.max(-32000, Math.min(32000, Math.round(local.get(i)[0] * 2)));
                shape[2 * i + 1] = (short) Math.max(-32000, Math.min(32000, Math.round(local.get(i)[1] * 2)));
            }
            return shape;
        }
    }
}
