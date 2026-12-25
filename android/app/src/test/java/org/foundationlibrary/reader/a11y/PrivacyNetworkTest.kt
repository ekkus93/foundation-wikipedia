package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import org.foundationlibrary.reader.PrivacyNetworkSection
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The Privacy & Network page states what the current Work offline setting does. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class PrivacyNetworkTest {
    @get:Rule
    val compose = createComposeRule()

    private fun says(text: String) = compose.onNodeWithText(text, substring = true).assertExists()

    @Test
    fun withWorkOfflineOffItSaysLiveArticlesAreRequested() {
        compose.setContent { AppTheme { PrivacyNetworkSection(workOffline = false) } }
        says("Articles: Work offline is off")
        says("go to en.wikipedia.org")
        says("huggingface.co")
        compose.onNodeWithText("makes no network requests", substring = true).assertDoesNotExist()
    }

    @Test
    fun withWorkOfflineOnItSaysNothingIsRequested() {
        compose.setContent { AppTheme { PrivacyNetworkSection(workOffline = true) } }
        says("Articles: Work offline is on")
        says("AI chat with a server: no request is made while Work offline is on")
        says("on-device model inside the app still works")
        compose.onNodeWithText("still goes to the model server", substring = true).assertDoesNotExist()
        compose.onNodeWithText("go to en.wikipedia.org", substring = true).assertDoesNotExist()
    }
}
