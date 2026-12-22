package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.BookmarkRow
import org.foundationlibrary.reader.StorageChoiceRow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.wiki_ffi.SavedPage

/**
 * REM-016.3: Settings rows that only show with data, on a narrow phone with
 * text at 2.0. The padding is that of the Settings page.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w320dp-h640dp-xhdpi")
class SettingsRowsLargeTextTest {
    @get:Rule
    val compose = createComposeRule()

    private fun assertWhole(content: @Composable () -> Unit) {
        compose.setContent { AppTheme(fontScale = 2f) { Column(Modifier.padding(20.dp)) { content() } } }
        assertEquals(emptyList<String>(), textProblems(compose.onRoot(useUnmergedTree = true).fetchSemanticsNode()))
    }

    @Test
    fun aPlaceToStoreDataKeepsItsNameWholeBesideItsButton() = assertWhole {
        StorageChoiceRow("Removable memory card · 58.2 GB free", canMove = true, onMove = {})
    }

    @Test
    fun aBookmarkKeepsItsTitleWholeBesideRemove() = assertWhole {
        BookmarkRow(
            SavedPage(
                project = "enwiki", pageId = 1uL, revisionId = 1uL, title = "Photosynthesis",
                liveTitle = null, savedAt = null, visitedAt = null,
            ),
            onOpen = {},
            onRemove = {},
        )
    }
}
