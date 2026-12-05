package dev.nayan.glasspad.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.net.DiscoveredHost
import dev.nayan.glasspad.net.LanDiscovery
import dev.nayan.glasspad.net.TransportMode
import dev.nayan.glasspad.ui.components.QrScannerDialog
import dev.nayan.glasspad.ui.icons.ArrowVectorIcon
import dev.nayan.glasspad.ui.icons.DpadMiniPreviewIcon
import dev.nayan.glasspad.ui.icons.ScanVectorIcon
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun HomeScreen(
    session: ControllerSession,
    onLaunchController: () -> Unit,
    onOpenLayouts: () -> Unit,
) {
    var discovered by remember { mutableStateOf<List<DiscoveredHost>>(emptyList()) }
    var scanning by remember { mutableStateOf(false) }
    var pairCodeInput by remember { mutableStateOf("") }
    var showManualPairDialog by remember { mutableStateOf(false) }
    var showQrScanner by remember { mutableStateOf(false) }
    val clipboard = LocalClipboardManager.current

    fun scanLan() {
        scanning = true
        LanDiscovery.scan { hosts ->
            discovered = hosts
            if (hosts.size == 1 && session.connectedHostLabel == null) {
                session.connectedHostLabel = hosts.first().name
                session.host = hosts.first().ip
                session.port = hosts.first().port
                session.persistSettings()
            }
            scanning = false
        }
    }

    LaunchedEffect(Unit) {
        scanLan()
    }

    val cardShape = RoundedCornerShape(16.dp)
    val pillShape = RoundedCornerShape(50)

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp)
            .padding(top = 18.dp, bottom = 96.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        // Header bar
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "GLASSPAD",
                color = GlasspadColors.TextPrimary,
                fontSize = 22.sp,
                fontWeight = FontWeight.SemiBold,
                letterSpacing = 1.5.sp,
            )

            Row(
                modifier = Modifier
                    .glassSurface(pillShape)
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(7.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(7.dp)
                        .clip(CircleShape)
                        .background(if (session.isConnected) GlasspadColors.SignalOrange else GlasspadColors.TextSubtle),
                )
                val badgeHost = when {
                    session.transportMode == TransportMode.TCP_ADB -> "USB-ADB"
                    session.connectedHostLabel != null -> session.connectedHostLabel!!.uppercase()
                    else -> session.host
                }
                val secSuffix = if (session.isConnected && session.isEncryptedConnection) " • ENC" else ""
                Text(
                    text = if (session.isConnected) "CONNECTED • $badgeHost$secSuffix" else "STANDBY",
                    color = GlasspadColors.TextMuted,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 10.sp,
                    letterSpacing = 0.8.sp,
                )
            }
        }

        // Connection
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SectionTag(title = "Connection", dotActive = session.isConnected)

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .glassSurface(cardShape)
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = if (session.transportMode == TransportMode.UDP) "WI-FI UDP" else "USB ADB (DIRECT)",
                        color = GlasspadColors.TextPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                    )

                    Row(
                        modifier = Modifier
                            .glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                            .clickable {
                                session.transportMode = if (session.transportMode == TransportMode.UDP) {
                                    TransportMode.TCP_ADB
                                } else {
                                    TransportMode.UDP
                                }
                                session.persistSettings()
                            }
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = if (session.transportMode == TransportMode.UDP) "SWITCH TO USB" else "SWITCH TO WI-FI",
                            color = GlasspadColors.TextMuted,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 10.sp,
                        )
                    }
                }

                // Discovered devices / endpoint row
                if (session.transportMode == TransportMode.UDP) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "AVAILABLE DEVICES",
                            color = GlasspadColors.TextMuted,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                        )
                        Row(
                            modifier = Modifier
                                .glassSurface(pillShape)
                                .clickable(enabled = !scanning) { scanLan() }
                                .padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            ScanVectorIcon(color = GlasspadColors.TextPrimary, size = 13.dp)
                            Text(
                                text = if (scanning) "SCANNING" else "SCAN",
                                color = GlasspadColors.TextPrimary,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 10.sp,
                            )
                        }
                    }

                    if (discovered.isNotEmpty()) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            discovered.forEach { item ->
                                val isSelected = session.host == item.ip
                                Row(
                                    modifier = Modifier
                                        .then(
                                            if (isSelected) {
                                                Modifier.beigeLeatherSurface(pillShape)
                                            } else {
                                                Modifier.glassSurface(pillShape)
                                            },
                                        )
                                        .clickable {
                                            session.host = item.ip
                                            session.port = item.port
                                            session.connectedHostLabel = item.name
                                            session.persistSettings()
                                        }
                                        .padding(horizontal = 12.dp, vertical = 7.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .size(6.dp)
                                            .clip(CircleShape)
                                            .background(if (isSelected) GlasspadColors.SignalOrange else GlasspadColors.TextMuted),
                                    )
                                    Text(
                                        text = "${item.name} • ${item.ip}",
                                        color = if (isSelected) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 11.sp,
                                    )
                                }
                            }
                        }
                    }

                    // Compact manual IP : Port input
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        MonospaceField(
                            label = "HOST IP",
                            value = session.host,
                            onValueChange = { session.host = it },
                            modifier = Modifier.weight(1.7f),
                        )
                        MonospaceField(
                            label = "PORT",
                            value = session.port.toString(),
                            onValueChange = { raw ->
                                raw.toIntOrNull()?.takeIf { it in 1..65535 }?.let { session.port = it }
                            },
                            modifier = Modifier.weight(0.9f),
                        )
                    }
                } else {
                    Text(
                        text = "TARGET: 127.0.0.1:${session.port} (ADB REVERSE)",
                        color = GlasspadColors.TextMuted,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                    )
                }

                session.connectionError?.let { err ->
                    Text(
                        text = err,
                        color = GlasspadColors.SignalOrange,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                    )
                }

                // Simple pair + connect / disconnect pills
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (!session.isConnected) {
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(
                                modifier = Modifier
                                    .glassSurface(pillShape)
                                    .clickable { showQrScanner = true }
                                    .padding(horizontal = 12.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    text = "SCAN QR",
                                    color = GlasspadColors.SignalOrange,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 10.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }
                            Row(
                                modifier = Modifier
                                    .glassSurface(pillShape)
                                    .clickable {
                                        pairCodeInput = ""
                                        showManualPairDialog = true
                                    }
                                    .padding(horizontal = 12.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    text = "PAIR CODE",
                                    color = GlasspadColors.TextMuted,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 10.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }
                        }
                    } else {
                        Spacer(modifier = Modifier.width(1.dp))
                    }

                    Row(
                        modifier = Modifier
                            .then(
                                if (session.isConnected) {
                                    Modifier.glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                                } else {
                                    Modifier.beigeLeatherSurface(pillShape)
                                },
                            )
                            .clickable {
                                if (session.isConnected) session.disconnect() else session.connect()
                            }
                            .padding(horizontal = 18.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(8.dp)
                                .clip(CircleShape)
                                .background(
                                    if (session.isConnected) GlasspadColors.SignalOrange else GlasspadColors.LeatherInk,
                                ),
                        )
                        Text(
                            text = if (session.isConnected) "[ DISCONNECT ]" else "[ CONNECT ]",
                            color = if (session.isConnected) GlasspadColors.TextPrimary else GlasspadColors.LeatherInk,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }

        // Controller Layout
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SectionTag(title = "Controller Layout", dotActive = false)
                Text(
                    text = "CHANGE",
                    color = GlasspadColors.TextMuted,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 10.sp,
                    modifier = Modifier
                        .clip(pillShape)
                        .clickable(onClick = onOpenLayouts)
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                )
            }

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .glassSurface(cardShape)
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Text(
                    text = "ACTIVE PRESET: ${session.selectedLayout.presetTag}",
                    color = GlasspadColors.TextPrimary,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 13.sp,
                    letterSpacing = 0.5.sp,
                )

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "TRIGGER TENSION",
                        color = GlasspadColors.TextMuted,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                    )
                    Text(
                        text = session.triggerTension.label,
                        color = GlasspadColors.TextPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        modifier = Modifier
                            .glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                            .clickable { session.cycleTriggerTension() }
                            .padding(horizontal = 12.dp, vertical = 5.dp),
                    )
                }

                if (session.isGyroSupported) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "GYRO / MOTION (IMU)",
                            color = GlasspadColors.TextMuted,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                        )
                        Text(
                            text = if (session.gyroEnabled) "ON" else "OFF",
                            color = if (session.gyroEnabled) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier
                                .then(
                                    if (session.gyroEnabled) {
                                        Modifier.beigeLeatherSurface(pillShape)
                                    } else {
                                        Modifier.glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                                    },
                                )
                                .clickable { session.toggleGyro() }
                                .padding(horizontal = 12.dp, vertical = 5.dp),
                        )
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "BACK PADDLES (P1-P4)",
                        color = GlasspadColors.TextMuted,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                    )
                    Text(
                        text = if (session.paddlesEnabled) "ON" else "OFF",
                        color = if (session.paddlesEnabled) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier
                            .then(
                                if (session.paddlesEnabled) {
                                    Modifier.beigeLeatherSurface(pillShape)
                                } else {
                                    Modifier.glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                                },
                            )
                            .clickable { session.togglePaddles() }
                            .padding(horizontal = 12.dp, vertical = 5.dp),
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    DpadMiniPreviewIcon(color = GlasspadColors.TextMuted, size = 38.dp)

                    Row(
                        modifier = Modifier
                            .weight(1f)
                            .height(48.dp)
                            .beigeLeatherSurface(RoundedCornerShape(12.dp), insetStitch = true)
                            .clickable(onClick = onLaunchController)
                            .padding(horizontal = 14.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "LAUNCH CONTROLLER PAD",
                            color = GlasspadColors.LeatherInk,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = 0.4.sp,
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        ArrowVectorIcon(color = GlasspadColors.LeatherInk, size = 15.dp)
                    }
                }
            }
        }
    }

    if (session.pairingRequired || showManualPairDialog) {
        Dialog(
            onDismissRequest = {
                showManualPairDialog = false
                session.cancelPairing()
            },
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .glassSurface(RoundedCornerShape(18.dp), fill = GlasspadColors.CharcoalDeep)
                    .padding(18.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = if (session.awaitingApproval) "APPROVAL PENDING" else "ENCRYPTED PAIRING",
                        color = GlasspadColors.TextPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    if (!session.awaitingApproval) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text(
                                text = "SCAN QR",
                                color = GlasspadColors.TextPrimary,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 10.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier
                                    .glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                                    .clickable { showQrScanner = true }
                                    .padding(horizontal = 10.dp, vertical = 5.dp),
                            )
                            Text(
                                text = "PASTE LINK",
                                color = GlasspadColors.SignalOrange,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 10.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier
                                    .glassSurface(pillShape)
                                    .clickable {
                                        val clip = clipboard.getText()?.text.orEmpty()
                                        if (clip.isNotBlank()) {
                                            pairCodeInput = clip.trim()
                                        }
                                    }
                                    .padding(horizontal = 10.dp, vertical = 5.dp),
                            )
                        }
                    }
                }

                if (session.awaitingApproval) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .glassSurface(RoundedCornerShape(12.dp))
                            .padding(14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(9.dp)
                                .clip(CircleShape)
                                .background(GlasspadColors.SignalOrange),
                        )
                        Text(
                            text = "Pairing code verified. Confirm connection on your PC (Once, Always, or Custom time).",
                            color = GlasspadColors.TextPrimary,
                            fontSize = 12.sp,
                            lineHeight = 17.sp,
                        )
                    }
                } else {
                    Text(
                        text = "Enter the 6-digit temporary code shown on your PC or paste the pair link.",
                        color = GlasspadColors.TextMuted,
                        fontSize = 12.sp,
                        lineHeight = 16.sp,
                    )

                    MonospaceField(
                        label = "6-DIGIT CODE OR PAIR URI",
                        value = pairCodeInput,
                        onValueChange = { pairCodeInput = it },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                session.pairingError?.let { err ->
                    Text(
                        text = err,
                        color = GlasspadColors.SignalOrange,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "CANCEL",
                        color = GlasspadColors.TextMuted,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        modifier = Modifier
                            .clip(pillShape)
                            .clickable {
                                showManualPairDialog = false
                                session.cancelPairing()
                            }
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    )

                    if (!session.awaitingApproval) {
                        Spacer(modifier = Modifier.width(8.dp))
                        Row(
                            modifier = Modifier
                                .beigeLeatherSurface(pillShape)
                                .clickable {
                                    showManualPairDialog = false
                                    session.submitPairingCode(pairCodeInput)
                                }
                                .padding(horizontal = 16.dp, vertical = 9.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = "PAIR & CONNECT",
                                color = GlasspadColors.LeatherInk,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                    }
                }
            }
        }
    }

    if (showQrScanner) {
        QrScannerDialog(
            onScanned = { scanned ->
                showQrScanner = false
                showManualPairDialog = false
                pairCodeInput = scanned
                session.submitPairingCode(scanned)
            },
            onDismiss = { showQrScanner = false },
        )
    }
}

@Composable
fun SectionTag(title: String, dotActive: Boolean) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        Text(
            text = title,
            color = GlasspadColors.TextMuted,
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
            letterSpacing = 1.sp,
        )
        if (dotActive) {
            Box(
                modifier = Modifier
                    .size(6.dp)
                    .clip(CircleShape)
                    .background(GlasspadColors.SignalOrange),
            )
        }
    }
}

@Composable
private fun MonospaceField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .glassSurface(RoundedCornerShape(10.dp), fill = GlasspadColors.GlassFill)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Text(
            text = label,
            color = GlasspadColors.TextSubtle,
            fontFamily = FontFamily.Monospace,
            fontSize = 9.sp,
        )
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            cursorBrush = SolidColor(GlasspadColors.SignalOrange),
            textStyle = TextStyle(
                color = GlasspadColors.TextPrimary,
                fontFamily = FontFamily.Monospace,
                fontSize = 13.sp,
            ),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}
