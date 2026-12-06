package dev.nayan.glasspad.ui.screens

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.net.DiscoveredHost
import dev.nayan.glasspad.net.HostSecurityMode
import dev.nayan.glasspad.net.LanDiscovery
import dev.nayan.glasspad.net.TransportMode
import dev.nayan.glasspad.ui.components.QrScannerDialog
import dev.nayan.glasspad.ui.icons.ArrowVectorIcon
import dev.nayan.glasspad.ui.icons.QrCodeVectorIcon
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
    var userEditedHost by remember { mutableStateOf(false) }
    var portText by remember { mutableStateOf(session.port.toString()) }
    var pairCodeInput by remember { mutableStateOf("") }
    var showManualPairDialog by remember { mutableStateOf(false) }
    var showQrScanner by remember { mutableStateOf(false) }
    val clipboard = LocalClipboardManager.current
    val context = LocalContext.current
    var usbTetherActive by remember { mutableStateOf(LanDiscovery.hasActiveUsbNetwork()) }

    LaunchedEffect(session.port) {
        val target = session.port.toString()
        if (portText.toIntOrNull() != session.port) {
            portText = target
        }
    }

    LaunchedEffect(session.isConnected) {
        if (session.isConnected) {
            showManualPairDialog = false
            showQrScanner = false
        }
    }

    fun scanLan() {
        scanning = true
        usbTetherActive = LanDiscovery.hasActiveUsbNetwork()
        val probeIp = session.host.trim().takeIf { it.isNotEmpty() && it != "192.168.1.39" }
        LanDiscovery.scan(unicastHost = probeIp) { hosts ->
            discovered = hosts
            val usbMatch = hosts.firstOrNull { it.viaUsb }
            session.usbWiredIp = usbMatch?.ip
            val wifiHosts = hosts.filter { !it.viaUsb }
            val currentMatch = hosts.firstOrNull { it.ip == session.host.trim() }

            if (usbMatch != null && session.transportMode == TransportMode.TCP_ADB) {
                session.port = usbMatch.port
                session.connectedHostLabel = usbMatch.name
                session.hostSecurityMode = usbMatch.securityMode
            } else if (currentMatch != null) {
                session.connectedHostLabel = currentMatch.name
                session.hostSecurityMode = currentMatch.securityMode
                if (!session.isConnected && !session.isConnecting) {
                    session.port = currentMatch.port
                }
            } else if (!userEditedHost && !session.isConnected && !session.isConnecting) {
                val autoPick = wifiHosts.singleOrNull() ?: hosts.singleOrNull()
                if (autoPick != null &&
                    (session.host.isBlank() || session.host == "192.168.1.39" || session.connectedHostLabel == null)
                ) {
                    session.connectedHostLabel = autoPick.name
                    session.host = autoPick.ip
                    session.port = autoPick.port
                    session.hostSecurityMode = autoPick.securityMode
                    session.persistSettings()
                }
            }
            scanning = false
        }
    }

    LaunchedEffect(Unit) {
        scanLan()
    }

    val hostActivity = context as? androidx.activity.ComponentActivity
    DisposableEffect(hostActivity) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME &&
                session.transportMode == TransportMode.TCP_ADB
            ) {
                scanLan()
            }
        }
        hostActivity?.lifecycle?.addObserver(observer)
        onDispose { hostActivity?.lifecycle?.removeObserver(observer) }
    }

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
                        text = if (session.transportMode == TransportMode.UDP) "WI-FI UDP" else "WIRED USB",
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
                                if (session.transportMode == TransportMode.TCP_ADB) {
                                    scanLan()
                                }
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
                                            userEditedHost = false
                                            session.host = item.ip
                                            session.port = item.port
                                            session.connectedHostLabel = item.name
                                            session.hostSecurityMode = item.securityMode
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
                                    val modeTag = when (item.securityMode) {
                                        HostSecurityMode.FREE -> " • FREE"
                                        HostSecurityMode.ENCRYPTED -> " • ENC"
                                        HostSecurityMode.UNKNOWN -> ""
                                    }
                                    Text(
                                        text = "${item.name} • ${item.ip}$modeTag",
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
                            onValueChange = { next ->
                                userEditedHost = true
                                session.updateHostInput(next)
                                val matched = discovered.firstOrNull { it.ip == next.trim() }
                                if (matched != null) {
                                    session.connectedHostLabel = matched.name
                                    session.hostSecurityMode = matched.securityMode
                                }
                            },
                            modifier = Modifier.weight(1.7f),
                        )
                        MonospaceField(
                            label = "PORT",
                            value = portText,
                            onValueChange = { raw ->
                                val filtered = raw.filter { it.isDigit() }.take(5)
                                portText = filtered
                                filtered.toIntOrNull()?.takeIf { it in 1..65535 }?.let { session.port = it }
                            },
                            modifier = Modifier.weight(0.9f),
                        )
                    }
                } else {
                    val usbHost = discovered.firstOrNull { it.viaUsb }
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = when {
                                    usbHost != null -> "USB READY • ${usbHost.name} (${usbHost.ip})"
                                    usbTetherActive -> "USB LINK ACTIVE • TAP SCAN"
                                    else -> "NO DEVELOPER MODE NEEDED"
                                },
                                color = if (usbHost != null) GlasspadColors.SignalOrange else GlasspadColors.TextMuted,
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

                        if (usbHost == null) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .glassSurface(RoundedCornerShape(12.dp), fill = GlasspadColors.GlassFillStrong)
                                    .clickable { openUsbTetheringSettings(context) }
                                    .padding(horizontal = 14.dp, vertical = 10.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    Text(
                                        text = "OPEN USB TETHERING",
                                        color = GlasspadColors.TextPrimary,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    Text(
                                        text = "Plug USB cable, flip USB Tethering ON, then tap CONNECT",
                                        color = GlasspadColors.TextMuted,
                                        fontSize = 11.sp,
                                    )
                                }
                                ArrowVectorIcon(color = GlasspadColors.SignalOrange, size = 14.dp)
                            }
                        }
                    }
                }

                session.connectionError?.let { err ->
                    Text(
                        text = err,
                        color = GlasspadColors.SignalOrange,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                    )
                }

                // Connection mode status / pairing actions + connect / disconnect pill
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (!session.isConnected) {
                        when (session.hostSecurityMode) {
                            HostSecurityMode.ENCRYPTED -> {
                                Row(
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .size(38.dp)
                                            .glassSurface(CircleShape)
                                            .clickable { showQrScanner = true },
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        QrCodeVectorIcon(color = GlasspadColors.SignalOrange, size = 18.dp)
                                    }
                                    Row(
                                        modifier = Modifier
                                            .glassSurface(pillShape)
                                            .clickable {
                                                pairCodeInput = ""
                                                showManualPairDialog = true
                                            }
                                            .padding(horizontal = 14.dp, vertical = 9.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            text = "PAIR CODE",
                                            color = GlasspadColors.TextMuted,
                                            fontFamily = FontFamily.Monospace,
                                            fontSize = 11.sp,
                                            fontWeight = FontWeight.SemiBold,
                                        )
                                    }
                                }
                            }
                            HostSecurityMode.FREE -> {
                                Row(
                                    modifier = Modifier
                                        .glassSurface(pillShape)
                                        .padding(horizontal = 12.dp, vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .size(6.dp)
                                            .clip(CircleShape)
                                            .background(GlasspadColors.SignalOrange),
                                    )
                                    Text(
                                        text = "FREE • NO CODE NEEDED",
                                        color = GlasspadColors.TextMuted,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 10.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                }
                            }
                            HostSecurityMode.UNKNOWN -> {
                                Text(
                                    text = "OPEN OR ENCRYPTED",
                                    color = GlasspadColors.TextSubtle,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 10.sp,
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
                                if (session.isConnected || session.isConnecting) {
                                    session.disconnect()
                                } else {
                                    session.connect()
                                }
                            }
                            .padding(horizontal = 24.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (session.isConnecting && !session.isConnected) {
                            CircularProgressIndicator(
                                color = GlasspadColors.LeatherInk,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(14.dp),
                            )
                        }
                        Text(
                            text = when {
                                session.isConnected -> "DISCONNECT"
                                session.isConnecting -> "CONNECTING"
                                else -> "CONNECT"
                            },
                            color = if (session.isConnected) GlasspadColors.TextPrimary else GlasspadColors.LeatherInk,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = 0.6.sp,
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
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Image(
                        painter = painterResource(id = session.selectedLayout.imageRes),
                        contentDescription = session.selectedLayout.title,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier.size(width = 76.dp, height = 52.dp),
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                        Text(
                            text = "ACTIVE CONTROLLER",
                            color = GlasspadColors.TextMuted,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 10.sp,
                            letterSpacing = 0.8.sp,
                        )
                        Text(
                            text = session.selectedLayout.title,
                            color = GlasspadColors.TextPrimary,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            letterSpacing = 0.5.sp,
                        )
                    }
                }

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(48.dp)
                        .beigeLeatherSurface(pillShape, insetStitch = true)
                        .clickable(onClick = onLaunchController)
                        .padding(horizontal = 16.dp),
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

    if (session.pairingRequired || showManualPairDialog) {
        Dialog(
            onDismissRequest = {
                showManualPairDialog = false
                session.cancelPairing()
            },
            properties = DialogProperties(usePlatformDefaultWidth = false),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.76f))
                    .clickable(
                        interactionSource = null,
                        indication = null,
                    ) {
                        showManualPairDialog = false
                        session.cancelPairing()
                    }
                    .padding(horizontal = 24.dp),
                contentAlignment = Alignment.Center,
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(20.dp))
                        .background(GlasspadColors.SurfaceDark)
                        .border(1.dp, GlasspadColors.GlassBorderTop, RoundedCornerShape(20.dp))
                        .clickable(interactionSource = null, indication = null) {}
                        .padding(20.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Text(
                        text = if (session.awaitingApproval) "APPROVAL PENDING" else "ENCRYPTED PAIRING",
                        color = GlasspadColors.TextPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = 0.6.sp,
                    )

                    if (!session.awaitingApproval) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Row(
                                modifier = Modifier
                                    .weight(1f)
                                    .glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                                    .clickable { showQrScanner = true }
                                    .padding(horizontal = 12.dp, vertical = 9.dp),
                                horizontalArrangement = Arrangement.Center,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                QrCodeVectorIcon(color = GlasspadColors.TextPrimary, size = 14.dp)
                                Spacer(modifier = Modifier.width(6.dp))
                                Text(
                                    text = "SCAN QR",
                                    color = GlasspadColors.TextPrimary,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                )
                            }
                            Row(
                                modifier = Modifier
                                    .weight(1f)
                                    .glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
                                    .clickable {
                                        val clip = clipboard.getText()?.text.orEmpty()
                                        if (clip.isNotBlank()) {
                                            pairCodeInput = clip.trim()
                                        }
                                    }
                                    .padding(horizontal = 12.dp, vertical = 9.dp),
                                horizontalArrangement = Arrangement.Center,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    text = "PASTE LINK",
                                    color = GlasspadColors.SignalOrange,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    textAlign = TextAlign.Center,
                                    maxLines = 1,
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

private fun openUsbTetheringSettings(context: Context) {
    val candidates = listOf(
        Intent().setComponent(ComponentName("com.android.settings", "com.android.settings.TetherSettings")),
        Intent(Settings.ACTION_WIRELESS_SETTINGS),
        Intent(Settings.ACTION_SETTINGS),
    )
    for (intent in candidates) {
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val started = runCatching {
            context.startActivity(intent)
            true
        }.getOrDefault(false)
        if (started) return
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
