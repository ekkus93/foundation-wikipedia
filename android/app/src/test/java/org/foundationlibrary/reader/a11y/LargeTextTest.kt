package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.ChatRequestButtons
import org.foundationlibrary.reader.OfflineSheetContent
import org.foundationlibrary.reader.PlayerControls
import org.foundationlibrary.reader.ReaderSearchBar
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** REM-016.3: a narrow phone at the largest common text size (2.0). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w320dp-h640dp-xhdpi")
class LargeTextTest {
    @get:Rule
    val compose = createComposeRule()

    private fun px(dp: Int) = with(compose.density) { dp.dp.toPx() }

    @Test
    fun theSearchFieldKeepsRoomForWhatIsTyped() {
        compose.setContent {
            AppTheme(fontScale = 2f) {
                ReaderSearchBar(
                    query = TextFieldState(), online = true, ready = true,
                    opening = false, busy = false, workingOffline = false,
                    onSearch = {}, onChooseSource = {},
                )
            }
        }
        // The placeholder lies where the typed words go.
        val room = compose.onNodeWithText("Search Wikipedia", useUnmergedTree = true)
            .fetchSemanticsNode().boundsInRoot.width
        assertTrue("only $room px of ${px(320)} to type in", room >= px(160))
        // The choice of source is still there, in words.
        compose.onNodeWithText("Wikipedia", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun theReviewedRequestsButtonsKeepTheirWordsWhole() {
        compose.setContent {
            AppTheme(fontScale = 2f) {
                ChatRequestButtons(
                    running = false, reviewed = true, canReview = false,
                    onStop = {}, onSend = {}, onDiscard = {}, onReview = {},
                )
            }
        }
        for (label in listOf("Send", "Don't send")) {
            val layout = compose.onNodeWithText(label, useUnmergedTree = true).textLayout()
            assertEquals("$label is broken across lines", 1, layout.lineCount)
        }
    }

    @Test
    fun thePlayersPositionSliderStaysUsable() {
        compose.setContent {
            AppTheme(fontScale = 2f) {
                PlayerControls(
                    playing = false, shown = 61_000, duration = 225_000, value = 0.3f,
                    onToggle = {}, onSeek = {}, onSeekDone = {},
                )
            }
        }
        val width = compose.onNodeWithContentDescription("Position").fetchSemanticsNode().boundsInRoot.width
        assertTrue("slider is $width px", width >= px(160))
    }

    @Test
    fun theOfflineSheetScrollsToItsLastControl() {
        compose.setContent {
            AppTheme(fontScale = 2f) {
                // A phone held sideways: less height than the sheet needs.
                Box(Modifier.height(240.dp)) {
                    OfflineSheetContent(
                        title = "Photosynthesis", status = null, message = "Offline status unavailable.",
                        saving = false, downloaded = 0, workOffline = false, onWorkOffline = {},
                        onSave = {}, onRemove = {}, onCancel = {}, onManagePacks = {},
                    )
                }
            }
        }
        compose.onNodeWithText("Work offline (no network)").performScrollTo().assertIsDisplayed()
    }
}
