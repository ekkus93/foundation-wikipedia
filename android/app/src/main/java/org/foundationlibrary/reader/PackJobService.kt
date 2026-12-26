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

/** WorkManager's foreground service, as this app runs it. */
@SuppressLint("RestrictedApi")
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
        super.startForeground(notificationId, notificationType, notification)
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
