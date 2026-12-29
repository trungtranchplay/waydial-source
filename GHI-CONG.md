# Ghi công và phần không thuộc giấy phép MIT

Mã của WayDial dùng [giấy phép MIT](LICENSE). Các phần dưới đây có nguồn hoặc điều kiện riêng.

| Phần | Nguồn và điều kiện |
| --- | --- |
| `android/app/src/main/assets/hanoi.wdh` | Trích từ dữ liệu © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), theo [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). Bản dữ liệu ngày 21/12/2026. Ai phân phối lại phải giữ ghi công và giấy phép này |
| Bản đồ app tải khi chạy | OpenFreeMap © OpenMapTiles, dữ liệu © OpenStreetMap |
| Thời tiết app tải khi chạy | Open-Meteo.com, CC BY 4.0 |
| `firmware/signs/*.svg` và `firmware/assets/hud-signs*.dat` | Hình biển báo từ Wikimedia Commons, phạm vi công cộng. Xem [danh sách](firmware/signs/README.md) |
| `firmware/assets/font*.dat` | Hình chữ dựng sẵn từ font Arial của Windows, không thuộc MIT. Muốn dùng font khác, sửa tên font trong `firmware/render-font.cs` rồi chạy lại |
| `android/app/src/main/aidl/com/wazemod/api/` | Giao diện Data API của Waze Mod |
| `firmware/src/hlp.rs` | Viết theo giao thức HLP/1 và mã tham khảo Waze Mod công bố trong [tài liệu ESP32](https://wazemod.io.vn/tai-lieu/esp32). Tài liệu đó chưa nêu giấy phép mã nguồn |

WayDial là dự án độc lập, không thuộc Waze hay Waze Mod.
