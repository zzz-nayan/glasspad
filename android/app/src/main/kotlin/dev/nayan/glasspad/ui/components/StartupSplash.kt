package dev.nayan.glasspad.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.dottedCharcoalBackground
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
fun StartupSplash(onFinished: () -> Unit) {
    val bodyScale = remember { Animatable(0.76f) }
    val bodyAlpha = remember { Animatable(0f) }
    val detailsScale = remember { Animatable(0.4f) }
    val detailsAlpha = remember { Animatable(0f) }
    val orangePop = remember { Animatable(0f) }
    val glowPulse = remember { Animatable(0f) }

    val gamepadPath = remember {
        PathParser().parsePathString(
            "M 328,298 L 696,298 C 800,298 866,378 868,486 C 872,602 846,718 766,718 C 694,718 670,612 614,612 L 410,612 C 354,612 330,718 258,718 C 178,718 152,602 156,486 C 158,378 224,298 328,298 Z",
        ).toPath()
    }

    val dpadPath = remember {
        PathParser().parsePathString(
            "M 299,384 L 325,384 Q 337,384 337,396 L 337,431 Q 337,435 341,435 L 376,435 Q 388,435 388,447 L 388,473 Q 388,485 376,485 L 341,485 Q 337,485 337,489 L 337,524 Q 337,536 325,536 L 299,536 Q 287,536 287,524 L 287,489 Q 287,485 283,485 L 248,485 Q 236,485 236,473 L 236,447 Q 236,435 248,435 L 283,435 Q 287,435 287,431 L 287,396 Q 287,384 299,384 Z",
        ).toPath()
    }

    LaunchedEffect(Unit) {
        launch {
            bodyAlpha.animateTo(1f, tween(240, easing = FastOutSlowInEasing))
        }
        launch {
            bodyScale.animateTo(
                1f,
                spring(dampingRatio = 0.68f, stiffness = Spring.StiffnessMediumLow),
            )
        }
        delay(150L)
        launch {
            detailsAlpha.animateTo(1f, tween(200))
        }
        launch {
            detailsScale.animateTo(
                1f,
                spring(dampingRatio = 0.70f, stiffness = Spring.StiffnessMedium),
            )
        }
        delay(170L)
        launch {
            orangePop.animateTo(
                1f,
                spring(dampingRatio = 0.55f, stiffness = Spring.StiffnessMediumLow),
            )
        }
        launch {
            glowPulse.animateTo(1f, tween(280, easing = FastOutSlowInEasing))
            glowPulse.animateTo(0.35f, tween(220))
        }
        delay(620L)
        onFinished()
    }

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .fillMaxSize()
            .dottedCharcoalBackground(),
    ) {
        Canvas(modifier = Modifier.size(210.dp)) {
            val s = size.minDimension / 1024f

            withTransform({
                scale(s, s, pivot = Offset.Zero)
                scale(bodyScale.value, bodyScale.value, pivot = Offset(512f, 512f))
            }) {
                // Soft grounding shadow
                translate(top = 26f) {
                    drawPath(
                        path = gamepadPath,
                        color = Color.Black.copy(alpha = 0.38f * bodyAlpha.value),
                    )
                }

                // 3D lower extrusion wall
                translate(top = 16f) {
                    drawPath(
                        path = gamepadPath,
                        color = Color(0xFFB4ADA0).copy(alpha = bodyAlpha.value),
                    )
                }

                // Warm-beige leather main chassis
                drawPath(
                    path = gamepadPath,
                    brush = Brush.linearGradient(
                        colors = listOf(
                            GlasspadColors.LeatherHighlight.copy(alpha = bodyAlpha.value),
                            GlasspadColors.LeatherBase.copy(alpha = bodyAlpha.value),
                            GlasspadColors.LeatherShadow.copy(alpha = bodyAlpha.value),
                        ),
                        start = Offset(220f, 280f),
                        end = Offset(800f, 720f),
                    ),
                )
                drawPath(
                    path = gamepadPath,
                    color = Color.White.copy(alpha = 0.55f * bodyAlpha.value),
                    style = Stroke(width = 3f),
                )

                // D-Pad & frosted center bar
                withTransform({
                    scale(detailsScale.value, detailsScale.value, pivot = Offset(312f, 460f))
                }) {
                    drawPath(
                        path = dpadPath,
                        color = GlasspadColors.Charcoal.copy(alpha = detailsAlpha.value),
                    )
                    drawPath(
                        path = dpadPath,
                        color = Color(0xFFBBB4A6).copy(alpha = 0.45f * detailsAlpha.value),
                        style = Stroke(width = 2f),
                    )
                }

                withTransform({
                    scale(detailsScale.value, detailsScale.value, pivot = Offset(512f, 460f))
                }) {
                    drawRoundRect(
                        color = Color(0xFF282A2F).copy(alpha = detailsAlpha.value),
                        topLeft = Offset(454f, 443f),
                        size = Size(116f, 34f),
                        cornerRadius = CornerRadius(17f, 17f),
                    )
                    drawRoundRect(
                        color = Color.White.copy(alpha = 0.25f * detailsAlpha.value),
                        topLeft = Offset(454f, 443f),
                        size = Size(116f, 34f),
                        cornerRadius = CornerRadius(17f, 17f),
                        style = Stroke(width = 2f),
                    )
                }

                // Charcoal action dot (666, 485)
                val dot1Scale = detailsScale.value
                drawCircle(
                    color = GlasspadColors.Charcoal.copy(alpha = detailsAlpha.value),
                    radius = 36f * dot1Scale,
                    center = Offset(666f, 485f),
                )

                // Signal Orange action dot (758, 433) + ambient pulse
                if (glowPulse.value > 0f) {
                    drawCircle(
                        color = GlasspadColors.SignalOrange.copy(alpha = 0.28f * glowPulse.value),
                        radius = 64f * orangePop.value,
                        center = Offset(758f, 433f),
                    )
                }
                drawCircle(
                    color = GlasspadColors.SignalOrange.copy(alpha = orangePop.value.coerceIn(0f, 1f)),
                    radius = 36f * orangePop.value,
                    center = Offset(758f, 433f),
                )
            }
        }
    }
}
