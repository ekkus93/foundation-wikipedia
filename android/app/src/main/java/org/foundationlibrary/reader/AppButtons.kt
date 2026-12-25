package org.foundationlibrary.reader

import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.TextButton
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/*
 * The app's buttons (2026-12-24, chosen by the owner from mockups): rounded
 * rectangles with 14 dp corners and a "machined" face, shaded from top to
 * bottom inside a fine rim, with a light line along the top inner edge, a
 * dark one along the bottom and a soft shadow. A large button's leading icon
 * sits in a small inset well. Pressing moves a button down 1 dp, darkens it
 * and drops the shadow, over 100 ms (at once when the system's animator
 * duration scale is 0, which Compose applies to the animation itself).
 *
 * - InkButton: the main button, near-black (white in the dark theme).
 * - AccentButton: the screen's key action, filled crimson; at most one.
 * - PaperButton: other actions, a neutral face.
 * - HeroButton: the second action on the dark hero card.
 * - TintButton: a small accent-tinted button for list rows ("Get", "Update").
 * - DangerButton: removing or deleting; a neutral face with a red outline, a
 *   bin icon and an error-coloured label, never a filled red, so it is not
 *   mistaken for the key action.
 * - LinkButton: going somewhere, text with a chevron.
 *
 * A disabled button is flat with a dashed outline: still plainly a button.
 * The colours are in ReaderTheme.kt ([ButtonFace]).
 */

private val Corner = 14.dp
private val SmallCorner = 12.dp
private val ButtonShape = RoundedCornerShape(Corner)
private val SmallShape = RoundedCornerShape(SmallCorner)
private val MainHeight = 54.dp
private val SecondaryHeight = 50.dp
private val SmallHeight = 44.dp
private const val PRESS_MILLIS = 100

/** Draws the face under a button's label. [press] runs from 0 (up) to 1 (down). */
private fun Modifier.machinedFace(
    face: ButtonFace,
    enabled: Boolean,
    corner: Dp,
    press: () -> Float,
): Modifier = drawBehind {
    val line = 1.dp.toPx()
    fun outline(inset: Float, brush: Brush, style: Stroke) = drawRoundRect(
        brush = brush,
        topLeft = Offset(inset, inset),
        size = Size(size.width - 2 * inset, size.height - 2 * inset),
        cornerRadius = CornerRadius((corner.toPx() - inset).coerceAtLeast(0f)),
        style = style,
    )
    val radius = CornerRadius(corner.toPx())
    if (!enabled) {
        drawRoundRect(color = face.disabledFill, cornerRadius = radius)
        val dashes = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx()))
        outline(line / 2, SolidColor(face.disabledOutline), Stroke(line, pathEffect = dashes))
        return@drawBehind
    }
    drawRoundRect(
        brush = Brush.verticalGradient(0f to face.top, 0.55f to face.middle, 1f to face.bottom),
        cornerRadius = radius,
    )
    // The two inner lines follow the corners and fade out down the sides.
    val edge = (corner.toPx() / size.height).coerceIn(0.05f, 0.45f)
    outline(
        line * 1.5f,
        Brush.verticalGradient(
            0f to face.highlight,
            edge to face.highlight.copy(alpha = 0f),
            1f - edge to face.shade.copy(alpha = 0f),
            1f to face.shade,
        ),
        Stroke(line),
    )
    outline(line / 2, SolidColor(face.rim), Stroke(line))
    val down = press()
    if (down > 0f) drawRoundRect(color = Color.Black.copy(alpha = 0.07f * down), cornerRadius = radius)
}

/** A leading icon; on a large button it sits in an inset well. */
@Composable
private fun LeadingIcon(icon: ImageVector, well: Color?) {
    if (well == null) {
        Icon(icon, contentDescription = null, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(8.dp))
        return
    }
    Box(
        modifier = Modifier
            .size(30.dp)
            .background(well, RoundedCornerShape(9.dp))
            .border(1.dp, Color.Black.copy(alpha = 0.1f), RoundedCornerShape(9.dp)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, modifier = Modifier.size(18.dp))
    }
    Spacer(Modifier.width(10.dp))
}

@Composable
private fun MachinedButton(
    onClick: () -> Unit,
    modifier: Modifier,
    enabled: Boolean,
    icon: ImageVector?,
    face: ButtonFace,
    minHeight: Dp,
    textStyle: TextStyle,
    small: Boolean = false,
    horizontal: Dp = 18.dp,
    content: @Composable RowScope.() -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    // Read only while drawing, so a press redraws without recomposing.
    val press = animateFloatAsState(
        targetValue = if (pressed && enabled) 1f else 0f,
        animationSpec = tween(PRESS_MILLIS, easing = LinearOutSlowInEasing),
        label = "press",
    )
    val shape = if (small) SmallShape else ButtonShape
    val color = if (enabled) face.content else face.disabledContent
    val well = when {
        icon == null || small -> null
        enabled -> face.well
        else -> face.disabledContent.copy(alpha = 0.08f)
    }
    Row(
        modifier = modifier
            .minimumInteractiveComponentSize()
            .graphicsLayer {
                translationY = 1.dp.toPx() * press.value
                shadowElevation = if (enabled) face.elevation.toPx() * (1f - press.value) else 0f
                this.shape = shape
                ambientShadowColor = face.shadow
                spotShadowColor = face.shadow
            }
            .defaultMinSize(minWidth = if (small) 76.dp else 64.dp)
            .heightIn(min = minHeight)
            .machinedFace(face, enabled, if (small) SmallCorner else Corner) { press.value }
            .clip(shape)
            .clickable(
                interactionSource = interaction,
                indication = ripple(color = face.content),
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(
                start = if (well != null) horizontal - 6.dp else horizontal,
                end = horizontal,
                top = if (small) 8.dp else 10.dp,
                bottom = if (small) 8.dp else 10.dp,
            ),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val row = this
        CompositionLocalProvider(LocalContentColor provides color) {
            ProvideTextStyle(textStyle) {
                if (icon != null) LeadingIcon(icon, well)
                row.content()
            }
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
) = MachinedButton(
    onClick, modifier, enabled, icon, MaterialTheme.colorScheme.primaryFace(), MainHeight,
    buttonText(), content = content,
)

/** The screen's one key action: filled crimson. */
@Composable
fun AccentButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    // A faint shadow under the white label, as if it were set into the face.
    val lettering = with(LocalDensity.current) {
        Shadow(Color.Black.copy(alpha = 0.28f), Offset(0f, 1.dp.toPx()))
    }
    MachinedButton(
        onClick, modifier, enabled, icon, MaterialTheme.colorScheme.accentFace(), MainHeight,
        if (enabled) buttonText().copy(shadow = lettering) else buttonText(), content = content,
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
) = MachinedButton(
    onClick, modifier, enabled, icon, MaterialTheme.colorScheme.secondaryFace(), SecondaryHeight,
    buttonText(), content = content,
)

/** The second action on the dark hero card (`primaryContainer`); only there. */
@Composable
fun HeroButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) = MachinedButton(
    onClick, modifier, enabled, icon, MaterialTheme.colorScheme.heroFace(), MainHeight,
    buttonText(), horizontal = 22.dp, content = content,
)

/** A small accent-tinted button for a list row ("Get", "Update"). */
@Composable
fun TintButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) = MachinedButton(
    onClick, modifier, enabled, icon, MaterialTheme.colorScheme.tintFace(), SmallHeight,
    buttonText().copy(
        fontWeight = FontWeight.SemiBold, fontSize = 13.sp, lineHeight = 18.sp, letterSpacing = 0.05.em,
    ),
    small = true, horizontal = 16.dp, content = content,
)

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
    val neutral = scheme.secondaryFace(content = scheme.error)
    val face = ButtonFace(
        neutral.top, neutral.middle, neutral.bottom, neutral.content,
        rim = scheme.error.copy(alpha = 0.6f),
        neutral.highlight, neutral.shade, neutral.well, neutral.shadow, neutral.elevation,
        neutral.disabledFill, neutral.disabledContent, neutral.disabledOutline,
    )
    MachinedButton(
        onClick, modifier, enabled, icon ?: Icons.Filled.Delete, face, SecondaryHeight,
        buttonText(), content = content,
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
        contentPadding = PaddingValues(start = 0.dp, end = 2.dp),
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
