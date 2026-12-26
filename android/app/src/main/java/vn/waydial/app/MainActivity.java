package vn.waydial.app;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.IBinder;
import android.provider.Settings;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.ArrayList;
import org.json.JSONArray;
import org.json.JSONObject;

/** One page: the watch, its software update, and what the background map still needs. */
public final class MainActivity extends Activity implements NavigationService.Listener {
    private static final int PERMISSIONS = 100, FIRMWARE = 103, PICTURE = 104;
    private static final int PAGE = 0xff0c1620, CARD = 0xff16242f, INK = 0xfff2f6f8, MUTED = 0xff9fb2bf,
        ACCENT = 0xff33ccff, GOOD = 0xff4cd98a, WAIT = 0xffffc107;

    private NavigationService service;
    private boolean bound, asked;
    private byte[] selected;
    private TextView watchTitle, watchDetail, mapTitle, mapDetail;
    private ProgressBar progress;
    private Button update, connect, forget, mapAction;
    private LinearLayout devices;
    private final Button[] vehicles = new Button[3];
    private final LinearLayout[] dials = new LinearLayout[4];
    private android.widget.ImageView photo;
    private TextView dialDetail;
    private LinearLayout musicCard;

    private final ServiceConnection link = new ServiceConnection() {
        @Override public void onServiceConnected(ComponentName name, IBinder binder) {
            service = ((NavigationService.Link) binder).service();
            service.attach(MainActivity.this);
            begin();
        }
        @Override public void onServiceDisconnected(ComponentName name) { service = null; }
    };

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        asked = saved != null;
        LinearLayout page = column();
        page.setPadding(dp(20), dp(28), dp(20), dp(28));
        page.addView(text("WayDial", 28, INK, true));

        LinearLayout watch = card(page);
        watchTitle = add(watch, text("Đồng hồ", 18, INK, true));
        watchDetail = add(watch, text("", 15, MUTED, false));
        progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setProgressTintList(ColorStateList.valueOf(ACCENT));
        watch.addView(progress, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(20)));
        update = add(watch, button("Cập nhật phần mềm đồng hồ", true, v -> chooseFirmware()));
        connect = add(watch, button("Tìm đồng hồ", true, v -> { if (service != null) service.bluetooth.scan(); }));
        devices = column();
        watch.addView(devices);
        forget = add(watch, button("Quên đồng hồ này", false, v -> new AlertDialog.Builder(this)
            .setTitle("Quên đồng hồ này?").setMessage("Bản đồ sẽ ngừng gửi cho đến khi bạn tìm và chọn lại đồng hồ.")
            .setNegativeButton("Giữ lại", null)
            .setPositiveButton("Quên", (dialog, which) -> { if (service != null) service.bluetooth.disconnect(); }).show()));

        LinearLayout vehicle = card(page);
        add(vehicle, text("Loại xe", 18, INK, true));
        add(vehicle, text("Xe hiện trên màn Xe 3D của đồng hồ.", 15, MUTED, false));
        LinearLayout choices = add(vehicle, new LinearLayout(this));
        String[] names = {"Xe máy", "Ô tô", "Taxi"};
        for (int i = 0; i < names.length; i++) {
            int choice = i;
            vehicles[i] = button(names[i], false, v -> { if (service != null) service.bluetooth.chooseVehicle(choice); });
            LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1);
            if (i > 0) place.leftMargin = dp(8);
            choices.addView(vehicles[i], place);
        }

        LinearLayout faces = card(page);
        add(faces, text("Mặt đồng hồ", 18, INK, true));
        dialDetail = add(faces, text("", 15, MUTED, false));
        String[] styles = {"Số lớn", "Kim cổ điển", "Vòng màu", "Ảnh của tôi"};
        LinearLayout row = null;
        for (int i = 0; i < styles.length; i++) {
            if (i % 2 == 0) row = add(faces, new LinearLayout(this));
            row.addView(dials[i] = dial(styles[i], i), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
            ((LinearLayout.LayoutParams) dials[i].getLayoutParams()).leftMargin = i % 2 == 0 ? 0 : dp(10);
        }
        add(faces, button("Chọn ảnh làm mặt đồng hồ", true, v -> choosePicture()));

        musicCard = card(page);
        add(musicCard, text("Màn nhạc chưa bật", 18, WAIT, true));
        add(musicCard, text("Android chỉ cho WayDial biết bài đang phát khi có quyền truy cập thông báo. WayDial không đọc thông báo nào.", 15, MUTED, false));
        add(musicCard, button("Mở cài đặt quyền", true, v -> allowMusic()));

        LinearLayout map = card(page);
        mapTitle = add(map, text("", 18, INK, true));
        mapDetail = add(map, text("", 15, MUTED, false));
        mapAction = add(map, button("", true, v -> {}));

        TextView hint = text("Vuốt trái hoặc phải trên đồng hồ để đổi màn: bản đồ, chỉ đường, xe 3D, đồng hồ, thời tiết, nhạc.", 14, MUTED, false);
        hint.setPadding(dp(4), dp(20), dp(4), 0);
        page.addView(hint);
        TextView credit = text("Bản đồ: OpenFreeMap © OpenMapTiles, dữ liệu © OpenStreetMap. Thời tiết: Open-Meteo.com (CC BY 4.0).", 12, MUTED, false);
        credit.setPadding(dp(4), dp(12), dp(4), 0);
        page.addView(credit);

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(PAGE);
        scroll.setFillViewport(true);
        scroll.setFitsSystemWindows(true);
        scroll.addView(page);
        setContentView(scroll);
        bound = bindService(new Intent(this, NavigationService.class), link, Context.BIND_AUTO_CREATE);
    }

    private String[] missing() {
        ArrayList<String> list = new ArrayList<>();
        if (!has(Manifest.permission.ACCESS_FINE_LOCATION)) {
            list.add(Manifest.permission.ACCESS_FINE_LOCATION);
            list.add(Manifest.permission.ACCESS_COARSE_LOCATION);
        }
        if (Build.VERSION.SDK_INT >= 31 && !hasBluetooth()) {
            list.add(Manifest.permission.BLUETOOTH_SCAN);
            list.add(Manifest.permission.BLUETOOTH_CONNECT);
        }
        if (Build.VERSION.SDK_INT >= 33 && !has(Manifest.permission.POST_NOTIFICATIONS))
            list.add(Manifest.permission.POST_NOTIFICATIONS);
        return list.toArray(new String[0]);
    }

    private boolean has(String permission) { return checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED; }
    private boolean hasBluetooth() {
        return Build.VERSION.SDK_INT < 31 || (has(Manifest.permission.BLUETOOTH_SCAN) && has(Manifest.permission.BLUETOOTH_CONNECT));
    }

    /** Asks for what is missing once, then lets the background service look after itself. */
    private void begin() {
        String[] missing = missing();
        if (missing.length > 0 && !asked) {
            asked = true;
            requestPermissions(missing, PERMISSIONS);
        } else if (service != null && hasBluetooth()) {
            try { NavigationService.run(this); }
            catch (RuntimeException denied) { android.util.Log.w("WayDial", "Background start refused", denied); }
        }
        changed();
    }

    @Override public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request == PERMISSIONS) begin();
    }

    @Override protected void onResume() {
        super.onResume();
        if (service != null) {
            service.attach(this);
            begin();
        }
        install();
    }

    @Override public void changed() {
        if (service == null || isDestroyed()) return;
        JSONObject screen = service.screen;
        String state = screen.optString("state", "idle");
        boolean ready = "ready".equals(state), updating = "updating".equals(state);
        boolean known = service.bluetooth.knowsScreen();
        boolean busy = "scanning".equals(state) || "connecting".equals(state) || "pairing".equals(state);

        watchTitle.setText(updating ? "Đang cập nhật đồng hồ" : ready ? "Đồng hồ đã kết nối"
            : known ? "Đang chờ đồng hồ" : "Chưa có đồng hồ");
        watchTitle.setTextColor(ready ? GOOD : INK);
        watchDetail.setText(!hasBluetooth() ? "Cần quyền Thiết bị ở gần để nối đồng hồ."
            : screen.optString("message", ""));
        int percent = service.bluetooth.updatePercent();
        progress.setVisibility(updating ? View.VISIBLE : View.GONE);
        progress.setIndeterminate(percent < 0);
        if (percent >= 0) progress.setProgress(percent);
        show(update, known && !updating);
        update.setEnabled(screen.optBoolean("canUpdate"));
        update.setAlpha(update.isEnabled() ? 1f : .45f);
        show(connect, !known && !updating && hasBluetooth());
        connect.setEnabled(!busy);
        connect.setText("scanning".equals(state) ? "Đang tìm…" : "Tìm đồng hồ");
        show(forget, known && !updating);
        for (int i = 0; i < vehicles.length; i++) {
            boolean chosen = i == service.bluetooth.vehicle();
            if (vehicles[i].isSelected() == chosen && vehicles[i].getTag() != null) continue;
            vehicles[i].setTag(chosen);
            vehicles[i].setSelected(chosen);
            vehicles[i].setTextColor(chosen ? PAGE : INK);
            vehicles[i].setBackground(face(chosen));
        }
        int dial = service.bluetooth.dial(), sent = service.bluetooth.picturePercent();
        for (int i = 0; i < dials.length; i++) {
            if (dials[i].getTag() != null && dials[i].isSelected() == (i == dial)) continue;
            dials[i].setTag(i);
            dials[i].setSelected(i == dial);
            GradientDrawable frame = shape(0xff243644, 16);
            if (i == dial) frame.setStroke(dp(3), ACCENT);
            dials[i].setBackground(frame);
        }
        dialDetail.setText(ready && !service.bluetooth.hasFaces() ? "Cập nhật phần mềm đồng hồ để dùng mặt mới."
            : sent < 0 ? "Chạm một mặt để đổi trên đồng hồ."
            : ready ? "Đang nạp ảnh vào đồng hồ: " + sent + "%" : "Ảnh sẽ được nạp khi đồng hồ kết nối.");
        show(musicCard, !Music.allowed(this));
        devices.removeAllViews();
        JSONArray found = screen.optJSONArray("devices");
        for (int i = 0; !known && found != null && i < found.length(); i++) {
            JSONObject item = found.optJSONObject(i);
            String address = item.optString("address");
            add(devices, button(item.optString("name") + " · " + address.substring(Math.max(0, address.length() - 5)), false,
                v -> { if (service != null) service.bluetooth.select(address); }));
        }
        if (updating) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        if (!has(Manifest.permission.ACCESS_FINE_LOCATION) || !hasBluetooth()) {
            map("Bản đồ chưa chạy", WAIT, "Cần quyền vị trí chính xác và Thiết bị ở gần để vẽ bản đồ quanh xe.",
                "Mở cài đặt quyền", v -> startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.fromParts("package", getPackageName(), null))));
        } else if (!service.running()) {
            map("Bản đồ đang tắt", WAIT, "Đồng hồ vẫn nhận chỉ đường từ Waze Mod, chỉ thiếu bản đồ.",
                "Bật lại", v -> begin());
        } else if (!service.waze.enabled()) {
            map("Thiếu đường xanh", WAIT, "Cho phép WayDial đọc hướng rẽ từ Waze Mod để vẽ đường xanh trên bản đồ.",
                "Kết nối Waze Mod", v -> { if (service != null) service.waze.choose(this); });
        } else if (!getSystemService(android.os.PowerManager.class).isIgnoringBatteryOptimizations(getPackageName())) {
            map("Bản đồ có thể bị tắt", WAIT, "Cho WayDial chạy nền không giới hạn pin, nếu không điện thoại có thể tắt app và đồng hồ mất bản đồ.",
                "Cho phép chạy nền", v -> {
                    try {
                        startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                            Uri.fromParts("package", getPackageName(), null)));
                    } catch (android.content.ActivityNotFoundException none) {
                        startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS));
                    }
                });
        } else if (service.sendsMap()) {
            map("Đang gửi bản đồ", GOOD, "Tự chạy ngầm. Bạn có thể đóng app này.", null, null);
        } else if (ready) {
            map("Đang chờ GPS", WAIT, "Bản đồ hiện khi điện thoại có vị trí. Ra chỗ thoáng nếu chờ lâu.", null, null);
        } else {
            map("Bản đồ sẵn sàng", INK, "Tự gửi khi đồng hồ kết nối. Bạn có thể đóng app này.", null, null);
        }
    }

    private void map(String title, int color, String detail, String action, View.OnClickListener click) {
        mapTitle.setText(title);
        mapTitle.setTextColor(color);
        mapDetail.setText(detail);
        show(mapAction, action != null);
        mapAction.setText(action);
        mapAction.setOnClickListener(click);
    }

    private void chooseFirmware() {
        Intent picker = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE);
        try { startActivityForResult(picker, FIRMWARE); }
        catch (android.content.ActivityNotFoundException none) { watchDetail.setText("Không mở được trình chọn tệp."); }
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == WazeLink.REQUEST) {
            if (service != null) service.waze.result(result == RESULT_OK);
            changed();
            return;
        }
        if (request == PICTURE) {
            if (result == RESULT_OK && data != null && data.getData() != null) usePicture(data.getData());
            return;
        }
        if (request != FIRMWARE || result != RESULT_OK || data == null || data.getData() == null) return;
        Uri chosen = data.getData();
        new Thread(() -> {
            byte[] image = null;
            try { image = FirmwarePackage.read(getContentResolver().openInputStream(chosen)); }
            catch (Exception invalid) { android.util.Log.w("WayDial", "Unusable update file", invalid); }
            byte[] read = image;
            runOnUiThread(() -> {
                if (isDestroyed()) return;
                if (read == null) {
                    if (service != null) service.bluetooth.firmwarePickerError("Tệp này không phải gói cập nhật WayDial (.mnav).");
                    return;
                }
                selected = read;
                install();
            });
        }, "WayDialFirmwareFile").start();
    }

    private LinearLayout dial(String name, int index) {
        LinearLayout view = column();
        view.setPadding(dp(10), dp(12), dp(10), dp(10));
        view.setGravity(Gravity.CENTER_HORIZONTAL);
        android.widget.ImageView picture = new android.widget.ImageView(this);
        picture.setImageResource(getResources().getIdentifier("face_" + index, "drawable", getPackageName()));
        picture.setClipToOutline(true);
        picture.setOutlineProvider(new android.view.ViewOutlineProvider() {
            @Override public void getOutline(View face, android.graphics.Outline outline) { outline.setOval(0, 0, face.getWidth(), face.getHeight()); }
        });
        view.addView(picture, new LinearLayout.LayoutParams(dp(112), dp(112)));
        if (index == WayDialBle.PHOTO) {
            photo = picture;
            showPhoto();
        }
        TextView label = add(view, text(name, 15, INK, false));
        label.setGravity(Gravity.CENTER);
        view.setContentDescription(name);
        view.setOnClickListener(v -> {
            if (index == WayDialBle.PHOTO && !photoFile().exists()) choosePicture();
            else if (service != null) service.bluetooth.chooseDial(index);
        });
        return view;
    }

    private java.io.File photoFile() { return new java.io.File(getFilesDir(), "face.png"); }

    private void showPhoto() {
        android.graphics.Bitmap own = android.graphics.BitmapFactory.decodeFile(photoFile().getPath());
        if (own != null) photo.setImageBitmap(own);
    }

    private void choosePicture() {
        Intent picker = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE);
        try { startActivityForResult(picker, PICTURE); }
        catch (android.content.ActivityNotFoundException none) { dialDetail.setText("Không mở được trình chọn ảnh."); }
    }

    /** Crops the middle of the picture to the screen's 240 pixels; only that copy is kept and sent. */
    private void usePicture(Uri chosen) {
        new Thread(() -> {
            boolean made = false;
            try {
                android.graphics.Bitmap small = WatchPicture.square(getContentResolver(), chosen);
                try (java.io.OutputStream out = new java.io.FileOutputStream(photoFile())) {
                    small.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, out);
                }
                try (java.io.OutputStream out = new java.io.FileOutputStream(new java.io.File(getFilesDir(), "face.z"))) {
                    out.write(WatchPicture.pack(small));
                }
                made = true;
            } catch (java.io.IOException | RuntimeException invalid) { android.util.Log.w("WayDial", "Unusable picture", invalid); }
            boolean usable = made;
            runOnUiThread(() -> {
                if (isDestroyed()) return;
                if (!usable) { dialDetail.setText("Không đọc được ảnh này. Hãy chọn ảnh khác."); return; }
                showPhoto();
                if (service != null) service.bluetooth.choosePicture();
            });
        }, "WayDialPicture").start();
    }

    private void allowMusic() {
        ComponentName access = new ComponentName(this, MusicListener.class);
        try {
            if (Build.VERSION.SDK_INT >= 30) {
                startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
                    .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, access.flattenToString()));
                return;
            }
        } catch (android.content.ActivityNotFoundException | SecurityException none) { /* The list below has it too. */ }
        startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS));
    }

    private void install() {
        if (service == null || selected == null) return;
        byte[] image = selected;
        selected = null;
        service.bluetooth.beginUpdate(image);
    }

    @Override protected void onDestroy() {
        if (service != null) service.detach(this);
        if (bound) unbindService(link);
        super.onDestroy();
    }

    private int dp(float value) { return Math.round(value * getResources().getDisplayMetrics().density); }
    private static void show(View view, boolean visible) { view.setVisibility(visible ? View.VISIBLE : View.GONE); }

    private LinearLayout column() {
        LinearLayout view = new LinearLayout(this);
        view.setOrientation(LinearLayout.VERTICAL);
        return view;
    }

    private LinearLayout card(LinearLayout page) {
        LinearLayout view = column();
        view.setBackground(shape(CARD, 20));
        view.setPadding(dp(18), dp(18), dp(18), dp(18));
        LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        place.topMargin = dp(18);
        page.addView(view, place);
        return view;
    }

    private GradientDrawable shape(int color, float radius) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(color);
        shape.setCornerRadius(dp(radius));
        return shape;
    }

    private TextView text(String value, int size, int color, boolean bold) {
        TextView view = new TextView(this);
        view.setText(value);
        view.setTextSize(size);
        view.setTextColor(color);
        if (bold) view.setTypeface(Typeface.DEFAULT_BOLD);
        view.setLineSpacing(0, 1.15f);
        return view;
    }

    private android.graphics.drawable.Drawable face(boolean main) {
        return new android.graphics.drawable.RippleDrawable(
            ColorStateList.valueOf(Color.argb(60, 255, 255, 255)), shape(main ? ACCENT : 0xff243644, 14), null);
    }

    private Button button(String label, boolean main, View.OnClickListener click) {
        Button view = new Button(this);
        view.setText(label);
        view.setAllCaps(false);
        view.setTextSize(16);
        view.setGravity(Gravity.CENTER);
        view.setTextColor(main ? PAGE : INK);
        view.setStateListAnimator(null);
        view.setBackground(face(main));
        view.setMinHeight(dp(50));
        view.setOnClickListener(click);
        return view;
    }

    private static <T extends View> T add(LinearLayout parent, T view) {
        LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        if (parent.getChildCount() > 0) place.topMargin = Math.round(10 * parent.getResources().getDisplayMetrics().density);
        parent.addView(view, place);
        return view;
    }
}
