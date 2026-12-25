package org.foundationlibrary.reader

import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp

/*
 * REM-021.6: an error message is a sentence, sometimes with the technical
 * detail Rust gave under it. Both travel as one string (through results,
 * summaries and notifications), the detail on its own line behind a mark that
 * shows as nothing where a string is drawn as it is.
 */

private const val ERROR_DETAIL_MARK = '\u2063'

/** What to add to a sentence to carry [detail] with it. */
internal fun errorDetail(detail: String): String =
    if (detail.isBlank()) "" else "\n$ERROR_DETAIL_MARK$detail"

/** A run of a message's lines: sentences, or one detail. */
internal data class ErrorPart(val text: String, val isDetail: Boolean)

internal fun errorParts(message: String): List<ErrorPart> {
    val parts = mutableListOf<ErrorPart>()
    for (line in message.split('\n')) {
        val detail = line.startsWith(ERROR_DETAIL_MARK)
        val last = parts.lastOrNull()
        when {
            detail -> parts += ErrorPart(line.substring(1), true)
            last == null || last.isDetail -> parts += ErrorPart(line, false)
            else -> parts[parts.lastIndex] = ErrorPart("${last.text}\n$line", false)
        }
    }
    return parts
}

/** [message] as one plain string with its details labelled, for a notification or snackbar. */
internal fun plainErrorMessage(resources: Resources, message: String): String =
    errorParts(message).joinToString("\n") {
        if (it.isDetail) resources.getString(R.string.error_details, it.text) else it.text
    }

/**
 * [message], each detail on a quiet line of its own that can be selected and
 * copied. Screen readers reach the sentence before its detail.
 */
@Composable
internal fun ErrorText(
    message: String,
    modifier: Modifier = Modifier,
    style: TextStyle = LocalTextStyle.current,
    color: Color = Color.Unspecified,
) {
    val parts = errorParts(message)
    if (parts.none { it.isDetail }) {
        Text(message, modifier = modifier, style = style, color = color)
        return
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for (part in parts) {
            if (part.isDetail) {
                SelectionContainer {
                    Text(
                        stringResource(R.string.error_details, part.text),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            } else {
                Text(part.text, style = style, color = color)
            }
        }
    }
}
