package dev.nayan.glasspad.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.ui.icons.TuneVectorIcon
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface
import kotlin.math.roundToInt

@Composable
fun SettingsScreen(
    session: ControllerSession,
    onCustomizeActiveLayout: () -> Unit,
) {
    val cardShape = RoundedCornerShape(16.dp)
    val pillShape = RoundedCornerShape(50)

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp)
            .padding(top = 24.dp, bottom = 96.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        Text(
            text = "PREFERENCES",
            color = GlasspadColors.TextPrimary,
            fontSize = 22.sp,
            fontWeight = FontWeight.SemiBold,
            letterSpacing = 1.5.sp,
        )

        // Motion, Paddles, Tension & Haptics
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SectionTag(title = "Hardware & Input", dotActive = false)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .glassSurface(cardShape)
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                TogglePreferenceRow(
                    title = "TRIGGER TENSION",
                    subtitle = "Progressive resistance curve on analog triggers",
                    enabled = session.triggerTensionEnabled,
                    onToggle = { session.toggleTriggerTension() },
                )

                if (session.isGyroSupported) {
                    TogglePreferenceRow(
                        title = "GYRO / MOTION (IMU)",
                        subtitle = "Stream gyroscope & accelerometer to PC",
                        enabled = session.gyroEnabled,
                        onToggle = { session.toggleGyro() },
                    )
                }

                TogglePreferenceRow(
                    title = "BACK PADDLES (P1-P4)",
                    subtitle = "Show 4 extra rear paddles on controller pad",
                    enabled = session.paddlesEnabled,
                    onToggle = { session.togglePaddles() },
                )

                TogglePreferenceRow(
                    title = "RUMBLE HAPTICS",
                    subtitle = "Vibrate phone on PC controller feedback",
                    enabled = session.hapticsEnabled,
                    onToggle = { session.toggleHaptics() },
                )

                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "BUTTON OPACITY",
                            color = GlasspadColors.TextPrimary,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            text = "${(session.buttonOpacity * 100f).roundToInt()}%",
                            color = GlasspadColors.SignalOrange,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                    Slider(
                        value = session.buttonOpacity,
                        onValueChange = { session.updateButtonOpacity(it) },
                        valueRange = 0.10f..1.0f,
                        steps = 8,
                        colors = SliderDefaults.colors(
                            thumbColor = GlasspadColors.LeatherBase,
                            activeTrackColor = GlasspadColors.SignalOrange,
                            inactiveTrackColor = GlasspadColors.GlassFillStrong,
                        ),
                    )
                }
            }
        }

        // Per-Layout Positioning & Scale
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SectionTag(title = "Control Positions", dotActive = false)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .glassSurface(cardShape)
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = "ACTIVE: ${session.selectedLayout.title}",
                    color = GlasspadColors.TextPrimary,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = "Drag and resize sticks, D-Pad, face buttons, shoulders, or paddles.",
                    color = GlasspadColors.TextMuted,
                    fontSize = 12.sp,
                )

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Row(
                        modifier = Modifier
                            .weight(1f)
                            .height(42.dp)
                            .beigeLeatherSurface(pillShape)
                            .clickable(onClick = onCustomizeActiveLayout)
                            .padding(horizontal = 14.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TuneVectorIcon(color = GlasspadColors.LeatherInk, size = 14.dp)
                        Spacer(modifier = Modifier.width(6.dp))
                        Text(
                            text = "CUSTOMIZE",
                            color = GlasspadColors.LeatherInk,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }

                    Row(
                        modifier = Modifier
                            .height(42.dp)
                            .glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                            .clickable { session.resetCustomLayout(session.selectedLayout.id) }
                            .padding(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "RESET",
                            color = GlasspadColors.TextMuted,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun TogglePreferenceRow(
    title: String,
    subtitle: String,
    enabled: Boolean,
    onToggle: () -> Unit,
) {
    val pillShape = RoundedCornerShape(50)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable(onClick = onToggle),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            modifier = Modifier.weight(1f).padding(end = 12.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = title,
                color = GlasspadColors.TextPrimary,
                fontFamily = FontFamily.Monospace,
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
            )
            Text(
                text = subtitle,
                color = GlasspadColors.TextMuted,
                fontSize = 11.sp,
            )
        }
        Text(
            text = if (enabled) "ON" else "OFF",
            color = if (enabled) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier
                .then(
                    if (enabled) {
                        Modifier.beigeLeatherSurface(pillShape)
                    } else {
                        Modifier.glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                    },
                )
                .padding(horizontal = 14.dp, vertical = 6.dp),
        )
    }
}
