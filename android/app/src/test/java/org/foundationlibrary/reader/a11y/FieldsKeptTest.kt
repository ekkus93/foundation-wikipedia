package org.foundationlibrary.reader.a11y

import android.app.Application
import android.view.View
import android.view.ViewGroup
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.text.AnnotatedString
import java.io.File
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.MainActivity
import org.foundationlibrary.reader.OfflineLibraryHolder
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Text typed into a field is kept when the app is laid out again between two
 * keystrokes, before the next frame. Each field is the one in the running
 * app, under its Scaffold (see ChatQuestionKeptTest for the chat's fields).
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class FieldsKeptTest {
    @get:Rule(order = 0)
    val library = object : ExternalResource() {
        override fun before() = OfflineLibraryHolder.useForTest(
            RustOfflineLibrary(MoonLibrary(), Dispatchers.IO, File("unused")),
        )

        override fun after() = OfflineLibraryHolder.useForTest(null)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    @Test
    fun theSearchFieldKeepsWhatIsTyped() {
        compose.waitUntil(10_000) { described("Search offline articles") }
        typeAroundALayout("Search offline articles", password = false)
    }

    @Test
    fun theServerAddressKeepsWhatIsTyped() {
        openAiSettings()
        compose.onNodeWithContentDescription("Server address").performScrollTo()
        typeAroundALayout("Server address", password = false)
    }

    @Test
    fun theApiKeyKeepsWhatIsTyped() {
        openAiSettings()
        compose.onNodeWithContentDescription("Anthropic API key").performScrollTo()
        typeAroundALayout("Anthropic API key", password = true)
    }

    @Test
    fun theHostedModelNameKeepsWhatIsTyped() {
        openAiSettings()
        compose.onNodeWithContentDescription("Model name").performScrollTo()
        typeAroundALayout("Model name", password = false)
    }

    /** Saved instance state held the search text before, and still does. */
    @Test
    fun theSearchTextSurvivesRecreation() {
        compose.waitUntil(10_000) { described("Search offline articles") }
        compose.onNodeWithContentDescription("Search offline articles").performTextInput("moon")
        compose.activityRule.scenario.recreate()
        compose.waitUntil(10_000) { described("Search offline articles") }
        assertEquals("moon", shown("Search offline articles"))
    }

    @Test
    fun theKeyboardsSearchKeySearches() {
        compose.waitUntil(10_000) { described("Search offline articles") }
        val field = compose.onNodeWithContentDescription("Search offline articles")
        field.performTextInput("moon")
        field.performImeAction()
        compose.waitUntil(10_000) { compose.onAllNodesWithText("Moon").fetchSemanticsNodes().isNotEmpty() }
    }

    /** Accessibility services are given dots, and told that it is a password. */
    @Test
    fun theApiKeyIsNotGivenToAccessibilityServices() {
        openAiSettings()
        val name = "Anthropic API key"
        compose.onNodeWithContentDescription(name).performScrollTo().performTextInput("sk-secret")
        assertEquals("\u2022".repeat(9), shown(name))
        val config = compose.onNodeWithContentDescription(name).fetchSemanticsNode().config
        assertTrue(SemanticsProperties.Password in config)
        assertEquals(true, config[SemanticsProperties.IsPasswordObfuscated])
    }

    private fun shown(name: String) = compose.onNodeWithContentDescription(name).fetchSemanticsNode()
        .config[SemanticsProperties.EditableText].text

    private fun described(name: String) =
        compose.onAllNodesWithContentDescription(name).fetchSemanticsNodes().isNotEmpty()

    private fun openAiSettings() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.onNodeWithText("Settings").performClick()
        compose.onNodeWithText("AI Assistant").performScrollTo().performClick()
        compose.waitForIdle()
    }

    /**
     * In one turn of the main thread, so that no frame comes in between:
     * "abc" is typed, the window shrinks, "d" is typed.
     */
    private fun typeAroundALayout(name: String, password: Boolean) {
        compose.onNodeWithContentDescription(name).performClick()
        compose.waitForIdle()
        val field = compose.onNodeWithContentDescription(name).fetchSemanticsNode()
        compose.runOnUiThread {
            val type = field.config[SemanticsActions.InsertTextAtCursor].action!!
            type.invoke(AnnotatedString("abc"))
            val view = compose.activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
            val width = view.width
            val height = view.height - 200
            view.measure(
                View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
            )
            view.layout(0, 0, width, height)
            type.invoke(AnnotatedString("d"))
        }
        compose.waitForIdle()
        // A password field shows one dot for each character.
        assertEquals(if (password) "\u2022".repeat(4) else "abcd", shown(name))
    }
}
