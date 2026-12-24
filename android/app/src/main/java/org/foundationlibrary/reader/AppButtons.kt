package org.foundationlibrary.reader

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/*
 * The app's buttons (2026-12-24, chosen by the owner from mockups): rounded
 * rectangles with 14 dp corners. Near-black and white, with the crimson
 * accent kept for a screen's one key action.
 *
 * - InkButton: the main button, near-black (white in the dark theme).
 * - AccentButton: the screen's key action, filled crimson; at most one.
 * - PaperButton: other actions, a neutral face with a fine rim.
 * - TintButton: a small accent-tinted button for list rows ("Get", "Update").
 * - DangerButton: removing or deleting; outlined, with a bin icon and an
 *   error-coloured label, never a filled red, so it is not mistaken for the
 *   key action.
 * - LinkButton: going somewhere, text with a chevron.
 *
 * A disabled button is flat with a dashed outline: still plainly a button.
 */

private val Corner = 14.dp
private val ButtonShape = RoundedCornerShape(Corner)
private val ButtonPadding = PaddingValues(horizontal = 18.dp, vertical = 10.dp)
private val MainHeight = 54.dp
private val SecondaryHeight = 50.dp
private val SmallHeight = 44.dp

/** A dashed outline drawn around a disabled button. */
@Composable
private fun Modifier.disabledOutline(enabled: Boolean): Modifier {
    if (enabled) return this
    val color = MaterialTheme.colorScheme.outline
    return drawWithContent {
        drawContent()
        val stroke = 1.dp.toPx()
        drawRoundRect(
            color = color,
            topLeft = Offset(stroke / 2, stroke / 2),
            size = Size(size.width - stroke, size.height - stroke),
            cornerRadius = CornerRadius(Corner.toPx()),
            style = Stroke(
                width = stroke,
                pathEffect = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx())),
            ),
        )
    }
}

@Composable
private fun AppButton(
    onClick: () -> Unit,
    modifier: Modifier,
    enabled: Boolean,
    icon: ImageVector?,
    minHeight: Dp,
    container: Color,
    contentColor: Color,
    rim: Color?,
    textStyle: TextStyle,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    Button(
        onClick = onClick,
        modifier = modifier.heightIn(min = minHeight).disabledOutline(enabled),
        enabled = enabled,
        shape = ButtonShape,
        colors = ButtonDefaults.buttonColors(
            containerColor = container,
            contentColor = contentColor,
            disabledContainerColor = scheme.surfaceContainerHigh,
            disabledContentColor = scheme.onSurfaceVariant,
        ),
        border = if (enabled && rim != null) BorderStroke(1.dp, rim) else null,
        elevation = null,
        contentPadding = ButtonPadding,
    ) {
        val row = this
        ProvideTextStyle(textStyle) {
            if (icon != null) {
                Icon(icon, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
            }
            row.content()
        }
    }
}

@Composable
private fun buttonText(): TextStyle = MaterialTheme.typography.labelLarge.copy(
    fontWeight = FontWeight.SemiBold,
    fontSize = 16.sp,
    lineHeight = 22.sp,
    letterSpacing = (-0.01).em,
)

/** The main button: near-black (white in the dark theme). */
@Composable
fun InkButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    AppButton(
        onClick, modifier, enabled, icon, MainHeight,
        scheme.primary, scheme.onPrimary, null, buttonText(), content,
    )
}

/** The screen's one key action: filled crimson. */
@Composable
fun AccentButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    AppButton(
        onClick, modifier, enabled, icon, MainHeight,
        scheme.tertiary, scheme.onTertiary, null, buttonText(), content,
    )
}

/** Any other action: a neutral face with a fine rim. */
@Composable
fun PaperButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    AppButton(
        onClick, modifier, enabled, icon, SecondaryHeight,
        scheme.surfaceContainerLowest, scheme.onSurface, scheme.outlineVariant, buttonText(), content,
    )
}

/** A small accent-tinted button for a list row ("Get", "Update"). */
@Composable
fun TintButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    AppButton(
        onClick, modifier, enabled, icon, SmallHeight,
        scheme.tertiaryContainer, scheme.onTertiaryContainer,
        scheme.onTertiaryContainer.copy(alpha = 0.3f),
        buttonText().copy(fontSize = 13.sp, lineHeight = 18.sp, letterSpacing = 0.05.em),
        content,
    )
}

/** An action that removes or deletes something: outlined, with a bin. */
@Composable
fun DangerButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    AppButton(
        onClick, modifier, enabled, icon ?: Icons.Filled.Delete, SecondaryHeight,
        scheme.surfaceContainerLowest, scheme.error, scheme.error.copy(alpha = 0.6f), buttonText(), content,
    )
}

/** Going somewhere: text with a chevron. */
@Composable
fun LinkButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) {
    TextButton(
        onClick = onClick,
        modifier = modifier.heightIn(min = 48.dp),
        enabled = enabled,
        shape = ButtonShape,
        colors = ButtonDefaults.textButtonColors(
            contentColor = MaterialTheme.colorScheme.onSurface,
            disabledContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
        ),
        contentPadding = PaddingValues(start = 4.dp, end = 2.dp),
    ) {
        ProvideTextStyle(buttonText().copy(fontSize = 15.sp)) {
            content()
        }
        Icon(
            Icons.AutoMirrored.Filled.KeyboardArrowRight,
            contentDescription = null,
            modifier = Modifier.size(18.dp),
        )
    }
}
