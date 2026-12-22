package org.foundationlibrary.reader

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/*
 * The app's buttons (2026-12-09, chosen by the owner from a mock-up):
 * "bookbinding" shapes with gently rounded corners instead of Material's
 * pills, in the ink-and-paper colours.
 *
 * - InkButton: the screen's main action, solid ink.
 * - PaperButton: other actions, a paper-toned fill with a fine border.
 * - DangerButton: actions that remove or delete, in a muted red.
 * - LinkButton: going somewhere, text with a chevron.
 *
 * A disabled button keeps a dashed outline, so it still reads as a button.
 */

private val ButtonShape = RoundedCornerShape(10.dp)
private val ButtonPadding = PaddingValues(horizontal = 18.dp, vertical = 10.dp)
private val MinButtonHeight = 48.dp

@Composable
private fun darkScheme(): Boolean = MaterialTheme.colorScheme.background.luminance() < 0.5f

@Composable
private fun disabledContent(): Color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.45f)

/** A dashed outline drawn around a disabled button. */
@Composable
private fun Modifier.disabledOutline(enabled: Boolean): Modifier {
    if (enabled) return this
    val color = MaterialTheme.colorScheme.outline.copy(alpha = 0.6f)
    return drawWithContent {
        drawContent()
        val stroke = 1.dp.toPx()
        drawRoundRect(
            color = color,
            topLeft = Offset(stroke / 2, stroke / 2),
            size = Size(size.width - stroke, size.height - stroke),
            cornerRadius = CornerRadius(10.dp.toPx()),
            style = Stroke(
                width = stroke,
                pathEffect = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx())),
            ),
        )
    }
}

@Composable
private fun ButtonLabel(
    icon: ImageVector?,
    iconTint: Color?,
    content: @Composable RowScope.() -> Unit,
    row: RowScope,
) {
    val style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
    ProvideTextStyle(style) {
        if (icon != null) {
            Icon(
                icon,
                contentDescription = null,
                modifier = Modifier.size(19.dp),
                tint = iconTint ?: androidx.compose.material3.LocalContentColor.current,
            )
            Spacer(Modifier.width(9.dp))
        }
        content(row)
    }
}

/** The screen's main action: solid ink (a deep ink fill in dark mode). */
@Composable
fun InkButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val dark = darkScheme()
    Button(
        onClick = onClick,
        modifier = modifier.heightIn(min = MinButtonHeight).disabledOutline(enabled),
        enabled = enabled,
        shape = ButtonShape,
        colors = ButtonDefaults.buttonColors(
            containerColor = if (dark) scheme.primaryContainer else scheme.primary,
            contentColor = if (dark) scheme.onPrimaryContainer else scheme.onPrimary,
            disabledContainerColor = Color.Transparent,
            disabledContentColor = disabledContent(),
        ),
        border = if (enabled && dark) BorderStroke(1.dp, scheme.primary.copy(alpha = 0.35f)) else null,
        contentPadding = ButtonPadding,
    ) { ButtonLabel(icon, null, content, this) }
}

/** Any other action: paper-toned, with a fine border. */
@Composable
fun PaperButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    Button(
        onClick = onClick,
        modifier = modifier.heightIn(min = MinButtonHeight).disabledOutline(enabled),
        enabled = enabled,
        shape = ButtonShape,
        colors = ButtonDefaults.buttonColors(
            containerColor = scheme.surfaceContainerHigh,
            contentColor = scheme.onSurface,
            disabledContainerColor = Color.Transparent,
            disabledContentColor = disabledContent(),
        ),
        border = if (enabled) BorderStroke(1.dp, scheme.outlineVariant) else null,
        elevation = null,
        contentPadding = ButtonPadding,
    ) { ButtonLabel(icon, if (enabled) scheme.primary else null, content, this) }
}

/** An action that removes or deletes something: muted red. */
@Composable
fun DangerButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    Button(
        onClick = onClick,
        modifier = modifier.heightIn(min = MinButtonHeight).disabledOutline(enabled),
        enabled = enabled,
        shape = ButtonShape,
        colors = ButtonDefaults.buttonColors(
            containerColor = scheme.error.copy(alpha = 0.12f).compositeOver(scheme.surface),
            contentColor = scheme.error,
            disabledContainerColor = Color.Transparent,
            disabledContentColor = disabledContent(),
        ),
        border = if (enabled) BorderStroke(1.dp, scheme.error.copy(alpha = 0.35f)) else null,
        elevation = null,
        contentPadding = ButtonPadding,
    ) { ButtonLabel(icon, null, content, this) }
}

/** Going somewhere: link-coloured text with a chevron. */
@Composable
fun LinkButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) {
    TextButton(
        onClick = onClick,
        modifier = modifier.heightIn(min = MinButtonHeight),
        enabled = enabled,
        shape = ButtonShape,
        contentPadding = PaddingValues(start = 4.dp, end = 2.dp),
    ) {
        ProvideTextStyle(MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold, fontSize = 15.sp)) {
            content()
        }
        Icon(
            Icons.AutoMirrored.Filled.KeyboardArrowRight,
            contentDescription = null,
            modifier = Modifier.size(18.dp),
        )
    }
}

/** One entry of a [SettingsMenu]. */
class SettingsMenuEntry(
    val title: String,
    val description: String,
    val icon: ImageVector,
    val onClick: () -> Unit,
)

/** A grouped list of places to go, each with an icon, a description and a chevron. */
@Composable
fun SettingsMenu(entries: List<SettingsMenuEntry>, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    // Large text on a phone leaves too little room beside the icon and the
    // chevron to keep words whole; both are decoration, so they go (REM-016.3).
    val decorated = LocalDensity.current.fontScale <= 1.3f || LocalConfiguration.current.screenWidthDp >= 480
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(16.dp),
        color = scheme.surfaceContainerLow,
        border = BorderStroke(1.dp, scheme.outlineVariant),
    ) {
        Column {
            entries.forEachIndexed { index, entry ->
                if (index > 0) HorizontalDivider(color = scheme.outlineVariant)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 64.dp)
                        .clickable(role = Role.Button, onClick = entry.onClick)
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    if (decorated) Box(
                        modifier = Modifier
                            .size(38.dp)
                            .background(scheme.secondaryContainer, RoundedCornerShape(10.dp)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            entry.icon,
                            contentDescription = null,
                            modifier = Modifier.size(21.dp),
                            tint = scheme.onSecondaryContainer,
                        )
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            entry.title,
                            style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium),
                        )
                        Text(
                            entry.description,
                            style = MaterialTheme.typography.bodySmall,
                            color = scheme.onSurfaceVariant,
                        )
                    }
                    if (decorated) Icon(
                        Icons.AutoMirrored.Filled.KeyboardArrowRight,
                        contentDescription = null,
                        tint = scheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}
