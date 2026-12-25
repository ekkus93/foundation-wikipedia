package org.foundationlibrary.reader

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.lifecycle.ViewModel

/** [text] with the cursor after it. */
private fun atEnd(text: String) = TextFieldValue(text, TextRange(text.length))

/** A field's new value, cut to [limit] characters. */
fun TextFieldValue.limited(limit: Int): TextFieldValue =
    if (text.length <= limit) this else atEnd(text.take(limit))

/**
 * What an unsent question holds. Gone when the chat is closed. A reviewed
 * request is not part of it: consent is for one request on one screen, so it
 * is reviewed again after the activity is recreated.
 */
class ChatDraft {
    /**
     * The text fields' own values. They are given to the fields whole: a
     * field that is given only a String keeps a second copy of it, and when
     * the sheet is laid out again between a keystroke and the next frame
     * (as the keyboard slides in) that copy puts the old text back. If the
     * field then loses focus, as it does when the activity is recreated, the
     * old text is written over what was typed.
     */
    var questionField by mutableStateOf(TextFieldValue())
    var modelField by mutableStateOf(TextFieldValue())
    var question: String
        get() = questionField.text
        set(text) {
            if (text != questionField.text) questionField = atEnd(text)
        }
    var model: String
        get() = modelField.text
        set(text) {
            if (text != modelField.text) modelField = atEnd(text)
        }
    var choice by mutableStateOf<ChatChoice?>(null)
    var compactNext by mutableStateOf(false)
    var message by mutableStateOf<String?>(null)
}

/**
 * The chat that survives the activity being recreated (system font size,
 * language or display size changed; REM-016.3). It lives in memory only: it
 * is never put in saved instance state or written to disk, so it ends with
 * the process. Saved history is Rust's, and only when the user turned it on.
 */
class ChatSession : ViewModel() {
    var open = false
    var height = ChatSheetHeight.HALF
    var conversation by mutableStateOf<ChatConversation?>(null)
    var selection by mutableStateOf<String?>(null)
    var draft by mutableStateOf(ChatDraft())
}
