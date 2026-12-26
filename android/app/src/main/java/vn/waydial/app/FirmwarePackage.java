package vn.waydial.app;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.security.MessageDigest;
import java.util.Arrays;

final class FirmwarePackage {
    static final int HEADER_BYTES = 104;
    static final int MAX_IMAGE = 0x300000;

    private FirmwarePackage() {}

    static byte[] read(InputStream input) throws Exception {
        if (input == null) throw new IOException("Không mở được tệp");
        try (InputStream stream = input; ByteArrayOutputStream bytes = new ByteArrayOutputStream()) {
            byte[] chunk = new byte[8192];
            for (int count; (count = stream.read(chunk)) != -1;) {
                if (bytes.size() + count > MAX_IMAGE + HEADER_BYTES) throw new IOException("Tệp quá lớn");
                bytes.write(chunk, 0, count);
            }
            byte[] data = bytes.toByteArray();
            if (data.length < HEADER_BYTES + 4096 ||
                data[0] != 'M' || data[1] != 'N' || data[2] != 'V' || data[3] != '1' ||
                ByteBuffer.wrap(data, 4, 4).order(ByteOrder.LITTLE_ENDIAN).getInt() != data.length - HEADER_BYTES) {
                throw new IOException("Chọn gói cập nhật WayDial .mnav");
            }
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            digest.update(data, HEADER_BYTES, data.length - HEADER_BYTES);
            if (!MessageDigest.isEqual(digest.digest(), Arrays.copyOfRange(data, 8, 40))) {
                throw new IOException("Tệp cập nhật bị hỏng");
            }
            return data;
        }
    }
}
