package org.foundationlibrary.reader.a11y

import android.app.Application
import android.os.SystemClock
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.foundationlibrary.reader.FinishingProgress
import org.foundationlibrary.reader.FolderImportRun
import org.foundationlibrary.reader.SearchPreparationNote
import org.foundationlibrary.reader.rust.SearchPreparation
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** REM-021.6: what the finishing phase and the search note say. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class SearchPreparationUiTest {
    @get:Rule
    val compose = createComposeRule()

    private var stopped = 0

    private fun finishing(stopping: Boolean = false) {
        val run = FolderImportRun.State(
            running = true,
            stopping = stopping,
            finishing = FolderImportRun.Finishing(12, SystemClock.elapsedRealtime() - 250_000),
        )
        compose.setContent { AppTheme { Column { FinishingProgress(run, true) { stopped++ } } } }
    }

    @Test
    fun theFinishingPhaseSaysItsStepAndTimeAndCanBeStopped() {
        finishing()
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.LiveRegion))
            .assert(hasText("Finishing: preparing search"))
        compose.onNode(hasText("Step 12, 04:1", substring = true)).assertExists()
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo))
            .assertExists()
        compose.onNode(hasText("Installed", substring = true)).assertDoesNotExist()
        compose.onNodeWithText("Stop for now").performClick()
        assertEquals(1, stopped)
    }

    @Test
    fun aStopUnderWayCannotBePressedAgain() {
        finishing(stopping = true)
        compose.onNodeWithText("Stopping…").assertIsNotEnabled()
    }

    private fun note(preparation: SearchPreparation) = compose.setContent {
        AppTheme { Column { SearchPreparationNote(preparation) } }
    }

    @Test
    fun duringABatchTheNoteSaysWhatIsNotSearched() {
        note(SearchPreparation.INSTALLING)
        compose.onNodeWithText(
            "Packs are being installed: searches may be slow, and packs not installed yet " +
                "are not searched.",
        ).assertExists()
    }

    @Test
    fun duringAMergeTheNoteSaysResultsAreComplete() {
        note(SearchPreparation.PREPARING)
        compose.onNodeWithText(
            "Search is still being prepared: results are complete but may be slow.",
        ).assertExists()
    }

    @Test
    fun thereIsNoNoteOtherwise() {
        note(SearchPreparation.IDLE)
        compose.onNode(hasText("Search", substring = true)).assertDoesNotExist()
    }
}
