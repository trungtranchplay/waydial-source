package vn.waydial.app;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/** Memory mapped OSM grid. */
final class OfflineRoad {
    private static final int CROSSING = 1, BUMP = 2, STRIP = 4;
    // Direction is relative to the order of nodes in the OSM way.
    private static final int SIGNAL_FORWARD = 8, SIGNAL_BACKWARD = 16;
    private static final double METERS = 111195.0 / 1e7;
    private static final double MIN_ALIGNMENT = Math.cos(Math.toRadians(30));
    private static final int PARKING=1<<27, STOPPING=1<<28;
    private final ByteBuffer data;
    private final int cells, refs, vertices;

    OfflineRoad(ByteBuffer source) throws IOException {
        data=source.slice().order(ByteOrder.LITTLE_ENDIAN);
        if (data.limit()<24 || data.getInt(0)!=0x31484457) throw new IOException("WDH1 header");
        cells=data.getInt(4);
        int n=data.getInt(8), v=data.getInt(12);
        if (cells<1 || n<1 || v<2 || 24L+8L*cells+4L*n+24L*v!=data.limit())
            throw new IOException("Incomplete road index");
        refs=24+8*cells;
        vertices=refs+4*n;
    }

    private int cell(int key) {
        int lo=0, hi=cells;
        while (lo<hi) {
            int mid=(lo+hi)>>>1;
            if (data.getInt(16+mid*8)<key) lo=mid+1;
            else hi=mid;
        }
        return lo<cells && data.getInt(16+lo*8)==key ? 20+lo*8 : -1;
    }

    double lat(int v) { return data.getInt(vertices+24*v)/1e7; }
    double lon(int v) { return data.getInt(vertices+24*v+4)/1e7; }
    int group(int v) { return data.getInt(vertices+24*v+16); }
    boolean inGroup(int v, int group) {
        return v>=0 && vertices+24L*v<data.limit() && group(v)==group;
    }
    /** Whether traffic may follow the way in the order of its nodes, or against it. */
    boolean open(int v, boolean forward) {
        return (data.getInt(vertices+24*v+20) & (forward ? 65536 : 131072))!=0;
    }
    /** Segments (their first node) in the grid cell around a position. */
    int[] near(double lat, double lon) {
        int offset=lat>=20 && lat<22 && lon>=105 && lon<107 ? cell((int)(lat*1000)*2000+(int)(lon*1000)) : -1;
        if (offset<0) return new int[0];
        int from=data.getInt(offset);
        int[] found=new int[data.getInt(offset+8)-from];
        for (int i=0; i<found.length; i++) found[i]=data.getInt(refs+4*(from+i));
        return found;
    }
    /** Ways on from a node as {node, step}, without turning back along the way just ridden. */
    java.util.List<int[]> leaving(int v, int step) {
        java.util.ArrayList<int[]> found=new java.util.ArrayList<>();
        int y=data.getInt(vertices+24*v), x=data.getInt(vertices+24*v+4);
        int offset=cell(y/10000*2000+x/10000);
        if (offset<0) return found;
        int end=refs+4*data.getInt(offset+8);
        for (int p=refs+4*data.getInt(offset); p<end; p+=4) {
            int s=data.getInt(p);
            for (int side=0; side<2; side++) {
                int node=s+side, on=side==0 ? 1 : -1, at=vertices+24*node;
                if (data.getInt(at)!=y || data.getInt(at+4)!=x || !open(node,on>0)) continue;
                if (node==v && on==-step) continue;
                found.add(new int[] { node, on });
            }
        }
        return found;
    }
    private long lastTime = -1, lastWay = -1;
    private int matchedLimit;

    int speedLimit(long fixTime, long now) {
        return lastTime == fixTime && now >= fixTime && now - fixTime <= 3000 ? matchedLimit : 0;
    }

    void reset() {
        lastWay = lastTime = -1;
        matchedLimit = 0;
    }

    static final class Ahead {
        final int flags, meters;
        final long time;
        private final String external;
        private final int type;
        Ahead(int flags, int meters, long time) { this(flags,meters,time,null,0); }
        Ahead(int flags, int meters, long time, String external, int type) {
            this.external=external;
            this.type=type;
            this.flags = flags;
            this.meters = meters;
            this.time = time;
        }
        boolean fromWaze() { return external!=null; }
        boolean camera() { return type==6 || (flags & 128)!=0; }
        int signType() {
            if (fromWaze()) return type;
            if (camera()) return 6;
            if ((flags & PARKING)!=0) return 2;
            if ((flags & STOPPING)!=0) return 3;
            // The numbers of the signs in the firmware's hud-signs.dat; 0 is the general danger sign.
            boolean left=(flags & 256)!=0, right=(flags & 512)!=0, back=(flags & 1024)!=0, straight=(flags & 2048)!=0;
            if (left && right) return 18;
            if (left) return back ? 16 : straight ? 19 : 4;
            if (right) return back ? 17 : straight ? 20 : 5;
            if (back) return 7;
            if (straight) return 9;
            if ((flags & (32|64))!=0) return 0;
            if ((flags & 4096)!=0) return 10;
            if ((flags & ~(CROSSING|BUMP|STRIP|SIGNAL_FORWARD|SIGNAL_BACKWARD))!=0) return 0;
            if (signal()) return 13;
            return crossing() ? 1 : (flags & (BUMP|STRIP))!=0 ? 12 : 0;
        }
        String label() {
            if (fromWaze()) return external;
            if (camera()) return "Camera tốc độ";
            if ((flags & STOPPING)!=0) return "Cấm dừng, đỗ bên phải";
            if ((flags & PARKING)!=0) return "Cấm đỗ bên phải";
            if ((flags & 32)!=0) return "Dừng lại";
            if ((flags & 64)!=0) return "Nhường đường";
            if ((flags & 4096)!=0) return "Giao cắt đường sắt";
            if ((flags & 768)==768) return "Cấm rẽ trái và phải";
            if ((flags & 256)!=0) return "Cấm rẽ trái";
            if ((flags & 512)!=0) return "Cấm rẽ phải";
            if ((flags & 1024)!=0) return "Cấm quay đầu";
            if ((flags & 2048)!=0) return "Cấm đi thẳng";
            if ((flags & (1<<24))!=0) return "Chỉ đi thẳng";
            if ((flags & (1<<25))!=0) return "Chỉ rẽ trái";
            if ((flags & (1<<26))!=0) return "Chỉ rẽ phải";
            if ((flags & 8192)!=0) return "Chú ý nguy hiểm";
            if ((flags & 16384)!=0) return "Hạn chế chiều cao";
            if ((flags & 0xff0000)!=0) return "Biển tốc độ " + ((flags>>16)&255) + " km/h";
            String surface = (flags & BUMP) != 0 ? "Gờ giảm tốc" : (flags & STRIP) != 0 ? "Vạch rung" : "";
            String feature = crossing() ? "Điểm qua đường" : "";
            if (signal()) feature = crossing() ? "Đèn tín hiệu · Điểm qua đường" : "Đèn tín hiệu";
            if (surface.isEmpty()) return feature;
            return feature.isEmpty() ? surface : feature + " · " + surface;
        }
        boolean signal() { return (flags & (SIGNAL_FORWARD | SIGNAL_BACKWARD)) != 0; }
        boolean warnOnDial() { return fromWaze() || (flags & ~(CROSSING|BUMP|STRIP))!=0 || ((flags & (BUMP | STRIP)) != 0 && meters <= 50); }
        boolean crossing() { return (flags & CROSSING) != 0; }
    }

    Ahead update(double lat, double lon, double heading, double accuracy, double kmh, long time) {
        long prior = lastWay;
        long gap = time - lastTime;
        lastTime = time;
        lastWay = -1;
        matchedLimit = 0;
        if (!(accuracy > 0 && accuracy <= 12 && kmh >= 5 && heading >= 0 && heading < 360)) return null;
        if (!(lat>=20 && lat<22 && lon>=105 && lon<107)) return null;
        int offset=cell((int)(lat*1000)*2000+(int)(lon*1000));
        if (offset<0) return null;
        double scale = METERS * Math.cos(Math.toRadians(lat));
        double east = Math.sin(Math.toRadians(heading)), north = Math.cos(Math.toRadians(heading));
        double best=Double.POSITIVE_INFINITY, other=best, distance=0;
        int index=0, step=0, meta=0;
        int end=refs+4*data.getInt(offset+8);
        for (int p=refs+4*data.getInt(offset); p<end; p+=4) {
            int a=vertices+24*data.getInt(p);
            int y0=data.getInt(a), x0=data.getInt(a+4);
            double x=(lon*1e7-x0)*scale, y=(lat*1e7-y0)*METERS;
            double dx=(data.getInt(a+28)-x0)*scale, dy=(data.getInt(a+24)-y0)*METERS;
            double length = Math.hypot(dx, dy);
            if (length < 0.1) continue;
            double alignment = (east * dx + north * dy) / length;
            int bits=data.getInt(a+20);
            boolean forward=alignment>0;
            if (Math.abs(alignment)<MIN_ALIGNMENT || (bits & (forward ? 65536 : 131072))==0) continue;
            int way=2*data.getInt(a+16)+(forward ? 0 : 1);
            double t = (x * dx + y * dy) / (length * length);
            if (t < 0 || t > 1) continue;
            double dist = Math.hypot(x - t * dx, y - t * dy);
            if (dist >= best) {
                if (way != lastWay) other = Math.min(other, dist);
                continue;
            }
            if (lastWay != -1 && way != lastWay) other = best;
            best = dist;
            lastWay = way;
            distance=(forward ? 1-t : t)*length;
            step=forward ? 24 : -24;
            index=forward ? a+24 : a;
            meta=bits;
        }
        if (best>=10 || other-best<3) lastWay=-1;
        if (lastWay<0 || lastWay!=prior || gap<=0 || gap>4000) return null;
        matchedLimit=(meta>>>(step>0 ? 0 : 8))&255;
        int flags=0, meters=0;
        // Stop at the end of this way rather than guessing the next turn.
        for (int i=index; i>=vertices && i<data.limit() && data.getInt(i+16)==lastWay/2; i+=step) {
            if (i!=index) distance+=Math.hypot((data.getInt(i)-data.getInt(i-step))*METERS,
                (data.getInt(i+4)-data.getInt(i-step+4))*scale);
            if (distance>80 || (flags!=0 && distance>meters+5)) break;
            int event=data.getInt(i+(step>0 ? 8 : 12));
            if (distance<1 || event==0) continue;
            if (flags==0) meters=(int)Math.round(distance);
            if ((flags & 0xff0000)!=0) event &= ~0xff0000;
            flags |= event;
        }
        if (flags==0) {
            int curb=(meta>>>(step>0 ? 18 : 20))&3;
            if (curb!=0) flags=curb==1 ? PARKING : STOPPING;
        }
        return flags == 0 ? null : new Ahead(flags, meters, time);
    }
}
