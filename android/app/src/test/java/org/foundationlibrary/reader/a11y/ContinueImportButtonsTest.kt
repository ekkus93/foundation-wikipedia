package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.foundationlibrary.reader.FolderImportControls
import org.foundationlibrary.reader.FolderImportRun
import org.foundationlibrary.reader.ResultCard
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** REM-021: the buttons for a folder import the person stopped. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ContinueImportButtonsTest {
    @get:Rule
    val compose = createComposeRule()

    private var continued = 0
    private var dismissed = 0
    private var chosen = 0

    private fun card(onContinue: (() -> Unit)?, ready: Boolean = true) {
        compose.setContent {
            AppTheme {
                ResultCard(
                    "Stopped; 2 packs were not tried.",
                    error = false,
                    onDismiss = { dismissed++ },
                    onContinue = onContinue,
                    continueEnabled = ready,
                )
            }
        }
    }

    private fun controls(run: FolderImportRun.State) {
        compose.setContent {
            AppTheme { Column {
                FolderImportControls(
                    run = run, libraryReady = true, busy = false,
                    onRetryFailed = {},
                    onRetry = { continued++ },
                    onForget = {},
                    onChooseAgain = { chosen++ },
                )
            } }
        }
    }

    @Test
    fun aStoppedSummaryOffersContinueBesideDismiss() {
        card(onContinue = { continued++ })
        compose.onNodeWithText("Continue").assertIsEnabled().performClick()
        compose.onNodeWithText("Dismiss").performClick()
        assertEquals(1, continued)
        assertEquals(1, dismissed)
    }

    @Test
    fun continueWaitsForTheLibrary() {
        card(onContinue = {}, ready = false)
        compose.onNodeWithText("Continue").assertIsNotEnabled()
        compose.onNodeWithText("Dismiss").assertIsEnabled()
    }

    @Test
    fun anyOtherSummaryHasOnlyDismiss() {
        card(onContinue = null)
        compose.onNodeWithText("Continue").assertDoesNotExist()
        compose.onNodeWithText("Dismiss").assertIsEnabled()
    }

    @Test
    fun aStoppedImportWithFailuresIsContinued() {
        controls(FolderImportRun.State(unfinished = true, resumable = true))
        compose.onNodeWithText("Try the import again").assertDoesNotExist()
        compose.onNodeWithText("Continue").performClick()
        assertEquals(1, continued)
        compose.onNodeWithText("Choose the folder again").assertDoesNotExist()
    }

    @Test
    fun aFolderThatCannotBeUsedCanBeChosenAgain() {
        controls(FolderImportRun.State(unfinished = true, chooseAgain = true))
        compose.onNodeWithText("Choose the folder again").assertIsEnabled().performClick()
        assertEquals(1, chosen)
        compose.onNodeWithText("Try the import again").assertIsEnabled()
    }
}
