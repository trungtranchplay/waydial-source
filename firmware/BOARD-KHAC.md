# Làm WayDial với board ESP32 khác

Firmware có sẵn chỉ chạy đúng trên board ESP32-S3 màn tròn GC9A01 1,28 inch. Board khác phải sửa vài chỗ rồi build lại. Đừng nạp file tải từ trang WayDial vào board khác: chân cắm không khớp nên màn sẽ đen.

Các bước dưới đây đã được build thử cho hai trường hợp: ESP32-S3 với màn ST7789 240 × 320, PSRAM 4 đường, flash 8 MB, và ESP32 đời đầu có PSRAM. Cả hai **chưa chạy thử trên board thật**, nên bạn có thể phải chỉnh thêm.

## 1. Board của bạn thuộc nhóm nào

Điều kiện để chạy đủ tính năng: có **Bluetooth LE**, có **PSRAM** và flash từ **8 MB**. Firmware nặng gần 3 MB, và mỗi khung hình cùng hai mảnh bản đồ cần vài trăm KB RAM.

### Từng loại chip

| Chip, board | Kết luận | Lý do và việc cần làm |
| --- | --- | --- |
| **ESP32-S3 R8, flash 16 MB, màn tròn GC9A01 1,28 inch cảm ứng**, đúng sơ đồ chân ở mục 2 | ✅ Làm được ngay | Board gốc, đã chạy thật. Nạp từ trình duyệt, không cần sửa mã |
| **ESP32-S3 khác có PSRAM**, flash từ 8 MB (N8R2, N8R8, N16R2, N16R8…) | ✅ Làm được, phải sửa | Đổi chân, loại màn và bộ nhớ theo mục 2 đến 6. Một cấu hình đã build được, chưa chạy trên board thật |
| **ESP32 đời đầu có PSRAM** (WROVER), flash từ 8 MB | ⚠️ Có thể làm được | Làm thêm mục 7. Đã build được, chưa chạy trên board thật. Nhiều board WROVER chỉ có flash 4 MB, loại đó không vừa |
| **ESP32-C5 có PSRAM** | ⚠️ Chưa biết | Có Bluetooth, nhưng khác kiến trúc và chưa build thử |
| **ESP32 đời đầu không PSRAM** (WROOM, WROOM-32, đa số board DevKit và board màn 2,8 inch giá rẻ) | 🟡 Chỉ bản gọn | Không đủ RAM. Tự viết firmware theo mục 8 |
| **ESP32-S3 không PSRAM** (N8, N16 không có chữ R) | 🟡 Chỉ bản gọn | Không đủ RAM |
| **Mọi board flash 4 MB** (kể cả có PSRAM, như N4R2) | 🟡 Chỉ bản gọn | Không chứa đủ hai bản firmware |
| **ESP32-C3, C6** | 🟡 Chỉ bản gọn | Có Bluetooth LE nhưng không có PSRAM |
| **ESP32-C2, H2** | 🟡 Chỉ bản gọn, không khuyên dùng | Có Bluetooth LE nhưng RAM ít và chip chậm hơn |
| **ESP32-S2** | ❌ Không làm được | Không có Bluetooth |
| **ESP32-P4** | ❌ Không làm được với mã này | Chip không có sẵn Bluetooth, phải nhờ thêm một chip khác |
| **ESP8266** | ❌ Không làm được | Không có Bluetooth |

### Mỗi nhóm có những gì

| Tính năng | ✅ Đủ PSRAM và flash 8 MB | 🟡 Bản gọn tự viết | ❌ Không Bluetooth |
| --- | :---: | :---: | :---: |
| Tốc độ, giới hạn tốc độ | Có | Có | Không |
| Hướng rẽ, khoảng cách | Có | Có | Không |
| Cảnh báo camera, biển báo | Có | Có | Không |
| Bản đồ và đường xanh | Có | Không | Không |
| Xe 3D | Có | Không | Không |
| Đồng hồ, thời tiết, nhạc | Có | Kho này chưa có sẵn | Không |
| Cập nhật qua Bluetooth | Có | Kho này chưa có sẵn | Không |

Cách đọc tên ESP32-S3: số sau **N** là flash, số sau **R** là PSRAM, tính bằng MB. Ví dụ N16R8 là flash 16 MB, PSRAM 8 MB. Không có chữ R thường là không có PSRAM.

Không rõ board mình là gì? Cắm USB rồi chạy lệnh sau, nó in ra loại chip và dung lượng flash:

```sh
espflash board-info
```

## 2. Tìm sơ đồ chân

Xem trang bán hàng, mặt sau board hoặc mã mẫu của người bán. Cần tìm:

| Tín hiệu | Tên hay gặp | Board gốc WayDial |
| --- | --- | --- |
| Xung SPI của màn | SCLK, SCK, CLK | 3 |
| Dữ liệu SPI | MOSI, SDA, DIN | 10 |
| Chọn chip | CS | 2 |
| Dữ liệu/lệnh | DC, RS | 18 |
| Reset màn | RST, RES | 21 |
| Đèn nền | BL, LED | 42 |
| Cảm ứng I2C | SDA, SCL | 8, 9 |
| Cảm ứng reset, ngắt | TP_RST, TP_INT | 0, 11 |

Ghi thêm tên chip màn (GC9A01, ST7789, ILI9341…), độ phân giải và tên chip cảm ứng. Màn dùng giao tiếp RGB, QSPI hay MIPI cần viết driver khác, không chỉ đổi chân.

## 3. Sửa chân

Mở `src/main.rs`, tìm hàm `run()`. Mỗi chân nằm ở một chỗ `pins.gpioN`:

- Đèn nền: `LedcDriver::new(…, pins.gpio42)`
- Màn hình: `SpiDeviceDriver::new_single(…)`, lần lượt là xung, dữ liệu, MISO (để `None`), CS
- DC: `SpiInterface::new(spi, PinDriver::output(pins.gpio18)?, …)`
- Reset màn: `.reset_pin(PinDriver::output(pins.gpio21)?)`. Nếu reset nối chung với EN của board, xóa dòng này
- Cảm ứng: `I2cDriver::new(…)`, lần lượt SDA, SCL, rồi `touch_reset` và `touch`

Màn không có cảm ứng vẫn chạy: gán các chân cảm ứng vào chân còn trống, rồi đổi giao diện trong Waze Mod → Cài đặt Mod → Thiết bị → Giao diện. Mã cảm ứng viết cho họ CST816 ở địa chỉ I2C `0x15`; chip khác cần sửa `watch_touch`.

Trên ESP32-S3, tránh chân 26–32 (flash) và 33–37 nếu PSRAM là loại 8 đường (R8).

## 4. Sửa loại màn hình

Giao diện được vẽ trên khung vuông 240 × 240. Thư viện [mipidsi](https://docs.rs/mipidsi/0.10) hỗ trợ nhiều chip màn. Màn lớn hơn thì đặt khung vào giữa là nhanh nhất.

Ví dụ màn ST7789 240 × 320. Đổi `models::GC9A01` thành `models::ST7789` ở đầu file, rồi:

```rust
let mut display = Builder::new(ST7789, bus)
    .reset_pin(PinDriver::output(pins.gpio21)?)
    .display_size(240, 320)
    .orientation(Orientation::new())
    .color_order(ColorOrder::Rgb)
    .invert_colors(ColorInversion::Inverted)
    .init(&mut Delay::new_default())
    .map_err(|err| anyhow!("Display initialization: {err:?}"))?;
```

Khai báo vị trí khung cạnh `const TOUCH`:

```rust
const LEFT: u16 = 0;
const TOP: u16 = 40; // (320 - 240) / 2
```

Có **hai** lệnh `set_pixels` trong file. Đổi cả hai thành:

```rust
display.set_pixels(LEFT, TOP, LEFT + SIZE - 1, TOP + SIZE - 1, canvas.pixels.iter().copied())
```

Phần màn ngoài khung có thể còn nhiễu. Xóa đen một lần ngay sau `init`:

```rust
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::{Rgb565, RgbColor}};
display.clear(Rgb565::BLACK).map_err(|err| anyhow!("Display clear: {err:?}"))?;
```

Nếu cảm ứng có tọa độ theo cả màn, trừ `LEFT` và `TOP` trước khi gọi `swiper.tap`. Muốn dùng hết màn lớn thì phải dàn lại `src/screen.rs`, `src/views.rs` và `src/faces.rs`.

## 5. Khai báo PSRAM và flash

Trong `sdkconfig.defaults`, chọn đúng loại PSRAM. Chọn sai thì board khởi động lại liên tục.

| PSRAM | Dòng cần có |
| --- | --- |
| 8 đường (R8) | `CONFIG_SPIRAM_MODE_OCT=y` (có sẵn) |
| 4 đường (R2, WROVER) | Thay dòng trên bằng `CONFIG_SPIRAM_MODE_QUAD=y` |

Flash 8 MB cần đổi ba chỗ:

1. `sdkconfig.defaults`: `CONFIG_ESPTOOLPY_FLASHSIZE_8MB=y` thay cho dòng 16 MB.
2. `build-ble.sh`: cả hai chỗ `--flash-size 16mb` thành `8mb`.
3. `partitions.csv`: hai dòng cuối thành

```csv
ffat,     data, fat,     0x610000, 0x1e0000
coredump, data, coredump,0x7f0000, 0x10000
```

Giữ nguyên tên `ffat`, firmware dùng nó để lưu ảnh mặt đồng hồ.

## 6. Build và nạp

Dùng Linux, macOS hoặc WSL2 trên Windows. Build thẳng trên Windows dễ lỗi vì đường dẫn quá dài.

```sh
cargo install espup ldproxy espflash --locked
espup install --targets esp32s3
. "$HOME/export-esp.sh"
./firmware/build-ble.sh
```

Lần đầu tải bộ công cụ khá nặng. Script cần thêm `python3` và `openssl`. Xong thì nạp và xem nhật ký:

```sh
espflash write-bin 0x0 firmware/WayDialBLE.full.bin
espflash monitor
```

Dùng WSL2 thì chép `WayDialBLE.full.bin` ra Windows, rồi chạy `espflash write-bin` ở đó để khỏi phải chuyển cổng USB. Nếu board không vào chế độ nạp, giữ nút BOOT, bấm RST rồi thả BOOT.

Màn hiện WAYDIAL là đã chạy. Mở app WayDial để ghép nối bằng mã 6 số, rồi vào Waze Mod → Cài đặt Mod → Thiết bị → HUD Link và chọn màn WayDial S3.

## 7. Riêng ESP32 đời đầu có PSRAM (WROVER)

Làm các mục trên, thêm:

- `espup install --targets esp32`
- `.cargo/config.toml`: thay mọi `esp32s3` bằng `esp32` (ba chỗ, gồm cả `MCU`).
- `build-ble.sh`: thay mọi `esp32s3` bằng `esp32`.
- `sdkconfig.defaults`: bỏ hai dòng `CONFIG_SPIRAM_MODE_OCT` và `CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG`, đổi `CONFIG_SPIRAM_SPEED_80M` thành `CONFIG_SPIRAM_SPEED_40M`, thêm `CONFIG_BTDM_CTRL_MODE_BLE_ONLY=y`.
- Không dùng chân 6–11 (flash), 16–17 (PSRAM). Chân 34–39 chỉ đọc vào, không làm chân ra được.

## 8. Board không có PSRAM hoặc chỉ có 4 MB

Board loại này vẫn hiện được tốc độ, giới hạn, hướng rẽ và cảnh báo, vì đó chỉ là chữ và số do Waze Mod gửi thẳng. Phần phải bỏ là bản đồ và cảnh 3D. Bạn viết một firmware nhỏ, bằng ngôn ngữ nào cũng được, theo [tài liệu ESP32 của Waze Mod](https://wazemod.io.vn/tai-lieu/esp32), trong đó có [mã mẫu BLE](https://wazemod.io.vn/tai-lieu/esp32/vi-du-esp32-ble).

Tóm tắt phần cần làm:

1. Quảng bá BLE dịch vụ `8a7e0001-4d6e-4c48-9a9d-484c504c0001`.
2. Tạo đặc tính `8a7e0002-…` để điện thoại **ghi** vào và `8a7e0003-…` để board **thông báo** lại. Phần đuôi giống UUID dịch vụ.
3. Khi điện thoại bật thông báo, gửi một dòng tự giới thiệu:

   ```json
   {"v":1,"t":"dev","name":"ESP32","fw":"1.0","proto":[1],"disp":{"w":240,"h":240,"color":1},"can":["speed","limit","turn","alerts"],"want":{"rate":4,"fields":["spd","lim","over","trn","dst","alr","alrD"]}}
   ```

4. Ghép các mẩu nhận được tới ký tự xuống dòng (LF). Mỗi dòng là một JSON, dài tối đa 512 byte.
5. Dòng có `"t":"s"` là trạng thái: `spd` tốc độ km/h, `lim` giới hạn, `trn` mã hướng rẽ, `dst` số mét tới chỗ rẽ, `alr` mã cảnh báo, `alrD` số mét tới cảnh báo.
6. Nhận `"t":"ping"` thì trả ngay `{"v":1,"t":"pong"}` kèm LF.
7. Quá 3 giây không có dòng mới thì xóa số cũ trên màn.

Nếu viết bằng Rust, bạn dùng lại được `src/hlp.rs` và `src/navigation.rs`: hai file này không đụng tới phần cứng.

## Lỗi hay gặp

| Hiện tượng | Kiểm tra |
| --- | --- |
| Màn đen, đèn nền tắt | Chân BL. Vài board bật đèn nền ở mức thấp |
| Đèn nền sáng, không có hình | Chân DC, CS, RST và loại chip màn |
| Màu âm bản | Đổi `ColorInversion::Inverted` thành `Normal` |
| Đỏ và xanh đổi chỗ | Đổi `ColorOrder::Bgr` và `Rgb` cho nhau |
| Chữ bị ngược như soi gương | `Orientation::new().flip_horizontal()` |
| Hình sọc, nhiễu | Hạ tốc độ SPI `32.MHz()` xuống `20.MHz()` |
| Khởi động lại liên tục | Loại PSRAM và dung lượng flash ở mục 5 |
| Waze Mod không thấy màn | Ngắt kết nối cũ trong cài đặt Bluetooth của điện thoại rồi quét lại |
