package dev.nayan.glasspad.ui.icons

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.model.FaceGlyph

@Composable
fun HomeVectorIcon(color: Color, size: Dp = 20.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.095f, cap = StrokeCap.Round, join = StrokeJoin.Round)
        val path = Path().apply {
            moveTo(w * 0.16f, h * 0.45f)
            lineTo(w * 0.50f, h * 0.16f)
            lineTo(w * 0.84f, h * 0.45f)
            lineTo(w * 0.84f, h * 0.84f)
            lineTo(w * 0.60f, h * 0.84f)
            lineTo(w * 0.60f, h * 0.58f)
            lineTo(w * 0.40f, h * 0.58f)
            lineTo(w * 0.40f, h * 0.84f)
            lineTo(w * 0.16f, h * 0.84f)
            close()
        }
        drawPath(path, color = color, style = stroke)
    }
}

@Composable
fun LayoutsVectorIcon(color: Color, size: Dp = 20.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.09f, cap = StrokeCap.Round, join = StrokeJoin.Round)
        val box = Size(w * 0.30f, h * 0.30f)
        val r = CornerRadius(w * 0.07f, w * 0.07f)
        drawRoundRect(color, Offset(w * 0.14f, h * 0.14f), box, r, style = stroke)
        drawRoundRect(color, Offset(w * 0.56f, h * 0.14f), box, r, style = stroke)
        drawRoundRect(color, Offset(w * 0.14f, h * 0.56f), box, r, style = stroke)
        drawRoundRect(color, Offset(w * 0.56f, h * 0.56f), box, r, style = stroke)
    }
}

@Composable
fun GamepadVectorIcon(color: Color, size: Dp = 18.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.09f, cap = StrokeCap.Round, join = StrokeJoin.Round)
        drawRoundRect(
            color = color,
            topLeft = Offset(w * 0.10f, h * 0.28f),
            size = Size(w * 0.80f, h * 0.46f),
            cornerRadius = CornerRadius(w * 0.22f, w * 0.22f),
            style = stroke,
        )
        // Left D-pad cross
        drawLine(color, Offset(w * 0.26f, h * 0.51f), Offset(w * 0.38f, h * 0.51f), strokeWidth = w * 0.08f, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.32f, h * 0.45f), Offset(w * 0.32f, h * 0.57f), strokeWidth = w * 0.08f, cap = StrokeCap.Round)
        // Right action dots
        drawCircle(color, radius = w * 0.045f, center = Offset(w * 0.66f, h * 0.46f))
        drawCircle(color, radius = w * 0.045f, center = Offset(w * 0.74f, h * 0.55f))
    }
}

@Composable
fun ArrowVectorIcon(color: Color, pointLeft: Boolean = false, size: Dp = 16.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.11f, cap = StrokeCap.Round, join = StrokeJoin.Round)
        val path = Path().apply {
            if (pointLeft) {
                moveTo(w * 0.80f, h * 0.50f)
                lineTo(w * 0.22f, h * 0.50f)
                moveTo(w * 0.46f, h * 0.24f)
                lineTo(w * 0.20f, h * 0.50f)
                lineTo(w * 0.46f, h * 0.76f)
            } else {
                moveTo(w * 0.20f, h * 0.50f)
                lineTo(w * 0.78f, h * 0.50f)
                moveTo(w * 0.54f, h * 0.24f)
                lineTo(w * 0.80f, h * 0.50f)
                lineTo(w * 0.54f, h * 0.76f)
            }
        }
        drawPath(path, color = color, style = stroke)
    }
}

@Composable
fun ScanVectorIcon(color: Color, size: Dp = 16.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.10f, cap = StrokeCap.Round)
        drawArc(
            color = color,
            startAngle = -50f,
            sweepAngle = 280f,
            useCenter = false,
            topLeft = Offset(w * 0.16f, h * 0.16f),
            size = Size(w * 0.68f, h * 0.68f),
            style = stroke,
        )
        drawLine(color, Offset(w * 0.72f, h * 0.18f), Offset(w * 0.82f, h * 0.34f), strokeWidth = w * 0.10f, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.82f, h * 0.34f), Offset(w * 0.65f, h * 0.36f), strokeWidth = w * 0.10f, cap = StrokeCap.Round)
    }
}

@Composable
fun QrCodeVectorIcon(color: Color, size: Dp = 18.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.10f, cap = StrokeCap.Round, join = StrokeJoin.Round)
        val finder = Size(w * 0.28f, h * 0.28f)
        val r = CornerRadius(w * 0.05f, w * 0.05f)
        drawRoundRect(color, Offset(w * 0.14f, h * 0.14f), finder, r, style = stroke)
        drawRoundRect(color, Offset(w * 0.58f, h * 0.14f), finder, r, style = stroke)
        drawRoundRect(color, Offset(w * 0.14f, h * 0.58f), finder, r, style = stroke)
        drawRect(color, topLeft = Offset(w * 0.58f, h * 0.58f), size = Size(w * 0.12f, h * 0.12f))
        drawRect(color, topLeft = Offset(w * 0.74f, h * 0.58f), size = Size(w * 0.12f, h * 0.12f))
        drawRect(color, topLeft = Offset(w * 0.58f, h * 0.74f), size = Size(w * 0.12f, h * 0.12f))
        drawRect(color, topLeft = Offset(w * 0.74f, h * 0.74f), size = Size(w * 0.12f, h * 0.12f))
    }
}

@Composable
fun SettingsVectorIcon(color: Color, size: Dp = 20.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.095f, cap = StrokeCap.Round)
        val cx = w / 2f
        val cy = h / 2f
        drawCircle(color, radius = w * 0.16f, center = Offset(cx, cy), style = stroke)
        drawCircle(color, radius = w * 0.31f, center = Offset(cx, cy), style = stroke)
        for (i in 0 until 6) {
            val angle = i * (Math.PI / 3.0)
            val cosA = kotlin.math.cos(angle).toFloat()
            val sinA = kotlin.math.sin(angle).toFloat()
            drawLine(
                color = color,
                start = Offset(cx + cosA * w * 0.31f, cy + sinA * h * 0.31f),
                end = Offset(cx + cosA * w * 0.43f, cy + sinA * h * 0.43f),
                strokeWidth = w * 0.10f,
                cap = StrokeCap.Round,
            )
        }
    }
}

@Composable
fun TuneVectorIcon(color: Color, size: Dp = 15.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val sw = w * 0.10f
        drawLine(color, Offset(w * 0.14f, h * 0.30f), Offset(w * 0.86f, h * 0.30f), strokeWidth = sw, cap = StrokeCap.Round)
        drawCircle(color, radius = w * 0.11f, center = Offset(w * 0.36f, h * 0.30f))
        drawLine(color, Offset(w * 0.14f, h * 0.70f), Offset(w * 0.86f, h * 0.70f), strokeWidth = sw, cap = StrokeCap.Round)
        drawCircle(color, radius = w * 0.11f, center = Offset(w * 0.66f, h * 0.70f))
    }
}

@Composable
fun DpadMiniPreviewIcon(color: Color, size: Dp = 36.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = 1.6f, join = StrokeJoin.Round)
        val r = CornerRadius(4f, 4f)
        val bw = w * 0.26f
        val bh = h * 0.26f
        // Up, Down, Left, Right miniature capsules
        drawRoundRect(color, Offset(w * 0.37f, h * 0.08f), Size(bw, bh), r, style = stroke)
        drawRoundRect(color, Offset(w * 0.37f, h * 0.66f), Size(bw, bh), r, style = stroke)
        drawRoundRect(color, Offset(w * 0.08f, h * 0.37f), Size(bw, bh), r, style = stroke)
        drawRoundRect(color, Offset(w * 0.66f, h * 0.37f), Size(bw, bh), r, style = stroke)
    }
}

@Composable
fun DirectionTriangleIcon(direction: Int, color: Color, size: Dp = 14.dp) {
    // 0=Up, 1=Right, 2=Down, 3=Left
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val path = Path().apply {
            when (direction) {
                0 -> {
                    moveTo(w * 0.50f, h * 0.20f)
                    lineTo(w * 0.82f, h * 0.76f)
                    lineTo(w * 0.18f, h * 0.76f)
                }
                1 -> {
                    moveTo(w * 0.80f, h * 0.50f)
                    lineTo(w * 0.24f, h * 0.18f)
                    lineTo(w * 0.24f, h * 0.82f)
                }
                2 -> {
                    moveTo(w * 0.50f, h * 0.80f)
                    lineTo(w * 0.82f, h * 0.24f)
                    lineTo(w * 0.18f, h * 0.24f)
                }
                else -> {
                    moveTo(w * 0.20f, h * 0.50f)
                    lineTo(w * 0.76f, h * 0.18f)
                    lineTo(w * 0.76f, h * 0.82f)
                }
            }
            close()
        }
        drawPath(path, color = color)
    }
}

@Composable
fun FaceGlyphVector(glyph: FaceGlyph, color: Color, size: Dp = 22.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val sw = w * 0.105f
        val stroke = Stroke(width = sw, cap = StrokeCap.Round, join = StrokeJoin.Round)
        when (glyph) {
            FaceGlyph.PS_TRIANGLE -> {
                val p = Path().apply {
                    moveTo(w * 0.50f, h * 0.18f)
                    lineTo(w * 0.84f, h * 0.78f)
                    lineTo(w * 0.16f, h * 0.78f)
                    close()
                }
                drawPath(p, color = color, style = stroke)
            }
            FaceGlyph.PS_CIRCLE -> {
                drawCircle(color = color, radius = w * 0.31f, center = Offset(w * 0.5f, h * 0.5f), style = stroke)
            }
            FaceGlyph.PS_CROSS -> {
                drawLine(color, Offset(w * 0.24f, h * 0.24f), Offset(w * 0.76f, h * 0.76f), strokeWidth = sw, cap = StrokeCap.Round)
                drawLine(color, Offset(w * 0.76f, h * 0.24f), Offset(w * 0.24f, h * 0.76f), strokeWidth = sw, cap = StrokeCap.Round)
            }
            FaceGlyph.PS_SQUARE -> {
                drawRect(
                    color = color,
                    topLeft = Offset(w * 0.22f, h * 0.22f),
                    size = Size(w * 0.56f, h * 0.56f),
                    style = stroke,
                )
            }
            FaceGlyph.XBOX_Y -> {
                drawLine(color, Offset(w * 0.26f, h * 0.22f), Offset(w * 0.50f, h * 0.52f), strokeWidth = sw, cap = StrokeCap.Round)
                drawLine(color, Offset(w * 0.74f, h * 0.22f), Offset(w * 0.50f, h * 0.52f), strokeWidth = sw, cap = StrokeCap.Round)
                drawLine(color, Offset(w * 0.50f, h * 0.52f), Offset(w * 0.50f, h * 0.80f), strokeWidth = sw, cap = StrokeCap.Round)
            }
            FaceGlyph.XBOX_X -> {
                drawLine(color, Offset(w * 0.26f, h * 0.22f), Offset(w * 0.74f, h * 0.78f), strokeWidth = sw, cap = StrokeCap.Round)
                drawLine(color, Offset(w * 0.74f, h * 0.22f), Offset(w * 0.26f, h * 0.78f), strokeWidth = sw, cap = StrokeCap.Round)
            }
            FaceGlyph.XBOX_A -> {
                val p = Path().apply {
                    moveTo(w * 0.24f, h * 0.78f)
                    lineTo(w * 0.50f, h * 0.20f)
                    lineTo(w * 0.76f, h * 0.78f)
                }
                drawPath(p, color = color, style = stroke)
                drawLine(color, Offset(w * 0.34f, h * 0.58f), Offset(w * 0.66f, h * 0.58f), strokeWidth = sw, cap = StrokeCap.Round)
            }
            FaceGlyph.XBOX_B -> {
                // Crisp vector B
                val stem = Path().apply {
                    moveTo(w * 0.30f, h * 0.22f)
                    lineTo(w * 0.30f, h * 0.78f)
                    moveTo(w * 0.30f, h * 0.22f)
                    lineTo(w * 0.56f, h * 0.22f)
                    quadraticTo(w * 0.74f, h * 0.22f, w * 0.74f, h * 0.36f)
                    quadraticTo(w * 0.74f, h * 0.50f, w * 0.56f, h * 0.50f)
                    lineTo(w * 0.30f, h * 0.50f)
                    moveTo(w * 0.58f, h * 0.50f)
                    quadraticTo(w * 0.76f, h * 0.50f, w * 0.76f, h * 0.64f)
                    quadraticTo(w * 0.76f, h * 0.78f, w * 0.56f, h * 0.78f)
                    lineTo(w * 0.30f, h * 0.78f)
                }
                drawPath(stem, color = color, style = stroke)
            }
        }
    }
}
