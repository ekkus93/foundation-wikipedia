package org.foundationlibrary.reader

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** QA-001: the smallest height of a row that is one touch target. */
val MIN_TOUCH_ROW = 48.dp

/**
 * QA-001: a full-width row that chooses one option of a group. TalkBack
 * announces it as a radio button with its label and whether it is
 * selected, and it is at least [MIN_TOUCH_ROW] tall. Its `RadioButton`
 * takes `onClick = null`.
 */
fun Modifier.choiceRow(selected: Boolean, enabled: Boolean = true, onClick: () -> Unit): Modifier =
    fillMaxWidth()
        .heightIn(min = MIN_TOUCH_ROW)
        .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)

/**
 * QA-001: a full-width row that turns a setting on or off, labelled by its
 * text: TalkBack reads the label with the switch's state, and the whole
 * row is one touch target at least [MIN_TOUCH_ROW] tall. Its `Switch`
 * takes `onCheckedChange = null`.
 */
fun Modifier.switchRow(
    checked: Boolean,
    enabled: Boolean = true,
    onCheckedChange: (Boolean) -> Unit,
): Modifier =
    fillMaxWidth()
        .heightIn(min = MIN_TOUCH_ROW)
        .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onCheckedChange)

/**
 * QA-001: a text field's name for screen readers. A field's visible label
 * is not exposed when the field is empty and a password, or when it is
 * scrolled partly off screen, so every field names itself with its label.
 */
fun Modifier.fieldName(name: String): Modifier = semantics { contentDescription = name }
