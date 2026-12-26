package vn.waydial.app;

/** The nearest known town, found on the phone so that no service is asked for an address. */
final class Places {
    private static final String[] NAMES = {
        "Hà Nội", "Hải Phòng", "Hạ Long", "Móng Cái", "Bắc Ninh", "Bắc Giang", "Hải Dương", "Hưng Yên", "Phủ Lý", "Nam Định",
        "Thái Bình", "Ninh Bình", "Vĩnh Yên", "Việt Trì", "Thái Nguyên", "Bắc Kạn", "Cao Bằng", "Lạng Sơn", "Tuyên Quang", "Hà Giang",
        "Yên Bái", "Lào Cai", "Sa Pa", "Lai Châu", "Điện Biên Phủ", "Sơn La", "Mộc Châu", "Hòa Bình", "Thanh Hóa", "Vinh",
        "Hà Tĩnh", "Đồng Hới", "Đông Hà", "Huế", "Đà Nẵng", "Hội An", "Tam Kỳ", "Quảng Ngãi", "Quy Nhơn", "Tuy Hòa",
        "Nha Trang", "Cam Ranh", "Phan Rang", "Phan Thiết", "Kon Tum", "Pleiku", "Buôn Ma Thuột", "Gia Nghĩa", "Đà Lạt", "Bảo Lộc",
        "TP. Hồ Chí Minh", "Biên Hòa", "Thủ Dầu Một", "Vũng Tàu", "Bà Rịa", "Tây Ninh", "Đồng Xoài", "Tân An", "Mỹ Tho", "Bến Tre",
        "Vĩnh Long", "Trà Vinh", "Cần Thơ", "Cao Lãnh", "Long Xuyên", "Châu Đốc", "Rạch Giá", "Hà Tiên", "Phú Quốc", "Vị Thanh",
        "Sóc Trăng", "Bạc Liêu", "Cà Mau", "Côn Đảo"};
    private static final double[] AT = {
        21.03,105.85, 20.86,106.68, 20.95,107.08, 21.52,107.97, 21.19,106.08, 21.27,106.19, 20.94,106.33, 20.65,106.06, 20.54,105.92, 20.42,106.17,
        20.45,106.34, 20.25,105.97, 21.31,105.60, 21.32,105.40, 21.59,105.84, 22.15,105.83, 22.67,106.26, 21.85,106.76, 21.82,105.21, 22.82,104.98,
        21.70,104.87, 22.48,103.97, 22.34,103.84, 22.40,103.46, 21.39,103.02, 21.33,103.91, 20.85,104.64, 20.82,105.34, 19.81,105.78, 18.68,105.68,
        18.34,105.91, 17.47,106.62, 16.82,107.10, 16.46,107.59, 16.05,108.20, 15.88,108.33, 15.57,108.47, 15.12,108.80, 13.78,109.22, 13.09,109.30,
        12.24,109.19, 11.92,109.16, 11.57,108.99, 10.93,108.10, 14.35,108.00, 13.98,108.00, 12.67,108.04, 12.00,107.69, 11.94,108.44, 11.55,107.81,
        10.78,106.70, 10.95,106.82, 10.98,106.65, 10.35,107.08, 10.50,107.17, 11.31,106.10, 11.54,106.89, 10.54,106.41, 10.36,106.36, 10.24,106.38,
        10.25,105.97, 9.93,106.34, 10.03,105.78, 10.46,105.63, 10.39,105.44, 10.70,105.12, 10.01,105.08, 10.38,104.49, 10.22,103.96, 9.78,105.47,
        9.60,105.97, 9.29,105.72, 9.18,105.15, 8.69,106.61};

    static String near(double lat, double lon) {
        int best = 0;
        double least = Double.MAX_VALUE;
        for (int i = 0; i < NAMES.length; i++) {
            double north = (AT[2 * i] - lat) * 111, east = (AT[2 * i + 1] - lon) * 111 * Math.cos(Math.toRadians(lat));
            double far = Math.hypot(north, east);
            if (far < least) { least = far; best = i; }
        }
        return least <= 60 ? NAMES[best] : "Quanh đây";
    }

    private Places() {}
}
