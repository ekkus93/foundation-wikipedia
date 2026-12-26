package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.foundationlibrary.reader.PackReviewDialog
import org.foundationlibrary.reader.RemovalNotice
import org.foundationlibrary.reader.RemovalOutcome
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust

/** REM-021.6: what a single install and a single removal show. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PackProgressTest {
    @get:Rule
    val compose = createComposeRule()

    private val progress =
        SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo)

    private val review = PackReview(
        digest = "new", packId = "moon-pack", kind = PackKind.ARTICLES, project = "enwiki",
        lineage = "enwiki/moon-pack", version = 1u, trust = PackTrust.VERIFICATION_FAILED,
        trustLabel = "", articles = 2u, images = 0u, declaredBytes = 4096u, licenseNotice = "",
        restores = false,
    )

    // On the A54 the question stayed up, with Install and a Cancel that did
    // nothing, for the minute the install took.
    @Test
    fun anInstallUnderWayShowsProgressAndOffersNothingToPress() {
        compose.setContent {
            AppTheme { PackReviewDialog(review, installing = true) { error("nothing to decide") } }
        }
        compose.onNodeWithText("Installing moon-pack…").assertExists()
        compose.onNode(progress).assertExists()
        compose.onNodeWithText("Install").assertDoesNotExist()
        compose.onNodeWithText("Cancel").assertDoesNotExist()
    }

    private var dismissed = 0

    private fun notice(removing: String?, outcome: RemovalOutcome?) = compose.setContent {
        AppTheme { Column { RemovalNotice(removing, outcome) { dismissed++ } } }
    }

    @Test
    fun aRemovalUnderWayIsNamed() {
        notice("moon-pack", null)
        compose.onNodeWithText("Removing moon-pack…").assertExists()
        compose.onNode(progress).assertExists()
    }

    @Test
    fun itsResultIsShownUntilDismissed() {
        notice(null, RemovalOutcome("Removed moon-pack.", failed = false))
        compose.onNodeWithText("Removed moon-pack.").assertExists()
        compose.onNode(progress).assertDoesNotExist()
        compose.onNodeWithText("Dismiss").performClick()
        assertEquals(1, dismissed)
    }

    @Test
    fun thereIsNothingOtherwise() {
        notice(null, null)
        compose.onNodeWithText("Dismiss").assertDoesNotExist()
    }
}
