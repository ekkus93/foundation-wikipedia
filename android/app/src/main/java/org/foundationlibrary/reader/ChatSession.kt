package org.foundationlibrary.reader

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel

/**
 * What an unsent question holds. Gone when the chat is closed. A reviewed
 * request is not part of it: consent is for one request on one screen, so it
 * is reviewed again after the activity is recreated.
 */
class ChatDraft {
    /** The text fields' own state, never saved: see FieldRules.kt. */
    val questionField = TextFieldState()
    val modelField = TextFieldState()
    var question: String
        get() = questionField.text.toString()
        set(text) = questionField.replaceText(text)
    var model: String
        get() = modelField.text.toString()
        set(text) = modelField.replaceText(text)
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
