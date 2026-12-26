package vn.waydial.app;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

final class NavPacket {
    static final int SIZE = 20;
    // Road alert flags and sign detail identifiers understood by the ESP32.
    static final int ALERT_CAMERA = 1, ALERT_HAZARD = 2;

    private NavPacket() {}

    // Appended only for firmware advertising sign detail. End marker also works without a route.
    static byte[] withSign(byte[] packet, int type, int meters, int mtu) {
        if (packet.length + 5 > mtu - 3 || type < 0 || type > 22 || meters < 0 || meters > 9999 ||
            (type == 0 && meters == 0)) return packet;
        return ByteBuffer.allocate(packet.length + 5).order(ByteOrder.LITTLE_ENDIAN)
            .put(packet).put((byte)0x57).put((byte)0x53).put((byte)type).putShort((short)meters).array();
    }

    /** Appends a route shape (count, then i16 right/forward pairs in half metres) to a packet. */
    static byte[] withShape(byte[] packet, short[] shape) {
        if (shape == null || shape.length < 4 || shape.length % 2 != 0 || shape.length > 32) return packet;
        ByteBuffer buffer = ByteBuffer.allocate(packet.length + 1 + shape.length * 2).order(ByteOrder.LITTLE_ENDIAN);
        buffer.put(packet).put((byte) (shape.length / 2));
        for (short value : shape) buffer.putShort(value);
        return buffer.array();
    }

    /** Appends the rider's place on the map patch, after the route shape or a zero point count. */
    static byte[] withPose(byte[] packet, byte[] pose) {
        if (pose == null) return packet;
        int from = Math.max(packet.length, SIZE + 1);
        byte[] joined = java.util.Arrays.copyOf(packet, from + pose.length);
        System.arraycopy(pose, 0, joined, from, pose.length);
        return joined;
    }

    static byte[] encode(int session, int sequence, boolean guidance, int maneuver, int meters,
                         int speedTenths, int speedLimitKmh, int roadAlerts) {
        boolean speed = speedTenths >= 0 && speedTenths <= 2700;
        boolean hasLimit = speedLimitKmh >= 10 && speedLimitKmh <= 150;
        boolean camera = (roadAlerts & ALERT_CAMERA) != 0;
        boolean hazard = (roadAlerts & ALERT_HAZARD) != 0;
        int turn = guidance && maneuver >= 0 && maneuver <= 6 ? maneuver : 0;
        int distance = guidance && turn != 4 ? Math.max(0, Math.min(meters, 2000000)) : 0;
        int flags = (guidance ? 1 : 0) | (speed ? 2 : 0) | (camera ? 32 : 0) | (hazard ? 64 : 0) | (hasLimit ? 128 : 0);
        return ByteBuffer.allocate(SIZE).order(ByteOrder.LITTLE_ENDIAN)
            .put((byte) 1).put((byte) flags).put((byte) turn).put((byte) (hasLimit ? speedLimitKmh : 0))
            .putInt(session).putInt(sequence).putInt(distance)
            .putShort((short) (speed ? speedTenths : 0))
            .putShort((short) 0).array();
    }
}
