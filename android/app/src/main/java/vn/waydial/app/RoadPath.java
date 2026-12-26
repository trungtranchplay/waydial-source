package vn.waydial.app;

import java.util.ArrayList;
import java.util.List;

/**
 * Rebuilds the next stretch of a Waze route. Waze shares only the next turn and its distance, so
 * this follows the offline roads from the rider for that distance and takes the branch that turns
 * the same way. Returns nothing rather than a guess when the roads do not fit the instruction.
 */
final class RoadPath {
    /** Turn codes of the Waze Mod Data API. */
    static final int STRAIGHT = 1, LEFT = 2, RIGHT = 3, UTURN = 8, ARRIVE = 17;
    private static final double REACH = 320, AFTER_TURN = 150, BEHIND = 25, NEAR_ROAD = 30, FAR_ROAD = 60;
    private static final double KNOWN_HEADING = Math.toRadians(50), SAME_ROAD = Math.toRadians(25);

    static final class Path {
        final double[][] points;
        /** Metres from the first point to the rider. */
        final double along;
        final double heading;
        private final int group;
        private final boolean forward;
        private double cost;

        Path(double[][] points, double along, double heading, int group, boolean forward, double cost) {
            this.points = points;
            this.along = along;
            this.heading = heading;
            this.group = group;
            this.forward = forward;
            this.cost = cost;
        }
    }

    private final OfflineRoad road;
    private Path last;
    private double xScale, yScale;

    RoadPath(OfflineRoad road) { this.road = road; }

    void reset() { last = null; }

    /** heading is in radians from north, or NaN while it is not known. */
    Path find(double lat, double lon, double heading, int turn, double meters) {
        return find(lat, lon, heading, turn, meters, 0);
    }

    /** Looks farther for the road when the position itself is less accurate. */
    Path find(double lat, double lon, double heading, int turn, double meters, double accuracy) {
        double reach = Math.max(NEAR_ROAD, Math.min(FAR_ROAD, accuracy));
        yScale = 111195;
        xScale = yScale * Math.cos(Math.toRadians(lat));
        ArrayList<Path> found = new ArrayList<>();
        for (int s : road.near(lat, lon)) {
            double x0 = (road.lon(s) - lon) * xScale, y0 = (road.lat(s) - lat) * yScale;
            double dx = (road.lon(s + 1) - road.lon(s)) * xScale, dy = (road.lat(s + 1) - road.lat(s)) * yScale;
            double length = dx * dx + dy * dy;
            if (length < .01) continue;
            double t = Math.max(0, Math.min(1, -(x0 * dx + y0 * dy) / length));
            double gap = Math.hypot(x0 + dx * t, y0 + dy * t);
            if (gap > reach) continue;
            for (int step = 1; step >= -1; step -= 2) {
                if (!road.open(s, step > 0)) continue;
                double way = step > 0 ? Math.atan2(dx, dy) : Math.atan2(-dx, -dy);
                double off = Double.isNaN(heading) ? 0 : Math.abs(turnBetween(heading, way));
                if (off > KNOWN_HEADING) continue;
                double[] at = { road.lat(s) + (road.lat(s + 1) - road.lat(s)) * t, road.lon(s) + (road.lon(s + 1) - road.lon(s)) * t };
                Path path = follow(at, s, step, way, turn, meters);
                if (path == null) continue;
                path.cost += gap + Math.toDegrees(off) * .3;
                if (continues(path)) path.cost -= 12;
                found.add(path);
            }
        }
        Path best = null;
        for (Path path : found) if (best == null || path.cost < best.cost) best = path;
        if (best != null && Double.isNaN(heading) && !continues(best)) {
            // Standing still, only the junction ahead tells the direction. Two ways that fit are no answer.
            for (Path path : found) {
                if (path.cost < best.cost + 15 && Math.abs(turnBetween(path.heading, best.heading)) > Math.toRadians(30)) best = null;
                if (best == null) break;
            }
        }
        // One miss does not forget the road, or a parked rider would lose the direction again.
        if (best != null) last = best;
        return best;
    }

    private boolean continues(Path path) {
        return last != null && last.forward == path.forward && last.group == path.group;
    }

    private Path follow(double[] at, int segment, int step, double way, int turn, double meters) {
        ArrayList<double[]> points = new ArrayList<>();
        int group = road.group(segment);
        boolean forward = step > 0;
        // A little of the road already ridden.
        double behind = 0;
        double[] from = at;
        for (int v = step > 0 ? segment : segment + 1; behind < BEHIND && road.inGroup(v, group); v -= step) {
            double[] p = { road.lat(v), road.lon(v) };
            behind += distance(from, p);
            points.add(0, p);
            from = p;
        }
        points.add(at);

        double left = low(turn), right = high(turn), ideal = (left + right) / 2;
        boolean branches = left != right;
        double slack = Math.min(60, Math.max(30, meters * .15));
        double stop = turn == STRAIGHT ? REACH : Math.min(REACH, branches ? meters + slack : meters);
        double done = 0, bestCost = Double.MAX_VALUE;
        int[] bestEdge = null;
        int bestSize = 0;
        int v = step > 0 ? segment + 1 : segment;
        while (true) {
            double[] node = { road.lat(v), road.lon(v) };
            double leg = distance(points.get(points.size() - 1), node);
            if (!branches && done + leg >= stop) {
                points.add(between(points.get(points.size() - 1), node, (stop - done) / Math.max(leg, .001)));
                done = stop;
                break;
            }
            done += leg;
            points.add(node);
            if (done > stop || points.size() > 400) break;
            double in = entering(points);
            List<int[]> edges = road.leaving(v, step);
            if (branches && done >= meters - slack && meters <= REACH) {
                for (int[] edge : edges) {
                    double angle = Math.toDegrees(turnBetween(in, departing(edge[0], edge[1])));
                    if (angle < left || angle > right) continue;
                    double cost = Math.abs(done - meters) * .5 + Math.abs(angle - ideal) * .3;
                    if (cost < bestCost) {
                        bestCost = cost;
                        bestEdge = edge;
                        bestSize = points.size();
                    }
                }
            }
            int[] next = straightest(edges, in, road.group(v));
            if (next == null) break;
            v = next[0] + next[1];
            step = next[1];
        }
        double cost = 0;
        if (branches && meters <= REACH) {
            if (bestEdge == null) return null;
            cost = bestCost;
            while (points.size() > bestSize) points.remove(points.size() - 1);
            extend(points, bestEdge);
        } else if (done < Math.min(stop, meters) - slack) return null;
        return new Path(points.toArray(new double[0][]), behind, way, group, forward, cost);
    }

    private void extend(ArrayList<double[]> points, int[] edge) {
        double done = 0;
        while (edge != null && done < AFTER_TURN && points.size() < 400) {
            int v = edge[0] + edge[1];
            double[] node = { road.lat(v), road.lon(v) }, prior = points.get(points.size() - 1);
            double leg = distance(prior, node);
            if (done + leg > AFTER_TURN) node = between(prior, node, (AFTER_TURN - done) / leg);
            points.add(node);
            done += leg;
            edge = straightest(road.leaving(v, edge[1]), entering(points), road.group(v));
        }
    }

    /** The branch a driver without an instruction would keep to. */
    private int[] straightest(List<int[]> edges, double in, int group) {
        int[] best = null;
        double least = Math.toRadians(60);
        for (int[] edge : edges) {
            double off = Math.abs(turnBetween(in, departing(edge[0], edge[1])));
            if (road.group(edge[0]) == group) off -= SAME_ROAD;
            if (off < least) {
                least = off;
                best = edge;
            }
        }
        return best;
    }

    /** Direction over the last 15 m, so a short kink at a junction does not count as the turn. */
    private double entering(List<double[]> points) {
        double[] end = points.get(points.size() - 1), start = end;
        for (int i = points.size() - 2; i >= 0 && distance(start, end) < 15; i--) start = points.get(i);
        return bearing(start, end);
    }

    /** Direction over the first 25 m of a branch, past the rounding of its corner. */
    private double departing(int v, int step) {
        double[] start = { road.lat(v), road.lon(v) }, end = start;
        int group = road.group(v);
        for (int i = v + step; road.inGroup(i, group); i += step) {
            end = new double[] { road.lat(i), road.lon(i) };
            if (distance(start, end) >= 25) break;
        }
        return bearing(start, end);
    }

    private double bearing(double[] a, double[] b) {
        return Math.atan2((b[1] - a[1]) * xScale, (b[0] - a[0]) * yScale);
    }

    private double distance(double[] a, double[] b) {
        return Math.hypot((b[1] - a[1]) * xScale, (b[0] - a[0]) * yScale);
    }

    private static double[] between(double[] a, double[] b, double t) {
        return new double[] { a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t };
    }

    /** Clockwise turn from one direction to another, -180 to 180 degrees in radians. */
    private static double turnBetween(double from, double to) { return Math.IEEEremainder(to - from, 2 * Math.PI); }

    /** Accepted turn angles in degrees; equal limits mean the line ends at the instruction. */
    private static double low(int turn) {
        switch (turn) {
            case 2: return -150;
            case 4: case 13: case 15: return -80;
            case 6: return -170;
            case 3: return 30;
            case 5: case 14: case 16: return 8;
            case 7: return 90;
            default: return 0;
        }
    }

    private static double high(int turn) {
        switch (turn) {
            case 2: return -30;
            case 4: case 13: case 15: return -8;
            case 6: return -90;
            case 3: return 150;
            case 5: case 14: case 16: return 80;
            case 7: return 170;
            default: return 0;
        }
    }
}
