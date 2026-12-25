package org.foundationlibrary.reader

import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.delete
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd

/*
 * Every text field in the app holds its text in a TextFieldState. Do not give
 * a field a `value`, whether a String or a TextFieldValue: a field marks
 * itself to be composed again at each keystroke, so a layout before the next
 * frame (anything under a Scaffold or a BoxWithConstraints) composes it with
 * the caller's old value, which replaces what was typed. The next keystroke
 * or a focus loss then makes the old text permanent.
 */

/**
 * What may be typed or pasted into a field: at most [limit] characters,
 * without spaces at either end when [trimmed]. [onEdit] runs when the person
 * changes the text, not when the cursor moves or the app sets the text.
 */
fun fieldRules(limit: Int, trimmed: Boolean = false, onEdit: () -> Unit = {}) = InputTransformation {
    if (length > limit) delete(limit, length)
    if (trimmed) {
        val end = asCharSequence().trimEnd().length
        if (end < length) delete(end, length)
        val start = length - asCharSequence().trimStart().length
        if (start > 0) delete(0, start)
    }
    if (asCharSequence().toString() != originalText.toString()) onEdit()
}

/** Puts [text] in the field; the one it already holds keeps its cursor. */
fun TextFieldState.replaceText(text: String) {
    if (text != this.text.toString()) setTextAndPlaceCursorAtEnd(text)
}
