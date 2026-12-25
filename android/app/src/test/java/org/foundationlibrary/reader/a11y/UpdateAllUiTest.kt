package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.foundationlibrary.reader.FolderImportRun
import org.foundationlibrary.reader.PackUpdateItem
import org.foundationlibrary.reader.UpdateAllDialog
import org.foundationlibrary.reader.UpdateAllPlan
import org.foundationlibrary.reader.UpdateOwedControls
import org.foundationlibrary.reader.UpdateProgress
import org.foundationlibrary.reader.UpdatesActions
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What each state of an Update all shows. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class UpdateAllUiTest {
    @get:Rule
    val compose = createComposeRule()

    private var all = 0
    private var shown = 0
    private var confirmed = 0
    private var dismissed = 0
    private var resumed = 0
    private var forgotten = 0
    private var stopped = 0

    private fun actions(count: Int) = compose.setContent {
        AppTheme { Column { UpdatesActions(true, count, true, { all++ }, { shown++ }) } }
    }

    @Test
    fun twoOrMoreUpdatesOfferToUpdateAllAndToShowThem() {
        actions(2)
        compose.onNodeWithText("Update all").performClick()
        compose.onNodeWithText("Show updates").performClick()
        assertEquals(1, all)
        assertEquals(1, shown)
    }

    @Test
    fun oneUpdateKeepsTheSinglePackFlow() {
        actions(1)
        compose.onNodeWithText("Update all").assertDoesNotExist()
        compose.onNodeWithText("Show updates").assertIsEnabled()
    }

    private val item = PackUpdateItem("a", "enwiki/a", "enwiki", 3u, 2u, 100L shl 20, "Algebra")

    private fun plan(nothingFits: Boolean = false) = UpdateAllPlan(
        items = listOf(item, item.copy(packId = "b", title = "Optics")),
        publisher = "Foundation Library", generated = "20261224",
        downloadBytes = 200L shl 20, extraBytes = 328L shl 20, freeBytes = 8L shl 30,
        withImages = 0, mobileData = true, leftOut = listOf("Botany"), nothingFits = nothingFits,
    )

    private fun dialog(plan: UpdateAllPlan) = compose.setContent {
        AppTheme { UpdateAllDialog(plan, { dismissed++ }, { confirmed++ }) }
    }

    private fun top(text: String) =
        compose.onNode(hasText(text, substring = true)).fetchSemanticsNode().positionInRoot.y

    @Test
    fun theReviewSaysTheTotalsFirstAndStartsNothingByItself() {
        dialog(plan())
        compose.onNodeWithText("Update 2 packs?").assertExists()
        val order = listOf(
            "Download: up to 200.0 MB", "about 328.0 MB (an estimate", "mobile data",
            "Review on its own: Botany", "From Foundation Library", "one at a time",
            "Algebra · version 2 to 3 · 100.0 MB", "Optics",
        ).map(::top)
        assertEquals(order.sorted(), order)
        assertEquals(0, confirmed)
        compose.onNodeWithText("Cancel").performClick()
        assertEquals(1, dismissed)
        compose.onNodeWithText("Update 2 packs").performClick()
        assertEquals(1, confirmed)
    }

    @Test
    fun theReviewRefusesWhenNothingFits() {
        dialog(plan(nothingFits = true))
        compose.onNodeWithText("Update 2 packs").assertIsNotEnabled()
        compose.onNode(hasText("Not enough free space", substring = true)).assertExists()
    }

    @Test
    fun aRunningUpdateAnnouncesOnlyWhichPackItIsOn() {
        val run = FolderImportRun.State(
            running = true,
            message = "Updating 7 of 49",
            progress = 6 to 49,
            update = FolderImportRun.UpdateState("Algebra", 1L shl 20, 4L shl 20),
        )
        compose.setContent { AppTheme { Column { UpdateProgress(run, true) { stopped++ } } } }
        compose.onNodeWithText("Algebra").assertExists()
        compose.onNodeWithText("1.0 MB of 4.0 MB downloaded for this pack").assertExists()
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.LiveRegion))
            .assert(hasText("Updating 7 of 49"))
        compose.onNodeWithText("Stop after this pack").performClick()
        assertEquals(1, stopped)
    }

    private fun owed(state: FolderImportRun.UpdateState) = compose.setContent {
        AppTheme { Column { UpdateOwedControls(state, true, { resumed++ }, { forgotten++ }) } }
    }

    @Test
    fun failedPacksAreRetried() {
        owed(FolderImportRun.UpdateState(failed = 3))
        compose.onNodeWithText("Retry 3 failed").performClick()
        compose.onNodeWithText("Forget this update").performClick()
        assertEquals(1, resumed)
        assertEquals(1, forgotten)
    }

    @Test
    fun aPausedUpdateIsResumed() {
        owed(FolderImportRun.UpdateState(failed = 1, waiting = 4))
        compose.onNodeWithText("Resume 5 updates").assertIsEnabled()
    }
}
