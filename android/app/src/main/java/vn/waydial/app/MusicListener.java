package vn.waydial.app;

import android.service.notification.NotificationListenerService;

/**
 * Android lets an app see which song is playing only while it holds notification access. This class
 * is what the rider allows; it reads no notification.
 */
public final class MusicListener extends NotificationListenerService {}
