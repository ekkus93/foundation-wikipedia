package org.foundationlibrary.reader

import android.content.Context
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LocalAiProtocol

/**
 * REM-015.5: the request review marks a passage it cuts, and "Show the full
 * text that is sent" lists the whole passage, the saved summary and the
 * earlier exchanges. The model is a fake server on this device.
 */
@RunWith(AndroidJUnit4::class)
class ChatReviewFullTextUiTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    /** Chats are saved only with history on, chosen before the app starts. */
    @get:Rule(order = 0)
    val history = object : ExternalResource() {
        private fun preferences() =
            context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)

        private var saved: String? = null

        override fun before() {
            saved = preferences().getString(ReaderHistoryPreference.KEY, null)
            preferences().edit()
                .putString(ReaderHistoryPreference.KEY, ReaderHistoryPreference.encode(true))
                .commit()
        }

        override fun after() {
            preferences().edit().putString(ReaderHistoryPreference.KEY, saved).commit()
            runBlocking {
                ChatHistoryHolder.get(context).clearAll()
                ReaderStateHolder.get(context).setHistoryEnabled(ReaderHistoryPreference.decode(saved))
            }
        }
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    /** The only passage of the fixture pack; longer than the review shows. */
    private val passage =
        "A quern is a hand mill made of two stones, used to grind grain into flour. " +
            "The lower stone stays still while the upper stone is turned or pushed over it. " +
            "Grain is fed in a little at a time through a hole or along the edge, and the flour " +
            "gathers around the rim, where it is swept up and sieved before baking. " +
            "Quernstones were often cut from coarse rock such as gritstone or basalt, " +
            "because a rough surface keeps its bite as it wears down."

    private val summary = "They asked what a quern grinds and why its stone is rough."
    private var savedModels: LocalAiProfiles? = null
    private val server = FakeModel()

    @Before
    fun installPackAndChooseModel(): Unit = runBlocking {
        savedModels = LocalAiPreference.profiles(context)
        ChatHistoryHolder.get(context).clearAll()
        installFixturePacks(OfflineLibraryHolder.get(context), PACK_FIXTURE)
        assertTrue(
            LocalAiPreference.save(context, LocalAiChoice(LocalAiProtocol.OLLAMA, server.endpoint, "fake:1b")),
        )
    }

    @After
    fun removePackAndRestoreModel(): Unit = runBlocking {
        server.close()
        savedModels?.let { LocalAiPreference.store(context, it) }
        val library = OfflineLibraryHolder.get(context)
        library.listPacks().filter { it.packId == "android-long-passage" }
            .forEach { library.removePack(it.digest) }
    }

    /**
     * A fake Ollama on loopback that records each chat request. A request for
     * a summary gets [summary]; the others get a cited answer, in turn.
     */
    private inner class FakeModel : AutoCloseable {
        val requests = CopyOnWriteArrayList<String>()
        private val socket = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))
        val endpoint = "http://127.0.0.1:${socket.localPort}"
        private var answers = 0

        init {
            thread(isDaemon = true) {
                while (!socket.isClosed) {
                    val client = try { socket.accept() } catch (_: Exception) { break }
                    client.use { serve(it) }
                }
            }
        }

        private fun serve(client: Socket) {
            val input = client.getInputStream()
            val head = StringBuilder()
            while (!head.endsWith("\r\n\r\n")) {
                val byte = input.read()
                if (byte < 0) return
                head.append(byte.toChar())
            }
            val length = Regex("(?i)content-length: *(\\d+)").find(head)?.groupValues?.get(1)?.toInt() ?: 0
            val body = ByteArray(length)
            var read = 0
            while (read < length) {
                val count = input.read(body, read, length - read)
                if (count < 0) return
                read += count
            }
            val (type, reply) = if (head.startsWith("GET /api/tags ")) {
                "application/json" to """{"models":[{"name":"fake:1b"}]}"""
            } else {
                val request = body.decodeToString()
                requests.add(request)
                val text = if ("Summarise this conversation" in request) {
                    summary
                } else {
                    "${ANSWERS[answers++ % ANSWERS.size]} [[cite:wkb:enwiki:7:7007:b0]]"
                }
                "text/event-stream" to
                    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"$text\"},\"finish_reason\":null}]}\n\n" +
                    "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"
            }
            val output = client.getOutputStream()
            output.write(
                ("HTTP/1.1 200 OK\r\nContent-Type: $type\r\nContent-Length: ${reply.toByteArray().size}\r\n" +
                    "Connection: close\r\n\r\n$reply").toByteArray(),
            )
            output.flush()
        }

        override fun close() = socket.close()
    }

    private fun shown(text: String, substring: Boolean = true) =
        compose.onAllNodesWithText(text, substring = substring).fetchSemanticsNodes().isNotEmpty()

    private fun questionField() = hasSetTextAction() and hasText("Question")

    private fun openChat() {
        compose.onNode(hasSetTextAction()).performTextInput("quern")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) { shown("Quern", substring = false) }
        compose.onAllNodesWithText("Quern").onFirst().performClick()
        compose.openReaderActions()
        compose.onNodeWithText("Chat").performClick()
        compose.waitUntil(timeoutMillis = 15_000) { shown("Model fake:1b") }
    }

    /**
     * Type [question] and tap "Review request" until the review is there: on
     * the slow CI emulator a tap made while the keyboard opens can miss.
     */
    private fun review(question: String) {
        compose.onNode(questionField()).performTextInput(question)
        compose.waitForIdle()
        compose.onNodeWithText("Review request").performClick()
        try {
            compose.waitUntil(timeoutMillis = 15_000) { shown("Send", substring = false) }
        } catch (_: ComposeTimeoutException) {
            if (shown("Review request", substring = false)) {
                compose.onNodeWithText("Review request").performClick()
            }
            compose.waitUntil(timeoutMillis = 30_000) { shown("Send", substring = false) }
        }
        compose.waitForIdle()
    }

    private fun sendAndAwaitAnswers(count: Int) {
        compose.onNodeWithText("Send").performClick()
        compose.waitUntil(timeoutMillis = 30_000) {
            compose.onAllNodesWithContentDescription("Show cited passage 1", substring = true)
                .fetchSemanticsNodes().size == count && shown("Review request", substring = false)
        }
        compose.waitForIdle()
    }

    private fun toggle(label: String) {
        compose.onNodeWithText(label).performScrollTo().performClick()
        compose.waitForIdle()
    }

    @Test
    fun theReviewMarksACutPassageAndShowsEverythingSentInFull() {
        val cut = shortened(passage)
        assertTrue(cut.endsWith("…") && cut.length < passage.length)
        openChat()
        review("What does a quern grind?")
        sendAndAwaitAnswers(1)
        review("Why is the stone rough?")
        sendAndAwaitAnswers(2)
        compose.onNodeWithText("Summarise earlier chat").performScrollTo().performClick()

        // The third request summarises the first exchange and sends the second.
        review("Which rock was used?")
        val first = "Summarised first: “What does a quern grind?” — ${ANSWERS[0]}"
        val second = "Sent with the question: “Why is the stone rough?” — ${ANSWERS[1]}"
        fun assertCut() {
            assertTrue("a cut passage is marked", shown(cut))
            assertTrue("the whole passage is hidden", !shown(passage))
            assertTrue(!shown(first) && !shown(second))
        }
        assertCut()
        toggle("Show the full text that is sent")
        assertTrue("the whole passage", shown("Introduction: $passage"))
        assertTrue("the exchange to be summarised", shown(first))
        assertTrue("the exchange sent with the question", shown(second))
        toggle("Hide the full text")
        assertCut()
        assertTrue(shown("Show the full text that is sent", substring = false))

        // What is then sent holds the whole passage, not the cut one.
        val before = server.requests.size
        sendAndAwaitAnswers(3)
        assertTrue(server.requests.size == before + 2)
        assertTrue(server.requests.last().contains("a rough surface keeps its bite as it wears down."))

        // The next review carries the saved summary in place of that exchange.
        review("Is basalt rough?")
        assertTrue(!shown(summary))
        toggle("Show the full text that is sent")
        assertTrue("the whole passage", shown("Introduction: $passage"))
        assertTrue("the summary", shown("Summary of earlier conversation: $summary"))
        assertTrue(shown(second))
        assertTrue(shown("Sent with the question: “Which rock was used?” — ${ANSWERS[2]}"))
        assertTrue("the summarised exchange is no longer sent", !shown(first))
        toggle("Hide the full text")
        assertTrue(!shown(summary) && !shown(second))
        compose.onNodeWithText("Don't send").performClick()
    }

    private companion object {
        const val PACK_FIXTURE = "android-long-passage.wpack"
        val ANSWERS = listOf("It grinds grain into flour.", "A rough face keeps its bite.", "Gritstone or basalt.")
    }
}
