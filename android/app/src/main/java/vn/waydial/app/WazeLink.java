package vn.waydial.app;

import android.content.*;
import android.os.*;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.pm.PackageManager;
import android.graphics.drawable.Drawable;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.TextView;
import android.widget.Toast;
import com.wazemod.api.IWazeModData;
import com.wazemod.api.IWazeModListener;
import java.util.ArrayList;

/**
 * The next turn from Waze Mod's Data API v1, to draw its road. Speed limits and alerts go from
 * Waze Mod to the screen directly; here they only feed a watch on the wrist. Permission is always requested by the rider.
 */
final class WazeLink {
    static final int REQUEST=108;
    private static final String ACTION="com.wazemod.api.action.";
    private static final String PREF="waze_link";
    private static final String HOST="approved_host";
    private final Context context;
    private final Handler main=new Handler(Looper.getMainLooper());
    private String pending, host;
    private Session session;
    /** Gets each accepted snapshot and the time Waze Mod made it. */
    interface Reader { void read(Bundle snapshot, long at); }
    Reader reader;
    private long timestamp=-1;
    private int turn, turnMeters;
    /** Names of the fields Waze Mod sends, never their values, to notice new ones. */
    private String fields="";

    WazeLink(Context context) { this.context=context; }
    void restore() {
        host=context.getSharedPreferences(PREF,Context.MODE_PRIVATE).getString(HOST,null);
    }
    boolean enabled() { return host!=null; }
    String fields() { return fields; }
    private void toast(String s) { Toast.makeText(context,s,Toast.LENGTH_LONG).show(); }

    void choose(Activity activity) {
        ArrayList<String> names=new ArrayList<>();
        if (Build.VERSION.SDK_INT>=29) {
            for (android.content.pm.ResolveInfo r : context.getPackageManager()
                    .queryIntentServices(new Intent(ACTION+"BIND"),0)) {
                if (r.serviceInfo!=null && r.serviceInfo.exported && !names.contains(r.serviceInfo.packageName))
                    names.add(r.serviceInfo.packageName);
            }
        }
        if (names.isEmpty()) {
            toast("Chưa tìm thấy Waze Mod V14 trở lên trên máy này.");
            return;
        }
        new AlertDialog.Builder(activity).setTitle("Chọn Waze Mod đang dùng")
            .setAdapter(logos(activity,names), (dialog,which)->{
                pending=names.get(which);
                try {
                    activity.startActivityForResult(new Intent(ACTION+"REQUEST_ACCESS").setPackage(pending),REQUEST);
                } catch (ActivityNotFoundException | SecurityException e) {
                    pending=null;
                    toast("Không mở được yêu cầu cấp quyền của Waze Mod.");
                }
            }).setNegativeButton("Hủy",null).show();
    }

    /** Each app by its logo and name; the package name only tells two of the same name apart. */
    private static ArrayAdapter<String> logos(Activity activity, ArrayList<String> names) {
        PackageManager packages=activity.getPackageManager();
        ArrayList<String> labels=new ArrayList<>();
        for (String name : names) {
            String label=name;
            try { label=packages.getApplicationLabel(packages.getApplicationInfo(name,0)).toString(); }
            catch (PackageManager.NameNotFoundException removed) {}
            labels.add(label);
        }
        float dp=activity.getResources().getDisplayMetrics().density;
        return new ArrayAdapter<String>(activity,android.R.layout.simple_list_item_1,names) {
            @Override public View getView(int position, View old, ViewGroup parent) {
                TextView row=(TextView)super.getView(position,old,parent);
                String label=labels.get(position);
                boolean twin=java.util.Collections.frequency(labels,label)>1;
                row.setText(twin ? label+"\n"+names.get(position) : label);
                Drawable logo;
                try { logo=packages.getApplicationIcon(names.get(position)); }
                catch (PackageManager.NameNotFoundException removed) { logo=packages.getDefaultActivityIcon(); }
                logo.setBounds(0,0,(int)(48*dp),(int)(48*dp));
                row.setCompoundDrawablesRelative(logo,null,null,null);
                row.setCompoundDrawablePadding((int)(16*dp));
                row.setPaddingRelative((int)(24*dp),(int)(12*dp),(int)(24*dp),(int)(12*dp));
                return row;
            }
        };
    }

    void result(boolean ok) {
        host=ok ? pending : null;
        pending=null;
        context.getSharedPreferences(PREF,Context.MODE_PRIVATE).edit().putString(HOST,host).apply();
        if (host!=null) toast("Đã kết nối Waze Mod.");
    }

    void disable() {
        context.getSharedPreferences(PREF,Context.MODE_PRIVATE).edit().remove(HOST).apply();
        host=pending=null;
        sync(false);
    }
    void sync(boolean riding) {
        if (!riding || host==null) {
            Session old=session;
            session=null;
            clear();
            if (old!=null) old.close();
        } else if (session==null) {
            session=new Session();
            try {
                session.bound=context.bindService(new Intent(ACTION+"BIND").setPackage(host),
                    session,Context.BIND_AUTO_CREATE);
            } catch (SecurityException denied) { session.fail("bind", denied); return; }
            if (!session.bound) session.retry("bind", null);
        } else {
            session.refreshIfQuiet();
        }
    }

    private void clear() { timestamp=-1; turn=0; }
    boolean fresh(long now) { return timestamp>=0 && timestamp<=now && now-timestamp<=3000; }
    /** Next turn of the Waze route as a Data API code, 0 without one. */
    int turn(long now) { return fresh(now) ? turn : 0; }
    /** Metres to that turn, less what was ridden since Waze measured them. */
    int turnMeters(long now, double metersPerSecond) {
        return (int)Math.max(0, Math.round(turnMeters-metersPerSecond*(now-timestamp)/1000));
    }

    void receive(Bundle b) {
        if (b==null) { clear(); return; }
        fields=b.keySet().toString();
        long at=b.getLong("timestamp",-1);
        if (at<timestamp || at<0 || at>SystemClock.elapsedRealtime()) return;
        timestamp=at;
        int meters=b.getInt("turn_distance_m",-1);
        turn=b.getBoolean("navigating") && meters>=0 && meters<=2000000 ? b.getInt("turn") : 0;
        turnMeters=meters;
        if (reader!=null) reader.read(b,at);
    }

    private final class Session implements ServiceConnection {
        boolean bound;
        IWazeModData api;
        private long lastRequest=-1;
        private boolean reading;
        // Updates are change-driven. When parked, refresh a quiet stream before
        // expiry. Never replace a provider timestamp with the time of receipt.
        void refreshIfQuiet() {
            long now=SystemClock.elapsedRealtime();
            if (api==null || reading || now-timestamp<1350 || now-lastRequest<1350) return;
            IWazeModData current=api;
            lastRequest=now;
            reading=true;
            new Thread(()->{
                try {
                    Bundle snapshot=current.getSnapshot();
                    main.post(()->{
                        reading=false;
                        if (session==this && api==current && snapshot!=null) accept(snapshot);
                    });
                } catch (RemoteException | RuntimeException error) {
                    main.post(()->{
                        reading=false;
                        if (session==this && api==current) {
                            if (error instanceof SecurityException) fail("snapshot", error);
                            else clear();
                        }
                    });
                }
            },"WayDial-WazeSnapshot").start();
        }
        private final IWazeModListener listener=new IWazeModListener.Stub() {
            public void onUpdate(Bundle snapshot) {
                main.post(()->{ if (session==Session.this && api!=null) accept(snapshot); });
            }
            public void onRevoked() { main.post(()->fail("revoked", null)); }
        };
        void accept(Bundle snapshot) {
            try { receive(snapshot); } catch (RuntimeException invalid) { clear(); }
        }
        public void onServiceConnected(ComponentName name, IBinder binder) {
            if (session!=this) return;
            try {
                api=IWazeModData.Stub.asInterface(binder);
                if (api.getApiVersion()<1) { fail("version", null); return; }
                lastRequest=SystemClock.elapsedRealtime();
                accept(api.getSnapshot());
                api.registerListener(listener);
            } catch (SecurityException denied) { fail("connect", denied); }
            catch (RemoteException | RuntimeException error) { retry("connect", error); }
        }
        public void onServiceDisconnected(ComponentName name) {
            if (session==this) { api=null; clear(); }
        }
        public void onNullBinding(ComponentName name) { fail("null binding", null); }
        // Waze Mod was updated or restarted: bind again at the next tick, the permission stands.
        public void onBindingDied(ComponentName name) { if (session==this) sync(false); }
        /** Waze Mod was starting or closing: bind again at the next tick, the permission stands. */
        void retry(String step, Exception error) {
            Log.w("WayDial", "Waze link retry: " + step, error);
            if (session==this) sync(false);
        }
        /** Waze Mod said no: only the user can allow it again. */
        void fail(String step, Exception error) {
            Log.w("WayDial", "Waze link refused: " + step, error);
            if (session==this) {
                disable();
                toast("Waze Mod đã ngắt quyền. Mở WayDial để kết nối lại.");
            }
        }
        void close() {
            if (api!=null) try { api.unregisterListener(listener); } catch (RemoteException | RuntimeException ignored) {}
            api=null;
            if (bound) context.unbindService(this);
        }
    }
}
