package org.foundationlibrary.reader

import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import androidx.work.ForegroundInfo
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * REM-021.6: on the A54 a job restarted after its process was killed was
 * refused its foreground service, posted its progress anyway as an ongoing
 * notification, and left it, clock running, after the work had ended.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class JobNoticeTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val manager = context.getSystemService(NotificationManager::class.java)

    @Before
    fun setUp() {
        shadowOf(context as Application)
            .grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        FolderImportRun.resetForTest()
    }

    private fun shown(): List<Notification> = shadowOf(manager).allNotifications

    private fun ongoing() = shown().count { it.flags and Notification.FLAG_ONGOING_EVENT != 0 }

    private val refused: suspend (ForegroundInfo) -> Unit = {
        throw IllegalStateException("startForegroundService() not allowed")
    }

    /** What WorkManager does: the foreground service posts its notification. */
    private val granted: suspend (ForegroundInfo) -> Unit = {
        manager.notify(it.notificationId, it.notification)
    }

    @Test
    fun aRefusedForegroundStartNeverLeavesAnOngoingNotification(): Unit = runBlocking {
        val notice = JobNotice(context, updating = false, enter = refused)
        notice.start()
        notice.progress("Finishing: preparing search (step 471)", stopped = false)
        assertEquals("while running", 0, ongoing())
        notice.end()
        assertEquals("after the end", 0, shown().size)
    }

    @Test
    fun theNotificationGoesWhenTheWorkEnds(): Unit = runBlocking {
        val notice = JobNotice(context, updating = false, enter = granted)
        notice.start()
        notice.progress("Installing 1 of 2: a.wpack…", stopped = false)
        assertEquals(1, shown().size)
        notice.end()
        assertEquals(0, shown().size)
    }

    @Test
    fun aStoppedWorkerDoesNotPostItsNotificationAgain(): Unit = runBlocking {
        val notice = JobNotice(context, updating = false, enter = granted)
        notice.start()
        // The system has ended the foreground service and removed its notice.
        manager.cancelAll()
        notice.progress("Finishing: preparing search (step 2)", stopped = true)
        assertEquals(0, shown().size)
    }

    @Test
    fun aRefusedJobAsksAgainWhenTheAppIsShown(): Unit = runBlocking {
        var allowed = false
        val notice = JobNotice(context, updating = false) {
            if (allowed) granted(it) else refused(it)
        }
        notice.start()
        notice.progress("Installing 1 of 2: a.wpack…", stopped = false)
        val told = shown().single()
        assertEquals(0, told.flags and Notification.FLAG_ONGOING_EVENT)
        assertEquals(context.getString(R.string.job_restricted), text(told))

        allowed = true
        notice.retry()

        assertEquals(1, ongoing())
        assertEquals("Installing 1 of 2: a.wpack…", text(shown().single()))
        notice.end()
        assertEquals(0, shown().size)
    }

    // A job that only has the merge left: in a new process nothing has said
    // yet that it is finishing, and the record on disk is all there is.
    @Test
    fun aRefusedFinishingJobSaysItIsFinishing(): Unit = runBlocking {
        JobNotice(context, updating = false, finishing = true, enter = refused).start()
        val told = shown().single()
        assertEquals(context.getString(R.string.finishing_title), title(told))
        assertEquals(context.getString(R.string.job_restricted), text(told))
    }

    @Test
    fun aRestartedFinishingJobNeverSaysItIsInstalling(): Unit = runBlocking {
        val notice = JobNotice(context, updating = true, finishing = true, enter = granted)
        notice.start()
        val first = shown().single()
        assertEquals(context.getString(R.string.finishing_title), title(first))
        assertEquals(context.getString(R.string.finishing_notice_start), text(first))
        notice.end()
    }

    private fun text(notice: Notification) =
        notice.extras.getCharSequence(Notification.EXTRA_TEXT).toString()

    private fun title(notice: Notification) =
        notice.extras.getCharSequence(Notification.EXTRA_TITLE).toString()
}
