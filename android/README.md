# WayDial Android · 0.7.1

App chỉ có một màn hình, dùng để cập nhật phần mềm cho đồng hồ WayDial. Chỉ đường, tốc độ và cảnh báo do [Waze Mod](https://wazemod.io.vn/tai-lieu/esp32) gửi thẳng tới đồng hồ. Đổi giao diện bằng cách vuốt trên màn tròn, hoặc trong Waze Mod → Cài đặt Mod → Thiết bị.

## Dùng lần đầu

1. Mở app và cấp quyền vị trí chính xác, Thiết bị ở gần và thông báo.
2. Bấm **Tìm đồng hồ**, chọn đồng hồ rồi nhập mã 6 số hiện trên màn tròn.
3. Bấm **Kết nối Waze Mod** để app đọc được hướng rẽ kế tiếp.

4. Bấm **Cho phép chạy nền** để Android không giới hạn pin của WayDial. Trên một số máy, nên bật thêm quyền tự khởi chạy trong cài đặt máy; trình dọn app có thể tắt WayDial và đồng hồ sẽ mất bản đồ.

Sau đó không cần thao tác gì thêm. Khởi động lại điện thoại thì mở app một lần.

## Phần chạy ngầm

Waze Mod chỉ gửi chữ và số, không gửi bản đồ hay tuyến. [NavigationService](app/src/main/java/vn/waydial/app/NavigationService.java) bổ sung hai thứ đó:

- **Bản đồ quanh xe.** App tải ô vector mức 14 từ [OpenFreeMap](https://openfreemap.org) (khoảng 260 KB cho mỗi ô rộng chừng 2,3 km), vẽ thành mảnh tối rồi gửi qua Bluetooth. Máy chủ OpenFreeMap vì vậy biết ô bản đồ bạn đang đi qua. App giữ tối đa 48 ô đã tải. Nguồn: OpenFreeMap © OpenMapTiles, dữ liệu © OpenStreetMap.
- **Đường xanh.** [RoadPath](app/src/main/java/vn/waydial/app/RoadPath.java) dò theo mạng đường Hà Nội ngoại tuyến để vẽ lại tối đa 320 m tới chỗ rẽ kế tiếp của Waze Mod. Nếu không có nhánh khớp, hoặc xe đứng yên mà nhiều hướng đều khớp, app không vẽ đường. Vòng xuyến và quay đầu chỉ vẽ tới chỗ rẽ. Ngoài Hà Nội có bản đồ nhưng không có đường xanh.

GPS chỉ bật khi đồng hồ đang kết nối. Khi mất GPS, bản đồ và đường xanh được giữ 30 giây nếu xe đang chạy, 5 phút nếu xe đứng yên. App cũng gửi giới hạn tốc độ và biển báo từ dữ liệu Hà Nội có sẵn trong app để dùng khi Waze Mod không có. Dừng bằng nút **Dừng** trong thông báo; mở lại app thì phần này chạy lại.

Nếu Android tự khởi động lại dịch vụ, hệ thống không cho dùng GPS từ nền. Thông báo khi đó ghi "Bản đồ đồng hồ đang tạm dừng"; chạm vào để mở app.

## Loại xe, mặt đồng hồ, thời tiết và nhạc

- **Loại xe:** xe máy, ô tô hoặc taxi cho màn Xe 3D. Tài liệu Data API của Waze Mod không có trường loại xe nên phải chọn ở đây.
- **Mặt đồng hồ:** chạm một mặt để đổi, hoặc chọn ảnh trong máy. App cắt ảnh còn 240 × 240 rồi gửi qua Bluetooth. Ảnh đang gửi dở sẽ được gửi lại khi đồng hồ kết nối.
- **Thời tiết:** app hỏi [Open-Meteo](https://open-meteo.com) mỗi 30 phút khi đồng hồ đang kết nối. Vị trí được làm tròn một chữ số thập phân, khoảng 11 km. Tên nơi lấy từ danh sách có sẵn trong app.
- **Nhạc:** cần quyền truy cập thông báo để Android cho biết bài đang phát. App không đọc thông báo. Nút lặp tua về đầu khi bài sắp hết, nên chỉ dùng được với app nhạc cho phép tua.

## Cập nhật đồng hồ qua Bluetooth

Đồng hồ cần được nạp một lần bằng USB. Với các bản sau, chép gói `.mnav` đã ký vào điện thoại, bấm **Cập nhật phần mềm đồng hồ** và chọn gói. Giữ app mở và đừng rút nguồn đến khi đồng hồ khởi động lại. Đồng hồ kiểm tra chữ ký và mã băm rồi mới chuyển sang bản mới.

## Tạo APK

Cần Android SDK Platform 34, Build Tools 34.0.0 và JDK 21. Dùng biến `ANDROID_SDK_ROOT` và `JAVA_HOME` nếu đường dẫn khác mặc định. Lần build đầu lấy D8 từ kho Maven chính thức của Google.

```powershell
.\android\build-apk.ps1
```

Trên macOS dùng `./android/build-apk.sh`. Tệp `android/WayDial-debug.apk` được ký để cài thử bằng khóa tại `android/.build/debug.keystore`. Dùng đúng khóa đã ký bản trên điện thoại để cài đè và giữ dữ liệu.

ID ứng dụng là `vn.waydial.app`, khác bản tải trên trang WayDial, nên hai bản cài song song được. Đừng để cả hai cùng kết nối một đồng hồ.
