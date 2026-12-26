# WayDial

Màn hình nhỏ gắn xe, hiện bản đồ, hướng rẽ, tốc độ, giới hạn và biển báo. Dữ liệu lái xe đến từ Waze Mod trên điện thoại Android. Phần cứng là một board ESP32 có Bluetooth.

<p>
<img src="hinh/ban-do.png" width="180" alt="Màn bản đồ">
<img src="hinh/chi-duong.png" width="180" alt="Màn chỉ đường">
<img src="hinh/xe-may.png" width="180" alt="Màn xe 3D">
<img src="hinh/so-lon.png" width="180" alt="Mặt đồng hồ">
</p>

- Chỉ muốn dùng, không cần sửa mã: làm theo [trang hướng dẫn](https://trungtranchplay.github.io/waydial-web/cai-dat.html), nạp ngay trên trình duyệt.
- Board của bạn khác loại màn tròn 1,28 inch: xem [Làm với board ESP32 khác](firmware/BOARD-KHAC.md).

## ESP32 nào làm được

| | Board |
| --- | --- |
| ✅ **Làm được ngay** | ESP32-S3 R8, flash 16 MB, màn tròn GC9A01 1,28 inch cảm ứng, đúng sơ đồ chân |
| ✅ **Làm được, phải sửa mã** | ESP32-S3 khác có PSRAM và flash từ 8 MB, ví dụ N8R2, N8R8, N16R8 |
| ⚠️ **Có thể, chưa chạy thật** | ESP32 đời đầu có PSRAM (WROVER) và flash từ 8 MB |
| 🟡 **Chỉ hiện chữ và số**, không bản đồ, phải tự viết firmware gọn | ESP32 WROOM, S3 không PSRAM, C3, C6, mọi board flash 4 MB |
| ❌ **Không làm được** | ESP32-S2, ESP32-P4, ESP8266, vì không có sẵn Bluetooth |

Xem [bảng đầy đủ theo từng chip và tính năng](firmware/BOARD-KHAC.md#1-board-của-bạn-thuộc-nhóm-nào).

## Cách hoạt động

Waze Mod biết xe đang chạy bao nhiêu, sắp rẽ đâu và phía trước có biển gì. Nhưng nó chỉ gửi ra **chữ và số**, không gửi hình bản đồ hay đường đi cho màn hình ngoài. WayDial làm phần còn thiếu: lấy dữ liệu đó, vẽ lại thành hình rồi đưa lên ESP32.

```mermaid
flowchart LR
    W[Waze Mod] -->|"Tốc độ, giới hạn,<br>hướng rẽ, cảnh báo"| E[ESP32]
    W -->|Chỗ rẽ kế tiếp| A[App WayDial]
    A -->|"Bản đồ và đường xanh<br>do WayDial vẽ"| E
```

| Phần | Việc phải làm |
| --- | --- |
| **Waze Mod** | Tính đường, cho biết tốc độ, giới hạn, hướng rẽ và cảnh báo. Gửi thẳng tới ESP32 qua Bluetooth bằng giao thức [HLP/1](https://wazemod.io.vn/tai-lieu/esp32/giao-thuc-hlp-v1) |
| **App WayDial** ([android](android/README.md)) | Chạy ngầm. Hỏi Waze Mod chỗ rẽ kế tiếp, lấy GPS, tải dữ liệu bản đồ quanh xe, tự vẽ thành ảnh nhỏ 16 màu và dò lại đường tới chỗ rẽ. Gửi thêm giờ, thời tiết và bài đang phát |
| **Firmware WayDial** ([firmware](firmware/README.md)) | Ghép hai nguồn, chọn biển quan trọng nhất, nghiêng và xoay bản đồ theo hướng xe rồi vẽ mọi thứ lên màn |

Vì vậy:

- **Chỉ có Waze Mod**, không mở app WayDial: vẫn có hướng rẽ, tốc độ và cảnh báo, không có bản đồ.
- **Đường xanh do WayDial dò lại**, không phải tuyến lấy từ Waze Mod. Nó dài tối đa 320 m và hiện chỉ có ở Hà Nội. Khi không chắc, app không vẽ.
- Mất dữ liệu Waze Mod quá 3 giây thì màn hình bỏ số cũ, không giữ lại.

## Tự build

| Thư mục | Nội dung |
| --- | --- |
| [android](android/README.md) | App Android viết bằng Java. Cần Android SDK 34 và JDK 21 |
| [firmware](firmware/README.md) | Firmware Rust cho ESP32-S3, cùng mô tả giao thức Bluetooth |
| [firmware/BOARD-KHAC.md](firmware/BOARD-KHAC.md) | Đổi chân, màn hình, bộ nhớ cho board khác |

Lần build firmware đầu tiên sẽ tự tạo khóa ký cập nhật của riêng bạn trong `firmware/.ota/`. **Giữ kỹ và đừng đưa khóa đó lên mạng.** Board đang chạy bản tải từ trang WayDial không nhận gói cập nhật ký bằng khóa của bạn, nên lần đầu phải nạp qua USB.

## Giấy phép

Mã nguồn dùng [giấy phép MIT](LICENSE). Dữ liệu bản đồ, hình biển báo và vài phần khác có điều kiện riêng, xem [GHI-CONG.md](GHI-CONG.md).

WayDial là dự án độc lập, không thuộc Waze hay Waze Mod. Cảnh báo chỉ để tham khảo, hãy luôn theo biển báo thật trên đường.
