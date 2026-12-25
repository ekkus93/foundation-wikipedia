package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import org.foundationlibrary.reader.MainActivity
import org.foundationlibrary.reader.ReaderSettingsCategory
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Each Settings page, and the menu, is titled once. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class SettingsTitleTest(private val page: ReaderSettingsCategory) {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private fun titled(title: String) = compose.onAllNodesWithText(title).fetchSemanticsNodes().size

    @Test
    fun theTitleIsShownOnce() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.onNodeWithText("Settings").performClick()
        compose.waitUntil(timeoutMillis = 10_000) { titled("← Reader") == 1 }
        assertEquals("the menu", 1, titled("Settings"))
        compose.onNode(hasText(page.title) and hasClickAction()).performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(page.title, 1, titled(page.title))
        assertEquals("the way back", 1, titled("← Settings"))
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun pages(): List<Array<Any>> = ReaderSettingsCategory.entries.map { arrayOf<Any>(it) }
    }
}
