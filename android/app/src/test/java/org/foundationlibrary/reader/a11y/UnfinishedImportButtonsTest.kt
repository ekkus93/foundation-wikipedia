package org.foundationlibrary.reader.a11y

import android.app.Application
import android.net.Uri
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.foundationlibrary.reader.FolderImportControls
import org.foundationlibrary.reader.FolderImportRun
import org.foundationlibrary.reader.FolderPackFile
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** REM-009.3: the buttons shown for a folder import that did not finish. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class UnfinishedImportButtonsTest {
    @get:Rule
    val compose = createComposeRule()

    private var retries = 0
    private var retriesOfFailed = 0
    private var forgets = 0

    private val unfinished = FolderImportRun.State(unfinished = true)

    private fun show(run: FolderImportRun.State, ready: Boolean = true, busy: Boolean = false) {
        compose.setContent {
            // As in the offline packs section, which lays them out in a column.
            AppTheme { Column {
                FolderImportControls(
                    run = run, libraryReady = ready, busy = busy,
                    onRetryFailed = { retriesOfFailed++ },
                    onRetry = { retries++ },
                    onForget = { forgets++ },
                )
            } }
        }
    }

    @Test
    fun anUnfinishedImportOffersToTryAgain() {
        show(unfinished)
        compose.onNodeWithText("Try the import again").assertIsEnabled().performClick()
        assertEquals(1, retries)
        assertEquals(0, forgets)
    }

    @Test
    fun anUnfinishedImportCanBeForgotten() {
        show(unfinished)
        compose.onNodeWithText("Forget this import").assertIsEnabled().performClick()
        assertEquals(1, forgets)
        assertEquals(0, retries)
    }

    @Test
    fun neitherButtonIsShownWhenNothingIsUnfinished() {
        show(FolderImportRun.State())
        compose.onNodeWithText("Try the import again").assertDoesNotExist()
        compose.onNodeWithText("Forget this import").assertDoesNotExist()
    }

    @Test
    fun neitherButtonIsShownWhileTheImportRuns() {
        show(unfinished.copy(running = true))
        compose.onNodeWithText("Try the import again").assertDoesNotExist()
        compose.onNodeWithText("Forget this import").assertDoesNotExist()
    }

    @Test
    fun tryingAgainWaitsForTheLibraryButForgettingDoesNot() {
        show(unfinished, ready = false)
        compose.onNodeWithText("Try the import again").assertIsNotEnabled()
        compose.onNodeWithText("Forget this import").assertIsEnabled()
    }

    @Test
    fun bothWaitWhileAnotherInstallIsBusy() {
        show(unfinished, busy = true)
        compose.onNodeWithText("Try the import again").assertIsNotEnabled()
        compose.onNodeWithText("Forget this import").assertIsNotEnabled()
    }

    @Test
    fun failedPacksAreRetriedByNameAndTheImportCanStillBeForgotten() {
        val file = FolderPackFile("enwiki-cs-01.wpack") { null }
        show(unfinished.copy(failed = listOf(file), failedTree = Uri.parse("content://tree/x")))
        compose.onNodeWithText("Try the import again").assertDoesNotExist()
        compose.onNodeWithText("Retry the failed pack").assertIsEnabled().performClick()
        assertEquals(1, retriesOfFailed)
        compose.onNodeWithText("Forget this import").performClick()
        assertEquals(1, forgets)
    }
}
