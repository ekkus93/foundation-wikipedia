package org.foundationlibrary.reader

import android.annotation.SuppressLint
import android.app.Notification
import android.app.Service
import android.content.Intent
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.annotation.VisibleForTesting
import androidx.core.app.CoreComponentFactory
import androidx.work.impl.foreground.SystemForegroundService

/**
 * WorkManager's foreground service, started in the foreground once: while it
 * is there, a further startForeground only replaces its notification.
 *
 * Android 15 to 17 limit `dataSync` services to six hours a day and keep the
 * count in ActiveServices. startForeground on a service already in the
 * foreground, with the app in front, resets the count and then adds the time
 * since the phone started to it (maybeUpdateFgsTrackingLocked). WorkManager
 * calls it twice for every setForeground. After a phone had been up for six
 * hours, a job restarted in the background was therefore told its time was
 * used up the moment it started, and stopped (REM-021.6, twice on the A54).
 */
// MissingPermission: without the notification permission notify posts nothing.
@SuppressLint("RestrictedApi", "MissingPermission")
class PackJobService : SystemForegroundService() {
    /** The type this service is in the foreground with now; 0 when it is not. */
    @VisibleForTesting
    internal var currentType: () -> Int = {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) foregroundServiceType else 0
    }

    override fun startForeground(
        notificationId: Int,
        notificationType: Int,
        notification: Notification,
    ) {
        if (notificationType != 0 && currentType() == notificationType) {
            notify(notificationId, notification)
        } else {
            super.startForeground(notificationId, notificationType, notification)
        }
    }
}

/**
 * Puts [PackJobService] where Android is asked for WorkManager's service:
 * WorkManager names its own class in every intent it sends.
 */
@RequiresApi(Build.VERSION_CODES.P)
@SuppressLint("RestrictedApi")
class PackJobComponents : CoreComponentFactory() {
    override fun instantiateService(cl: ClassLoader, className: String, intent: Intent?): Service =
        if (className == SystemForegroundService::class.java.name) {
            PackJobService()
        } else {
            super.instantiateService(cl, className, intent)
        }
}
