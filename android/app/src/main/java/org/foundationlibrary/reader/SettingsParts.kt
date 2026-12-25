package org.foundationlibrary.reader

import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.RadioButtonColors
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.SwitchColors
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextFieldColors
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.dp

/*
 * The shared shapes of Settings and the chat sheet: group headings, text
 * fields, dialogs, progress bars and error lines.
 */

/** Text fields: 14 dp corners, like the buttons. */
internal val FieldShape = RoundedCornerShape(14.dp)

/** The inset of a row or of text inside a card. */
internal val CARD_INSET = 16.dp

/** The small heading over a group of settings. */
@Composable
internal fun GroupHeading(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.padding(start = 4.dp, top = 8.dp),
    )
}

/** The explanation under a heading or a control: quiet, small text. */
@Composable
internal fun Note(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier,
    )
}

/**
 * Card fill with a rim that darkens to the theme's ink on focus. The resting
 * rim is `outline`, not the hairline: a field's edge needs 3:1 (WCAG 1.4.11).
 */
@Composable
internal fun appFieldColors(): TextFieldColors {
    val scheme = MaterialTheme.colorScheme
    return OutlinedTextFieldDefaults.colors(
        focusedContainerColor = scheme.surfaceContainerLowest,
        unfocusedContainerColor = scheme.surfaceContainerLowest,
        disabledContainerColor = scheme.surfaceContainerLowest,
        errorContainerColor = scheme.surfaceContainerLowest,
    )
}

/**
 * Every switch: off, a neutral track with a quiet thumb and a rim that stands
 * out at 3:1; on, the theme's ink with its contrasting thumb. Never the accent.
 */
@Composable
internal fun appSwitchColors(): SwitchColors {
    val scheme = MaterialTheme.colorScheme
    return SwitchDefaults.colors(
        uncheckedTrackColor = scheme.outlineVariant,
        uncheckedThumbColor = scheme.onSurfaceVariant,
        uncheckedBorderColor = scheme.outline,
        checkedTrackColor = scheme.primary,
        checkedThumbColor = scheme.onPrimary,
        checkedBorderColor = scheme.primary,
    )
}

/** Every radio button: chosen in the theme's ink. */
@Composable
internal fun appRadioColors(): RadioButtonColors {
    val scheme = MaterialTheme.colorScheme
    return RadioButtonDefaults.colors(
        selectedColor = scheme.primary,
        unselectedColor = scheme.onSurfaceVariant,
    )
}

/** A question before something is done: card surface, rimmed, app buttons. */
@Composable
internal fun AppDialog(
    onDismissRequest: () -> Unit,
    title: String,
    text: String,
    confirmButton: @Composable () -> Unit,
    dismissButton: @Composable () -> Unit,
    /** The thing asked about, when its name is long: the body's first line. */
    name: String? = null,
) {
    AppDialog(onDismissRequest, title, confirmButton, dismissButton) {
        name?.let { Text(it, style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold)) }
        Text(text)
    }
}

/** As above, with a body of several parts. */
@Composable
internal fun AppDialog(
    onDismissRequest: () -> Unit,
    title: String,
    confirmButton: @Composable () -> Unit,
    dismissButton: @Composable () -> Unit,
    body: @Composable ColumnScope.() -> Unit,
) {
    val shape = RoundedCornerShape(24.dp)
    AlertDialog(
        modifier = Modifier.focusRing()
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape),
        onDismissRequest = onDismissRequest,
        shape = shape,
        containerColor = MaterialTheme.colorScheme.surfaceContainerLowest,
        tonalElevation = 0.dp,
        // Smaller than a page's title, so that a pack's name fits its line.
        title = {
            Text(
                title,
                style = MaterialTheme.typography.titleLarge.copy(
                    fontSize = 20.sp,
                    lineHeight = 26.sp,
                    lineBreak = LineBreak.Heading,
                ),
            )
        },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(6.dp),
                content = body,
            )
        },
        confirmButton = confirmButton,
        dismissButton = dismissButton,
    )
}

/** A thin bar; a null [fraction] is work of unknown length. */
@Composable
internal fun ThinProgress(fraction: Float?, modifier: Modifier = Modifier) {
    val track = MaterialTheme.colorScheme.surfaceContainerHighest
    if (fraction == null) {
        LinearProgressIndicator(modifier = modifier.fillMaxWidth(), trackColor = track)
    } else {
        LinearProgressIndicator(
            progress = { fraction },
            modifier = modifier.fillMaxWidth(),
            trackColor = track,
        )
    }
}

/**
 * Something that went wrong. The accent is red too, so an error always has
 * an icon and words, never colour alone.
 */
@Composable
internal fun ErrorLine(text: String, modifier: Modifier = Modifier, textModifier: Modifier = Modifier, maxLines: Int = Int.MAX_VALUE) {
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Icon(
            Icons.Filled.Warning,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.error,
            modifier = Modifier.size(18.dp),
        )
        Text(
            text,
            color = MaterialTheme.colorScheme.error,
            maxLines = maxLines,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
            modifier = textModifier,
        )
    }
}
