package org.foundationlibrary.reader

import android.content.Intent
import androidx.activity.ComponentActivity
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.work.impl.foreground.SystemForegroundService
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** REM-021.6: Android really is given this app's subclass of WorkManager's service. */
@RunWith(AndroidJUnit4::class)
class PackJobServiceTest {
    @Test
    fun workManagersServiceIsTheAppsSubclass() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val intent = Intent(context, SystemForegroundService::class.java)
        // In front, so that the service may be started.
        ActivityScenario.launch(ComponentActivity::class.java).use {
            context.startService(intent)
            var service: SystemForegroundService? = null
            val deadline = System.currentTimeMillis() + 10_000
            while (service == null && System.currentTimeMillis() < deadline) {
                Thread.sleep(50)
                service = SystemForegroundService.getInstance()
            }
            assertTrue("$service", service is PackJobService)
            context.stopService(intent)
        }
    }
}
