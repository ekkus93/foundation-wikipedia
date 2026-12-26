package org.foundationlibrary.reader

import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.content.pm.ServiceInfo
import androidx.test.core.app.ApplicationProvider
import androidx.work.impl.foreground.SystemForegroundService
import androidx.work.testing.WorkManagerTestInitHelper
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * REM-021.6: on the A54 a job restarted after its process was killed was told
 * its six hours of `dataSync` were used up, 11 ms after it started. Android
 * (15 to 17) adds the whole uptime of the phone to the app's `dataSync` time
 * when startForeground is called again, app in front, on a service already in
 * the foreground, which WorkManager does on every setForeground.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PackJobServiceTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val manager = context.getSystemService(NotificationManager::class.java)
    private lateinit var service: PackJobService
    private var type = 0

    private val dataSync = ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(context)
        service = Robolectric.buildService(PackJobService::class.java).create().get()
        service.currentType = { type }
    }

    private fun notice(text: String): Notification =
        Notification.Builder(context, "pack-import").setContentText(text).build()

    private fun asForeground() =
        shadowOf(service).lastForegroundNotification?.extras?.getString(Notification.EXTRA_TEXT)

    private fun posted() =
        shadowOf(manager).getNotification(2001)?.extras?.getString(Notification.EXTRA_TEXT)

    @Test
    fun aRunningForegroundServiceIsNotStartedAgain() {
        service.startForeground(2001, dataSync, notice("first"))
        assertEquals("first", asForeground())
        type = dataSync

        service.startForeground(2001, dataSync, notice("second"))

        assertEquals("the platform is not called again", "first", asForeground())
        assertEquals("the notice still changes", "second", posted())
    }

    @Test
    fun aServiceThatLeftTheForegroundIsStartedAgain() {
        service.startForeground(2001, dataSync, notice("first"))
        type = 0
        service.startForeground(2001, dataSync, notice("second"))
        assertEquals("second", asForeground())
    }

    @Test
    fun androidIsGivenThisServiceForWorkManagers() {
        val factory = PackJobComponents()
        val made = factory.instantiateService(
            javaClass.classLoader!!,
            SystemForegroundService::class.java.name,
            null,
        )
        assertTrue(made is PackJobService)
        assertEquals(
            PackJobComponents::class.java.name,
            context.applicationInfo.appComponentFactory,
        )
    }
}
