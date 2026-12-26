# WayDial firmware · Rust

Dùng board khác loại ESP32-S3 màn tròn 1,28 inch? Xem [BOARD-KHAC.md](BOARD-KHAC.md).

## Các giao diện

| Giao diện | Nội dung |
| --- | --- |
| **Bản đồ** (mặc định) | Bản đồ toàn màn, đường xanh, tốc độ, giới hạn và cảnh báo. Khi chưa có bản đồ thì hiện giao diện Chỉ đường. |
| **Chỉ đường** | Biển giới hạn và cảnh báo cỡ lớn, hướng rẽ thu gọn phía trên, tốc độ phía dưới. Chỉ cần Waze Mod. |
| **Xe 3D** | Cảnh xe máy, ô tô hoặc taxi với bản đồ nghiêng phía trên. Chọn xe trong app WayDial. |
| **Đồng hồ** | Bốn mặt: số lớn, kim cổ điển, vòng màu, ảnh của người dùng. Chọn trong app WayDial. |
| **Thời tiết** | Nhiệt độ, khả năng mưa và ba mốc giờ tới. |
| **Nhạc** | Bài đang phát, với nút lùi, phát/dừng, sang bài, âm lượng và lặp một bài. |

Ở ba giao diện cuối, camera, giới hạn tốc độ và biển cấm trong vòng 500 m che toàn màn hình; các biển khác hiện nhỏ ở mép dưới.

Khi WayDial trên điện thoại ngừng gửi, màn tròn hiện "Mở WayDial".

Vuốt trái hoặc phải trên màn tròn để đổi, hoặc chọn trong Waze Mod → Cài đặt Mod → Thiết bị → **Giao diện**. Board lưu lựa chọn trong NVS và báo lại cho Waze Mod. Cảm ứng CST816 dùng I2C ở chân 8 và 9, reset chân 0, ngắt chân 11. Mã nằm trong `src/views.rs`, `src/settings.rs` và `src/touch.rs`. Chữ tiếng Việt lấy từ `assets/font.dat`, tạo bằng [render-font.cs](render-font.cs) trên Windows.

Vuốt từ dưới lên để mở màn **độ sáng**: chạm nửa trên để sáng hơn, nửa dưới để tối đi, năm mức từ 20% đến 100%. Màn này che cả biển báo nên tự đóng sau 4 giây; vuốt xuống để đóng ngay. Board lưu mức sáng trong NVS. Đèn nền ở chân 42 được điều chế độ rộng xung 5 kHz; các mức nằm trong `src/light.rs`.

## Waze Mod gửi trực tiếp

Bản WayDialHUD dùng [HLP/1 qua BLE](https://wazemod.io.vn/tai-lieu/esp32/giao-thuc-hlp-v1) trên ESP32-S3 GC9A01. Trong Waze Mod, mở **Cài đặt Mod → Thiết bị → HUD Link**, chọn BLE và màn hình WayDial S3. Bản đồ và đường xanh do app WayDial chạy ngầm gửi thêm. Nếu chỉ cần hướng rẽ, tốc độ và cảnh báo thì không cần WayDial. Dữ liệu do Waze Mod cung cấp phụ thuộc tình trạng hoạt động và dữ liệu bản đồ của ứng dụng.

UUID dịch vụ HLP là `8a7e0001-4d6e-4c48-9a9d-484c504c0001`. Bản tin trạng thái có hiệu lực 3 giây. Khi WayDial cũng đang gửi, bản đồ và đường vẽ lấy từ WayDial, còn hướng rẽ, tốc độ, giới hạn và cảnh báo lấy từ Waze Mod. Firmware phản hồi ping, ghép các mảnh theo LF, loại dòng dài hơn 512 byte và giữ riêng kênh OTA đã xác thực. Android có thể lưu tên cũ của màn hình. Mã dịch vụ GATT đã tăng lên phiên bản 3 nên lần đầu có thể cần kết nối lại.

Firmware khai báo và đọc đủ các nhóm dữ liệu lái xe của HLP/1: tốc độ, giới hạn, hướng rẽ hiện tại và kế tiếp, lối ra vòng xuyến, làn đường, tên đường, giờ đến, quãng đường còn lại, vùng cấm vượt và tối đa bốn cảnh báo. Phần chi tiết nằm trong `DisplayState::waze` (kiểu `hlp::Waze`) cho mã giao diện dùng. Làn đường và giờ đến chưa được vẽ. Firmware gửi lại khai báo khi Waze Mod khởi động lại hoặc bắt tay bằng bộ trường mặc định.

Biển giới hạn tốc độ, camera và biển cấm hiện to; biển nguy hiểm, chỉ dẫn và cảnh báo phụ hiện nhỏ. Biển của Waze Mod và WayDial được gộp, biển trùng chỉ hiện một lần. Hình biển lấy từ [Wikimedia Commons](signs/README.md), làm sẵn ở cỡ 101 px và thu nhỏ theo từng giao diện. Tệp assets/hud-signs.dat được kèm sẵn. Nếu cần thay hình, chạy hai lệnh ở đầu render-signs.cs trên Windows. HUD vẽ xe kể cả khi chỉ có tốc độ và cảnh báo. HLP chỉ cung cấp hướng và khoảng cách thao tác. Đường vẽ trên cảnh 3D là hình minh họa khi thiếu hình học tuyến.



## Chế độ WayDial

Firmware viết bằng Rust cho ESP32-S3 với màn hình tròn GC9A01 240 × 240. Nó nhận bản đồ và đường xanh từ WayDial Android qua Bluetooth LE. Ở giao diện Xe 3D, ô rẽ và tốc độ nằm bên phải, biển báo bên trái, cảnh báo vượt tốc ở góc dưới. Màn hình về trạng thái chờ khi mất liên kết hoặc sau 3,5 giây thiếu gói mới.

Mã firmware của WayDial nằm trong `src/`. ESP-IDF và NimBLE cung cấp các driver hệ thống bên dưới. Giao thức 20 byte, UUID GATT và phân vùng OTA tương thích với bản WayDial trước để điện thoại tiếp tục gửi chỉ dẫn và OTA qua Bluetooth.

## Biển báo từ WayDial

Đặc tính GATT `9e4d0008-4c6b-4f74-901a-e9bb870d2fc2` báo hiệu khả năng nhận chi tiết biển. Khi có cờ camera hoặc nguy hiểm và đủ MTU, điện thoại có thể thêm 5 byte sau gói cơ sở, hình tuyến hoặc hình tuyến kèm vị trí. Hai byte đầu là `57 53` (hex), tiếp theo là mã biển và khoảng cách mét dạng `u16` little-endian. Khoảng cách 0 nghĩa là chưa biết. Trường khoảng cách rẽ giữ nguyên.

Các mã gồm 0 chưa rõ loại, 1 người đi bộ qua đường, 2 cấm đỗ, 3 cấm dừng và đỗ, 4 cấm rẽ trái, 5 cấm rẽ phải và 6 camera. Điện thoại chỉ gửi phần mở rộng nếu ESP32 công bố hỗ trợ. Khi thiếu phần này, màn hình vẫn có thể hiện giới hạn và cờ cảnh báo chung.

## Build cho ESP32-S3

Cài Rust bằng [rustup](https://rustup.rs/), rồi thiết lập bộ công cụ Xtensa cho ESP32-S3.

```sh
cargo install espup ldproxy espflash --locked
espup install --targets esp32s3
. "$HOME/export-esp.sh"
./firmware/build-ble.sh
```

Script dùng ESP-IDF 5.5.3 và các phiên bản crate trong `Cargo.lock`. Lần build đầu tải SDK Espressif. Đặt `WAYDIAL_ESP_ENV` nếu tệp môi trường của espup nằm ở nơi khác. `WAYDIAL_RUST_BUILD_DIR` có thể chỉ định một thư mục build có đường dẫn không chứa dấu cách.

Kết quả gồm `firmware/WayDialBLE.app.bin` và `firmware/WayDialBLE.mnav`. Board WayDial đã có OTA có thể chọn gói `.mnav` từ app Android. Với board mới, dùng `firmware/WayDialBLE.full.bin`: file này gồm cả bootloader và bảng phân vùng trong [partitions.csv](partitions.csv), ghi từ địa chỉ `0x0`. Ghi cả file sẽ xóa thông tin ghép nối. Cấu hình board dùng flash 16 MB, DIO và PSRAM OPI.

Chạy kiểm thử phần đọc gói BLE, hết hạn chỉ dẫn, xác minh OTA và giải mã ảnh Three.js bằng toolchain Rust trên máy phát triển.

```sh
cd firmware
cargo +stable test --locked --target "$(rustc -vV | sed -n 's/^host: //p')" --lib
```

## Giao thức BLE

Service `9e4d0001-4c6b-4f74-901a-e9bb870d2fc2`. Characteristic chỉ đường `9e4d0002-4c6b-4f74-901a-e9bb870d2fc2` ghi có phản hồi. Board yêu cầu mã ghép nối và liên kết đã xác thực. Mọi trường nhiều byte ở dạng little-endian.

| Byte | Nội dung |
| --- | --- |
| 0 | Phiên bản 1 |
| 1 | Bit 0 chỉ dẫn, bit 1 tốc độ, bit 2 cảnh báo, bit 3 mô phỏng, bit 4 chỉ dẫn do điện thoại tự cung cấp, bit 5 camera, bit 6 biển nguy hiểm, bit 7 có tốc độ giới hạn |
| 2 | 0 đi thẳng, 1 trái, 2 phải, 3 vòng xuyến, 4 đến nơi, 5 quay đầu trái, 6 quay đầu phải |
| 3 | Tốc độ giới hạn 10–150 km/h khi có bit 7, ngược lại bằng 0 |
| 4–7 | Mã phiên |
| 8–11 | Số thứ tự gói |
| 12–15 | Mét đến thao tác, bằng 0 khi đến nơi hoặc thiếu chỉ dẫn |
| 16–17 | Tốc độ theo 0,1 km/h, bằng 0 khi thiếu tốc độ |
| 18–19 | Mức vượt ngưỡng theo km/h, bằng 0 khi thiếu cảnh báo |

Characteristic tính năng `9e4d0005-4c6b-4f74-901a-e9bb870d2fc2` chỉ đọc, trả về một byte. Bit 0 cho biết board nhận byte 3 và bit 5–7. App chỉ gửi các trường này khi thấy characteristic đó. Firmware cũ không có nó và sẽ bỏ cả gói nếu nhận các trường này.

Characteristic `9e4d0006-4c6b-4f74-901a-e9bb870d2fc2` (chỉ đọc) cho biết board nhận **hình dạng tuyến** (bit 1 của byte tính năng). Khi thấy nó, app gửi thêm sau 20 byte của gói: 1 byte số điểm (2–16), rồi từng cặp `i16` little-endian (sang phải, về phía trước) tính bằng nửa mét, trong hệ toạ độ của người lái với hướng tuyến hướng thẳng lên. Màn 3D dùng các điểm này để vẽ bản đồ nghiêng phía trên cảnh xe. Khi không có hình dạng thì board tự vẽ đường thẳng tới chỗ rẽ. Gói dài hơn 20 byte cần MTU lớn, app xin MTU 517 một lần khi kết nối và dùng lại khi cập nhật firmware.

Characteristic `9e4d0007-4c6b-4f74-901a-e9bb870d2fc2` (ghi, cần liên kết đã xác thực) nhận **mảnh bản đồ** (bit 2 của byte tính năng). Mỗi lần ghi gồm `[mã mảnh, thứ tự, tổng số phần, dữ liệu…]`, dài tối đa 480 byte. Ghép lại được dữ liệu zlib của ảnh 448 × 448, hướng bắc lên trên, 1 m mỗi điểm, 4 bit mỗi điểm: 0 đất, 1 cây xanh, 2 nước, 3 nhà, 4 ngõ, 5 đường nhỏ, 6 đường vừa, 7 đường lớn, 8 viền đường, 9 viền nhà, 10 khu dân cư, 11 lưới mặt đất. Board giải nén mảnh trên một luồng riêng. Sau khi gửi đủ mảnh 0,6 giây, app gắn thêm 7 byte sau hình dạng tuyến: mã mảnh, vị trí x và y trong ảnh (`i16`, 1/64 điểm) và hướng (`u16`, 1/65536 vòng). Board giữ hai mảnh mới nhất và vẽ nền lưới khi không có mảnh khớp. Dữ liệu bản đồ: OpenFreeMap © OpenMapTiles, từ OpenStreetMap. Khi không có tuyến, app gửi số điểm bằng 0 rồi tới vị trí trên mảnh, nên bản đồ vẫn hiện khi chạy tự do.

Ba characteristic sau cũng cần liên kết đã xác thực:

- `9e4d000a-…` (ghi): loại xe, 1 byte: 0 xe máy, 1 ô tô, 2 taxi. Board lưu lại.
- `9e4d000b-…` (ghi): dữ liệu cho màn đồng hồ, thời tiết và nhạc. Byte đầu là loại: 1 giờ địa phương (`u32` giây), 2 thời tiết, 3 bài hát (chỉ một byte 3 khi không có nhạc), 4 mặt đồng hồ (0 số lớn, 1 kim, 2 vòng màu, 3 ảnh), 5 một phần ảnh (`u16` thứ tự, `u16` tổng số phần, dữ liệu zlib của 240 × 240 RGB565). Cấu trúc đầy đủ nằm ở `Message::decode` trong `src/faces.rs`.
- `9e4d000c-…` (notify): nút vừa chạm ở màn nhạc: 1 lùi, 2 phát/dừng, 3 sang, 4 nhỏ, 5 to, 6 lặp.

Ảnh mặt đồng hồ nằm ở 128 KB đầu của phân vùng `ffat`, vốn không dùng cho việc khác. Board không có đồng hồ chạy pin, nên sau khi mất nguồn phải nhận giờ từ điện thoại.

Khi thêm, bớt hoặc đổi thứ tự characteristic, hãy tăng `GATT_REVISION` trong `src/bluetooth.rs`. Board báo cho điện thoại đã ghép nối đúng một lần, và kết nối có thể ngắt một lần sau khoảng 30 giây ngay sau lần cập nhật đó.

## OTA

Kênh điều khiển có UUID `9e4d0003-4c6b-4f74-901a-e9bb870d2fc2`. Kênh dữ liệu có UUID `9e4d0004-4c6b-4f74-901a-e9bb870d2fc2`. Cả hai yêu cầu liên kết Bluetooth đã xác thực.

Gói `.mnav` gồm định danh `MNV1`, kích thước ảnh ứng dụng, SHA-256 và chữ ký ECDSA P-256. Board kiểm tra chữ ký, ghi vào phân vùng OTA còn trống rồi kiểm tra toàn bộ ảnh. App gửi lệnh chọn phân vùng mới sau khi xác minh xong. Ngắt kết nối giữa chừng hủy phiên ghi. Khả năng quay lui khi khởi động phụ thuộc cấu hình bootloader.

Khóa ký riêng nằm ngoài Git tại `firmware/.ota/ota-signing.pem`. Dùng đúng khóa đã cấp cho board hiện tại. Có thể chỉ định nó bằng biến `WAYDIAL_OTA_SIGNING_KEY`. Một checkout chưa có khóa sẽ tạo khóa cho board mới. Khi build trực tiếp bằng Cargo, có thể dùng biến `WAYDIAL_OTA_PUBLIC_KEY` để cung cấp khóa công khai dạng DER hoặc điểm SEC1 không nén.

## Khung hình 3D

`assets/vehicle-frames.dat` chứa 64 khung đường RGB565 nén zlib (đi thẳng, rẽ trái, rẽ phải, vòng xuyến), rồi 64 mảnh cho mỗi loại xe: xe máy, ô tô, taxi. Mỗi mảnh gồm vị trí, kích thước và dữ liệu XOR lên khung đường, nên ba xe dùng chung một con đường. Cách đọc nằm trong `src/scene.rs`. Kho này kèm sẵn dữ liệu, chưa kèm công cụ dựng lại.
