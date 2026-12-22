package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performClick
import org.foundationlibrary.reader.OfflineSheetContent
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.wiki_ffi.ArticleOfflineStatus
import uniffi.wiki_ffi.OfflineAvailability

/** Owner decision 18b: the Offline sheet's Save for an article read from a pack. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PackSaveButtonTest {
    @get:Rule
    val compose = createComposeRule()

    private val inAPack = ArticleOfflineStatus(
        availability = OfflineAvailability.PACK_OWNED,
        label = "In an installed pack",
        description = "description",
        packRevision = 7001uL,
        saved = null,
        packAddsImages = false,
    )

    private var saves = 0

    private fun show(online: Boolean) {
        compose.setContent {
            AppTheme {
                OfflineSheetContent(
                    title = "Right triangle", status = inAPack, message = null,
                    saving = false, downloaded = 0, workOffline = true, onWorkOffline = {},
                    onSave = { saves++ }, onRemove = {}, onCancel = {}, onManagePacks = {},
                    online = online,
                )
            }
        }
    }

    @Test
    fun aPackArticleCanBeSavedWithWorkOfflineOn() {
        show(online = false)
        compose.onNodeWithText("Save offline").performScrollTo().assertIsEnabled().performClick()
        assertEquals(1, saves)
    }

    @Test
    fun aPageReadOnlineStillNeedsAConnection() {
        show(online = true)
        compose.onNodeWithText("Save offline").performScrollTo().assertIsNotEnabled()
    }
}
