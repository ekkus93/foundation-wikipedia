package org.foundationlibrary.reader

import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.core.app.ActivityOptionsCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.After
import org.junit.Assume.assumeFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOBPACK-002: a chosen folder survives the activity being recreated (a
 * split-screen resize, a font or language change; rotation is handled
 * without recreation). Before, the folder and its "Install N packs?"
 * question lived only in composition state and were lost.
 */
@RunWith(AndroidJUnit4::class)
class FolderImportRestoreUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val folder = Uri.parse("content://org.foundationlibrary.test/tree/packs")

    /** A notification question that was asked and not yet answered. */
    @Volatile private var openQuestion: Int? = null

    /**
     * Answers the folder picker with [folder] without showing it, and keeps
     * the notification question open until the test answers it.
     */
    private val registry = object : ActivityResultRegistry() {
        override fun <I, O> onLaunch(
            requestCode: Int,
            contract: ActivityResultContract<I, O>,
            input: I,
            options: ActivityOptionsCompat?,
        ) {
            if (contract is ActivityResultContracts.RequestPermission) {
                openQuestion = requestCode
            } else {
                @Suppress("UNCHECKED_CAST")
                dispatchResult(requestCode, folder as O)
            }
        }
    }
    private val pickerAnswers = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = registry
    }

    private fun files() = listOf(
        FolderPackFile("a.wpack") { null },
        FolderPackFile("b.wpack") { null },
    )

    private fun showSection(restorer: StateRestorationTester, list: suspend (Uri) -> List<FolderPackFile>) {
        restorer.setContent {
            CompositionLocalProvider(LocalActivityResultRegistryOwner provides pickerAnswers) {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    OfflinePacksSection(listFolder = list)
                }
            }
        }
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("Import a folder of packs").fetchSemanticsNodes().isNotEmpty()
        }
    }

    /** A run of the stand-in files leaves an unfinished import behind. */
    @After
    fun forgetTheImport() = FolderImportRun.forget(compose.activity.applicationContext)

    private fun waitForText(text: String, substring: Boolean = false) =
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText(text, substring = substring).fetchSemanticsNodes().isNotEmpty()
        }

    @Test
    fun aFolderStillBeingReadIsReadAgainAfterRecreation() {
        val restorer = StateRestorationTester(compose)
        val readable = CompletableDeferred<Unit>()
        val reads = AtomicInteger()
        showSection(restorer) { tree ->
            assertEquals(folder, tree)
            reads.incrementAndGet()
            readable.await()
            files()
        }
        compose.onNodeWithText("Import a folder of packs").performClick()
        waitForText("Reading the folder…")

        restorer.emulateSavedInstanceStateRestore()
        readable.complete(Unit)

        waitForText("Install 2 packs?")
        // Read before and again after; the restore tester may read it twice.
        assertTrue("reads ${reads.get()}", reads.get() >= 2)
    }

    @Test
    fun theInstallQuestionIsAskedAgainAfterRecreation() {
        val restorer = StateRestorationTester(compose)
        showSection(restorer) { files() }
        compose.onNodeWithText("Import a folder of packs").performClick()
        waitForText("Install 2 packs?")

        restorer.emulateSavedInstanceStateRestore()

        waitForText("Install 2 packs?")
        compose.onNodeWithText("Cancel").performClick()
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("Install 2 packs?").fetchSemanticsNodes().isEmpty()
        }
    }

    @Test
    fun anAcceptedFolderStartsAfterRecreationOnceTheNotificationQuestionIsAnswered() {
        val context = compose.activity
        // A fresh install has not been allowed to notify; CI installs fresh.
        assumeFalse(FolderImportNotices.mayNotify(context))
        val restorer = StateRestorationTester(compose)
        val reads = AtomicInteger()
        showSection(restorer) {
            reads.incrementAndGet()
            files()
        }
        compose.onNodeWithText("Import a folder of packs").performClick()
        waitForText("Install 2 packs?")
        val runsBefore = FolderImportRun.state.value.finished
        compose.onNodeWithText("Install").performClick()
        compose.waitUntil(timeoutMillis = 15_000) { openQuestion != null }
        assertEquals("reads before recreation", 1, reads.get())

        restorer.emulateSavedInstanceStateRestore()
        compose.waitUntil(timeoutMillis = 15_000) { reads.get() >= 2 }
        compose.waitForIdle()
        // The question is still open: the folder is accepted, not asked again.
        assertEquals(0, compose.onAllNodesWithText("Install 2 packs?").fetchSemanticsNodes().size)
        assertEquals(runsBefore, FolderImportRun.state.value.finished)

        compose.runOnIdle { registry.dispatchResult(openQuestion!!, false) }
        // The run starts and ends: the stand-in files cannot be opened.
        compose.waitUntil(timeoutMillis = 30_000) {
            FolderImportRun.state.value.finished == runsBefore + 1
        }
        waitForText("No packs were installed.", substring = true)
    }
}
