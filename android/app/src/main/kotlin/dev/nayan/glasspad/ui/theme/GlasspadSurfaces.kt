package dev.nayan.glasspad.ui.theme

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Warm dark charcoal canvas with a subtle dotted beige micro-grid for quiet depth.
 */
fun Modifier.dottedCharcoalBackground(
    baseColor: Color = GlasspadColors.Charcoal,
    dotAlpha: Float = 0.07f,
): Modifier = this
    .background(baseColor)
    .drawWithCache {
        val spacing = 22.dp.toPx()
        val dotRadius = 1.1.dp.toPx()
        val dotColor = GlasspadColors.LeatherBase.copy(alpha = dotAlpha)

        onDrawBehind {
            var y = spacing * 0.6f
            while (y < size.height) {
                var x = spacing * 0.6f
                while (x < size.width) {
                    drawCircle(
                        color = dotColor,
                        radius = dotRadius,
                        center = Offset(x, y),
                    )
                    x += spacing
                }
                y += spacing
            }
        }
    }

/**
 * Frosted dark glass surface with directional specular hairline border.
 */
fun Modifier.glassSurface(
    shape: Shape,
    fill: Color = GlasspadColors.GlassFill,
    borderWidth: Dp = 1.dp,
): Modifier = this
    .clip(shape)
    .background(
        brush = Brush.verticalGradient(
            colors = listOf(
                fill.copy(alpha = (fill.alpha * 1.35f).coerceAtMost(0.36f)),
                fill,
            ),
        ),
    )
    .border(
        width = borderWidth,
        brush = Brush.verticalGradient(
            colors = listOf(
                GlasspadColors.GlassBorderTop,
                GlasspadColors.GlassBorderBottom,
            ),
        ),
        shape = shape,
    )

/**
 * Warm beige pebbled-leather tactile surface with deterministic micro-grain & subtle inner sheen.
 */
fun Modifier.beigeLeatherSurface(
    shape: Shape,
    insetStitch: Boolean = false,
): Modifier = this
    .clip(shape)
    .background(
        brush = Brush.linearGradient(
            colors = listOf(
                GlasspadColors.LeatherHighlight,
                GlasspadColors.LeatherBase,
                GlasspadColors.LeatherShadow,
            ),
            start = Offset.Zero,
            end = Offset(240f, 240f),
        ),
    )
    .drawWithCache {
        val step = 5.dp.toPx()
        val boxW = size.width
        val boxH = size.height
        val grains = buildList {
            var idx = 0
            var gy = step * 0.5f
            while (gy < boxH) {
                var gx = step * 0.5f
                while (gx < boxW) {
                    val hash = ((idx * 1103515245 + 12345) ushr 16) and 0x7FFF
                    val jx = ((hash % 11) - 5) * 0.32f
                    val jy = (((hash / 11) % 11) - 5) * 0.32f
                    val alpha = if (hash % 3 == 0) 0.11f else 0.05f
                    add(Triple(Offset(gx + jx, gy + jy), (hash % 2 + 1) * 0.7f, alpha))
                    gx += step
                    idx++
                }
                gy += step
            }
        }

        onDrawWithContent {
            drawContent()
            for ((pt, r, alpha) in grains) {
                drawCircle(
                    color = Color.Black.copy(alpha = alpha),
                    radius = r,
                    center = pt,
                )
            }
            if (insetStitch) {
                val inset = 4.dp.toPx()
                drawRect(
                    color = Color.Black.copy(alpha = 0.08f),
                    topLeft = Offset(inset, inset),
                    size = androidx.compose.ui.geometry.Size(
                        (size.width - inset * 2).coerceAtLeast(0f),
                        (size.height - inset * 2).coerceAtLeast(0f),
                    ),
                    style = Stroke(
                        width = 1.dp.toPx(),
                        pathEffect = PathEffect.dashPathEffect(floatArrayOf(6f, 6f), 0f),
                    ),
                )
            }
        }
    }
    .border(
        width = 1.dp,
        brush = Brush.verticalGradient(
            colors = listOf(
                Color.White.copy(alpha = 0.65f),
                GlasspadColors.LeatherShadow,
            ),
        ),
        shape = shape,
    )
