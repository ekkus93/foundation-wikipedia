package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import androidx.work.Configuration
import androidx.work.CoroutineWorker
import androidx.work.ListenableWorker
import androidx.work.WorkerFactory
import androidx.work.WorkerParameters
import androidx.work.testing.WorkManagerTestInitHelper
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.SearchMergeSchedule
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * REM-021.6: the merge after a batch is part of the job. On the A54 it ran
 * for 11.5 minutes after the screen said the packs were installed.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class FolderImportFinishingTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val mergeStarted = CountDownLatch(1)
    private val mergeMayEnd = CountDownLatch(1)
    private lateinit var installer: FakeInstaller
    private lateinit var folder: File
    private val names = listOf("a.wpack", "b.wpack")

    private class Idle(context: Context, params: WorkerParameters) :
        CoroutineWorker(context, params) {
        override suspend fun doWork() = Result.success()
    }

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(
            context,
            Configuration.Builder()
                .setWorkerFactory(object : WorkerFactory() {
                    override fun createWorker(
                        appContext: Context,
                        workerClassName: String,
                        workerParameters: WorkerParameters,
                    ): ListenableWorker = Idle(appContext, workerParameters)
                })
                .build(),
        )
        context.filesDir.mkdirs()
        folder = File(context.cacheDir, "card").apply { deleteRecursively(); mkdirs() }
        for (name in names) File(folder, name).writeBytes(packBytes(name.substringBefore('.')))
        installer = FakeInstaller(File(context.cacheDir, "library").apply { deleteRecursively() })
        installer.merges = SearchMergeSchedule(scope, 20) {
            mergeStarted.countDown()
            mergeMayEnd.await(20, TimeUnit.SECONDS)
        }
        PendingImport.clear(context)
        FolderImportRun.resetForTest()
    }

    @After
    fun tearDown() {
        mergeMayEnd.countDown()
        scope.cancel()
        PendingImport.clear(context)
        FolderImportRun.resetForTest()
    }

    @Test
    fun theImportIsNotDoneWhileTheFinalMergeRuns(): Unit = runBlocking {
        PendingImport.write(context, PendingImport(Uri.fromFile(folder), names))
        val run = scope.async {
            FolderImportRun.run(context, installer, PendingImport.read(context)!!, { false }) {}
        }
        assertTrue("the merge starts", mergeStarted.await(10, TimeUnit.SECONDS))
        Thread.sleep(200)

        val during = FolderImportRun.state.value
        assertTrue("still running: $during", during.running)
        assertFalse("$during", during.message.orEmpty().contains("Installed"))
        assertEquals(0, during.finished)

        mergeMayEnd.countDown()
        assertTrue(run.await())
        val done = FolderImportRun.state.value
        assertFalse(done.running)
        assertEquals(1, done.finished)
        assertTrue(done.message!!, done.message!!.startsWith("Installed 2 packs."))
    }
}
