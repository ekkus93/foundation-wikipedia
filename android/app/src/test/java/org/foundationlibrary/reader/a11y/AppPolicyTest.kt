package org.foundationlibrary.reader.a11y

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** REM-016.3: choices about the whole app, read from its sources. */
class AppPolicyTest {
    /**
     * A keyboard being attached, or a window being resized or split, must not
     * recreate the activity: an open chat and its typed question would be lost.
     */
    @Test
    fun rotationKeyboardsAndResizingDoNotRecreateTheReader() {
        val manifest = File("src/main/AndroidManifest.xml").readText()
        val handled = Regex("android:configChanges=\"([^\"]*)\"").find(manifest)!!.groupValues[1].split('|')
        val needed = listOf(
            "orientation", "screenSize", "smallestScreenSize", "screenLayout",
            "keyboard", "keyboardHidden", "uiMode",
        )
        assertEquals("not handled", emptyList<String>(), needed - handled.toSet())
    }

    /** The "ink and paper" palette is fixed by choice (2026-12-09): no wallpaper colours. */
    @Test
    fun dynamicColourIsNotUsed() {
        val sources = File("src/main/java/org/foundationlibrary").walk().filter { it.extension == "kt" }.toList()
        assertTrue(sources.size > 20)
        val using = sources.filter { source ->
            val text = source.readText()
            "dynamicLightColorScheme" in text || "dynamicDarkColorScheme" in text
        }
        assertEquals(emptyList<File>(), using)
    }

    /** A field being typed in is not ringed; see `typingFocus`. */
    @Test
    fun everyTextFieldShowsTypingFocusNotTheOutline() {
        val opening = Regex("""(?<![A-Za-z.])(TextField|OutlinedTextField|BasicTextField)\(""")
        val missing = File("src/main/java/org/foundationlibrary").walk().filter { it.extension == "kt" }
            .filter { source ->
                val text = source.readText()
                opening.findAll(text).count() > Regex("""\.typingFocus\(\)""").findAll(text).count()
            }
            .map { it.name }.sorted().toList()
        assertEquals(emptyList<String>(), missing)
    }

    /** A dialog, menu or sheet is its own window, so each draws the focus outline itself. */
    @Test
    fun everyWindowOutlinesKeyboardFocus() {
        val opening = Regex("""(?<![A-Za-z.])(AlertDialog|Dialog|DropdownMenu|ModalBottomSheet|Scaffold)\(""")
        val missing = File("src/main/java/org/foundationlibrary").walk().filter { it.extension == "kt" }
            .filter { source ->
                val text = source.readText()
                opening.findAll(text).count() > Regex("""\.focusRing\(\)""").findAll(text).count()
            }
            .map { it.name }.sorted().toList()
        assertEquals(emptyList<String>(), missing)
    }
}
