package org.foundationlibrary.reader.a11y

import android.app.Application
import android.content.Context
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.ArticleChatSheet
import org.foundationlibrary.reader.ArticleChatTarget
import org.foundationlibrary.reader.ChatChoice
import org.foundationlibrary.reader.ChatDraft
import org.foundationlibrary.reader.HostedAiSection
import org.foundationlibrary.reader.LocalAiChoice
import org.foundationlibrary.reader.LocalAiPreference
import org.foundationlibrary.reader.LocalAiSection
import org.foundationlibrary.reader.ReaderOfflinePreference
import org.foundationlibrary.reader.WORK_OFFLINE_BLOCKS_CHAT
import org.foundationlibrary.reader.WORK_OFFLINE_BLOCKS_SERVER_SETTINGS
import org.foundationlibrary.reader.WorkOfflineSwitch
import org.foundationlibrary.reader.aiServerBlocked
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.wiki_ffi.HostedAiProvider
import uniffi.wiki_ffi.LocalAiProtocol

/** Work offline and the AI: what is refused, and what the screens say. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class WorkOfflineAiTest {
    @get:Rule
    val compose = createComposeRule()

    private val context get() = ApplicationProvider.getApplicationContext<Application>()
    private val server = LocalAiChoice(LocalAiProtocol.OLLAMA, "http://127.0.0.1:11434", "test-model")

    @Test
    fun everyModelServerIsBlockedAndTheOnDeviceModelIsNot() {
        for (choice in listOf(ChatChoice.Local(server), ChatChoice.Hosted(HostedAiProvider.ANTHROPIC))) {
            assertTrue(aiServerBlocked(choice, workOffline = true))
            assertFalse(aiServerBlocked(choice, workOffline = false))
        }
        assertFalse(aiServerBlocked(ChatChoice.OnDevice("m"), workOffline = true))
        assertFalse(aiServerBlocked(null, workOffline = true))
    }

    @Test
    fun rustIsToldTheSwitchAtStartAndAtEveryChange() {
        val told = mutableListOf<Boolean>()
        val native = WorkOfflineSwitch.native
        WorkOfflineSwitch.native = { told += it }
        try {
            val preferences = context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
            fun store(offline: Boolean) = preferences.edit()
                .putString(ReaderOfflinePreference.KEY, ReaderOfflinePreference.encode(offline))
                .commit()
            store(true)
            WorkOfflineSwitch.start(context)
            store(false)
            store(true)
            preferences.edit().clear().commit()
            assertEquals(listOf(true, false, true, false), told)
        } finally {
            WorkOfflineSwitch.native = native
        }
    }

    @Test
    fun theChatSaysWhyAServerIsNotAskedAndRecoversWhenTheSwitchIsOff() {
        LocalAiPreference.save(context, server)
        val offline = mutableStateOf(true)
        val draft = ChatDraft().apply { question = "How far away is it?" }
        compose.setContent {
            AppTheme {
                ArticleChatSheet(
                    target = ArticleChatTarget("enwiki", 1, 7001, "Moon"),
                    conversation = null, onConversation = {}, saveHistory = false,
                    selection = null, onClearSelection = {}, onCitation = {},
                    onOpenAiSettings = {}, onClose = {}, draft = draft,
                    workOffline = offline.value,
                )
            }
        }
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithText("Review request").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithText(WORK_OFFLINE_BLOCKS_CHAT).assertExists()
        compose.onNodeWithText("Review request").assertIsNotEnabled()
        compose.onNodeWithText("AI settings").assertIsEnabled()

        offline.value = false
        compose.onNodeWithText(WORK_OFFLINE_BLOCKS_CHAT).assertDoesNotExist()
        compose.onNodeWithText("Review request").assertIsEnabled()
    }

    @Test
    fun localServerSettingsGiveTheReasonAndDisableFindAndTest() {
        LocalAiPreference.save(context, server)
        compose.setContent { AppTheme { LocalAiSection(workOffline = true) } }
        compose.onNodeWithText(WORK_OFFLINE_BLOCKS_SERVER_SETTINGS).assertExists()
        compose.onNodeWithText("Find models").assertIsNotEnabled()
        compose.onNodeWithText("Test").assertIsNotEnabled()
        compose.onNodeWithText("Remove").assertIsEnabled()
    }

    @Test
    fun hostedProviderSettingsGiveTheReasonAndDisableTheConnectionTest() {
        compose.setContent { AppTheme { HostedAiSection(workOffline = true) } }
        compose.onNodeWithText(WORK_OFFLINE_BLOCKS_SERVER_SETTINGS).assertExists()
        compose.onNodeWithText("Test connection").assertIsNotEnabled()
    }
}
