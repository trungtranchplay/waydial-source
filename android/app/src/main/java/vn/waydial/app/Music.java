package vn.waydial.app;

import android.content.ComponentName;
import android.content.Context;
import android.media.MediaMetadata;
import android.media.session.MediaController;
import android.media.session.MediaSessionManager;
import android.media.session.PlaybackState;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.Log;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.List;
import java.util.function.Consumer;

/** The song playing on the phone, for the screen, and the screen's buttons for the player. */
final class Music {
    private static final int BACK = 1, PLAY = 2, NEXT = 3, QUIETER = 4, LOUDER = 5, REPEAT = 6;
    private static final int PLAYING = 1, REPEATS = 2, SEEKS = 4;
    private final Context context;
    private final Consumer<byte[]> send;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ComponentName access;
    private final MediaSessionManager sessions;
    private final Runnable loop = this::loop;
    private final MediaSessionManager.OnActiveSessionsChangedListener changed = this::pick;
    private final MediaController.Callback events = new MediaController.Callback() {
        @Override public void onPlaybackStateChanged(PlaybackState state) { repick(); }
        @Override public void onMetadataChanged(MediaMetadata song) { refresh(); }
        @Override public void onAudioInfoChanged(MediaController.PlaybackInfo info) { refresh(); }
        @Override public void onSessionDestroyed() { repick(); }
    };
    private boolean following, repeat;
    private MediaController player;
    /** What the screen was told last: the message without its position, and where the song then was. */
    private byte[] told;
    private long toldPosition, toldAt;

    Music(Context context, Consumer<byte[]> send) {
        this.context = context;
        this.send = send;
        access = new ComponentName(context, MusicListener.class);
        sessions = context.getSystemService(MediaSessionManager.class);
    }

    static boolean allowed(Context context) {
        String list = Settings.Secure.getString(context.getContentResolver(), "enabled_notification_listeners");
        if (list != null) for (String entry : list.split(":")) {
            ComponentName name = ComponentName.unflattenFromString(entry);
            if (name != null && name.getPackageName().equals(context.getPackageName())) return true;
        }
        return false;
    }

    /** Called about once a second while the screen is connected. */
    void tick() {
        if (!following && allowed(context)) {
            try {
                sessions.addOnActiveSessionsChangedListener(changed, access, main);
                following = true;
                repick();
            } catch (SecurityException denied) { Log.w("WayDial", "No access to the player", denied); }
        }
        refresh();
    }

    void stop() {
        if (following) sessions.removeOnActiveSessionsChangedListener(changed);
        following = repeat = false;
        use(null);
        told = null;
    }

    private void repick() {
        if (!following) return;
        try { pick(sessions.getActiveSessions(access)); }
        catch (SecurityException denied) {
            Log.w("WayDial", "Access to the player was taken back", denied);
            stop();
        }
    }

    private void pick(List<MediaController> list) {
        MediaController best = null;
        if (list != null) for (MediaController next : list) {
            if (next.getMetadata() == null) continue;
            if (best == null || (!playing(best) && playing(next))) best = next;
        }
        // A paused player stays while another one is not playing either.
        if (player != null && best != null && !playing(best)) for (MediaController next : list)
            if (next.getSessionToken().equals(player.getSessionToken()) && next.getMetadata() != null) best = next;
        if (player == null || best == null || !player.getSessionToken().equals(best.getSessionToken())) use(best);
        refresh();
    }

    private void use(MediaController next) {
        if (player != null) player.unregisterCallback(events);
        player = next;
        if (player != null) player.registerCallback(events, main);
        main.removeCallbacks(loop);
    }

    private static boolean playing(MediaController player) {
        PlaybackState state = player.getPlaybackState();
        return state != null && state.getState() == PlaybackState.STATE_PLAYING;
    }

    private static long duration(MediaController player) {
        MediaMetadata song = player.getMetadata();
        return song == null ? 0 : Math.max(0, song.getLong(MediaMetadata.METADATA_KEY_DURATION));
    }

    /** Milliseconds into the song now: players report it only when something changes. */
    private static long position(MediaController player) {
        PlaybackState state = player.getPlaybackState();
        if (state == null) return 0;
        long at = state.getPosition();
        if (state.getState() == PlaybackState.STATE_PLAYING && state.getLastPositionUpdateTime() > 0)
            at += (long) ((SystemClock.elapsedRealtime() - state.getLastPositionUpdateTime()) * state.getPlaybackSpeed());
        long end = duration(player);
        return Math.max(0, end > 0 ? Math.min(at, end) : at);
    }

    private static boolean seeks(MediaController player) {
        PlaybackState state = player.getPlaybackState();
        return state != null && (state.getActions() & PlaybackState.ACTION_SEEK_TO) != 0 && duration(player) > 5000;
    }

    private static String text(MediaMetadata song, String... keys) {
        for (String key : keys) {
            CharSequence value = song.getText(key);
            if (value != null && value.length() > 0) return value.toString();
        }
        return "";
    }

    private void refresh() {
        if (!following) return;
        MediaController now = player;
        MediaMetadata song = now == null ? null : now.getMetadata();
        long at = SystemClock.elapsedRealtime();
        if (song == null) {
            if (told == null || told.length > 1) send.accept(told = new byte[] {3});
            return;
        }
        MediaController.PlaybackInfo sound = now.getPlaybackInfo();
        int volume = sound == null || sound.getMaxVolume() <= 0 ? 0 : sound.getCurrentVolume() * 100 / sound.getMaxVolume();
        boolean playing = playing(now);
        long position = position(now);
        ByteBuffer out = ByteBuffer.allocate(300).order(ByteOrder.LITTLE_ENDIAN);
        out.put((byte) 3).put((byte) ((playing ? PLAYING : 0) | (repeat ? REPEATS : 0) | (seeks(now) ? SEEKS : 0)))
            .put((byte) volume).putInt(0).putInt((int) (duration(now) / 1000));
        Extras.put(out, text(song, MediaMetadata.METADATA_KEY_DISPLAY_TITLE, MediaMetadata.METADATA_KEY_TITLE));
        Extras.put(out, text(song, MediaMetadata.METADATA_KEY_ARTIST, MediaMetadata.METADATA_KEY_ALBUM_ARTIST,
            MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE));
        byte[] message = Arrays.copyOf(out.array(), out.position());
        long expected = toldPosition + (playing ? at - toldAt : 0);
        if (Arrays.equals(message, told) && Math.abs(expected - position) < 2000) return;
        told = message.clone();
        toldPosition = position;
        toldAt = at;
        out.putInt(3, (int) (position / 1000));
        send.accept(Arrays.copyOf(out.array(), message.length));
        main.removeCallbacks(loop);
        if (repeat && playing) loop();
    }

    /** Android has no common repeat command, so go back to the start just before the end. */
    private void loop() {
        main.removeCallbacks(loop);
        if (!repeat || player == null || !playing(player) || !seeks(player)) return;
        long left = duration(player) - position(player);
        if (left <= 900) {
            player.getTransportControls().seekTo(0);
            main.postDelayed(loop, 3000);
        } else main.postDelayed(loop, Math.max(100, left - 700));
    }

    void tap(int code) {
        if (player == null) return;
        MediaController.TransportControls controls = player.getTransportControls();
        switch (code) {
            case BACK: controls.skipToPrevious(); break;
            case PLAY: if (playing(player)) controls.pause(); else controls.play(); break;
            case NEXT: controls.skipToNext(); break;
            case QUIETER: player.adjustVolume(android.media.AudioManager.ADJUST_LOWER, 0); break;
            case LOUDER: player.adjustVolume(android.media.AudioManager.ADJUST_RAISE, 0); break;
            case REPEAT:
                repeat = !repeat && seeks(player);
                loop();
                break;
            default: return;
        }
        refresh();
        // Volume has no event of its own on every phone.
        main.postDelayed(this::refresh, 250);
    }

    String diagnostic() { return "music=" + (!following ? "off" : player == null ? "none" : playing(player) ? "playing" : "paused") + " repeat=" + repeat; }
}
