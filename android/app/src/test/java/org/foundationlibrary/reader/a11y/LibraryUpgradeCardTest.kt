package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.foundationlibrary.reader.LibraryUpgrade
import org.foundationlibrary.reader.LibraryUpgradeCard
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** REM-021.4: what is shown, and said, while a library is upgraded. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class LibraryUpgradeCardTest {
    @get:Rule
    val compose = createComposeRule()

    private var retries = 0

    private fun show(upgrade: LibraryUpgrade) {
        compose.setContent { AppTheme { LibraryUpgradeCard(upgrade, onRetry = { retries += 1 }) } }
    }

    private fun range(info: ProgressBarRangeInfo) =
        SemanticsMatcher.expectValue(SemanticsProperties.ProgressBarRangeInfo, info)

    @Test
    fun aRunningUpgradeSaysThePacksAreSafeAndHowFarItIs() {
        show(LibraryUpgrade.Running(1, 4))
        compose.onNodeWithText("Upgrading your library…").assertIsDisplayed()
        compose.onNodeWithText("Your packs are safe. Keep the app open.").assertIsDisplayed()
        compose.onNodeWithText("25%").assertIsDisplayed()
        compose.onNodeWithContentDescription("Library upgrade progress")
            .assert(range(ProgressBarRangeInfo(0.25f, 0f..1f)))
    }

    @Test
    fun beforeTheRowsAreCountedTheBarHasNoValue() {
        show(LibraryUpgrade.Running(0, 0))
        compose.onNodeWithText("Preparing…").assertIsDisplayed()
        compose.onNodeWithContentDescription("Library upgrade progress")
            .assert(range(ProgressBarRangeInfo.Indeterminate))
    }

    @Test
    fun noRoomSaysWhatIsNeededAndCanBeTriedAgain() {
        show(LibraryUpgrade.NoRoom(1_500_000_000, 200_000_000))
        compose.onNodeWithText(
            "1.5 GB of free space is needed and 200 MB is free. Your packs are untouched. " +
                "Free some space, then try again.",
        ).assertIsDisplayed()
        compose.onNodeWithText("Try again").performClick()
        compose.runOnIdle { assertEquals(1, retries) }
    }
}
