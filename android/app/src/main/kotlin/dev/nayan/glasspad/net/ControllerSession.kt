package dev.nayan.glasspad.net

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nayan.glasspad.input.ImuEngine
import dev.nayan.glasspad.model.ControlTransform
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.ControllerLayouts
import dev.nayan.glasspad.model.CustomLayoutConfig
import dev.nayan.glasspad.model.EditableControl
import dev.nayan.glasspad.model.GamepadState
import dev.nayan.glasspad.storage.SettingsStore

class ControllerSession(
    context: Context,
    private val settings: SettingsStore,
    onRumble: (large: Int, small: Int) -> Unit,
) {
    private val stateLock = Any()
    private val deviceId = settings.loadOrCreateDeviceId()
    private val deviceName = settings.deviceDisplayName()
    private var paddleMask = 0

    var host by mutableStateOf(settings.loadHost())
    var port by mutableStateOf(settings.loadPort())
    var transportMode by mutableStateOf(settings.loadTransportMode())
    var usbWiredIp by mutableStateOf<String?>(null)
    var triggerTensionEnabled by mutableStateOf(settings.loadTriggerTensionEnabled())
        private set
    var gyroEnabled by mutableStateOf(settings.loadGyroEnabled())
        private set
    var paddlesEnabled by mutableStateOf(settings.loadPaddlesEnabled())
        private set
    var hapticsEnabled by mutableStateOf(settings.loadHapticsEnabled())
        private set
    var buttonOpacity by mutableStateOf(settings.loadButtonOpacity())
        private set
    var customLayouts by mutableStateOf(
        ControllerLayouts.All.associate { it.id to settings.loadCustomLayout(it.id) },
    )
        private set
    var selectedLayout by mutableStateOf(ControllerLayouts.byId(settings.loadLayoutId()))
        private set
    var connectedHostLabel by mutableStateOf<String?>(null)
    var hostSecurityMode by mutableStateOf(HostSecurityMode.UNKNOWN)
    var connectionError by mutableStateOf<String?>(null)
        private set
    var isConnecting by mutableStateOf(false)
        private set
    var isConnected by mutableStateOf(false)
        private set
    var isEncryptedConnection by mutableStateOf(false)
        private set
    var pairingRequired by mutableStateOf(false)
        private set
    var awaitingApproval by mutableStateOf(false)
        private set
    var pairingError by mutableStateOf<String?>(null)
        private set
    var gamepadState by mutableStateOf(GamepadState())
        private set

    private val mainHandler = Handler(Looper.getMainLooper())

    private fun effectiveEndpoint(): Pair<String, TransportMode> {
        if (transportMode == TransportMode.TCP_ADB) {
            val wired = usbWiredIp?.trim().orEmpty()
            if (wired.isNotEmpty()) {
                return wired to TransportMode.UDP
            }
            return "127.0.0.1" to TransportMode.TCP_ADB
        }
        return host.trim() to TransportMode.UDP
    }

    private fun hostStorageKey(): String {
        val (targetHost, _) = effectiveEndpoint()
        return "$targetHost:$port"
    }

    private val transport: SocketTransport = SocketTransport(
        onRumble = onRumble,
        onConnected = { encrypted ->
            mainHandler.post {
                connectionError = null
                pairingRequired = false
                awaitingApproval = false
                pairingError = null
                isEncryptedConnection = encrypted
                hostSecurityMode = if (encrypted) HostSecurityMode.ENCRYPTED else HostSecurityMode.FREE
                isConnecting = false
                isConnected = true
                if (gyroEnabled) imuEngine.start()
            }
        },
        onPairingRequired = { reason ->
            mainHandler.post {
                isConnecting = false
                isConnected = false
                isEncryptedConnection = false
                hostSecurityMode = HostSecurityMode.ENCRYPTED
                settings.clearSessionKey(hostStorageKey())
                awaitingApproval = false
                pairingRequired = true
                pairingError = if (reason == "Pairing required") null else reason
            }
        },
        onAwaitingApproval = {
            mainHandler.post {
                isConnecting = false
                pairingRequired = true
                awaitingApproval = true
                pairingError = null
            }
        },
        onPairingCompleted = { keyHex, durationLabel ->
            val hKey = hostStorageKey()
            if (durationLabel.equals("This time only", ignoreCase = true)) {
                settings.clearSessionKey(hKey)
            } else {
                settings.saveSessionKeyHex(hKey, keyHex)
            }
        },
        onPairingError = { err ->
            mainHandler.post {
                isConnecting = false
                awaitingApproval = false
                pairingRequired = true
                pairingError = err
            }
        },
        onDisconnected = { err ->
            mainHandler.post {
                imuEngine.stop()
                synchronized(stateLock) {
                    gamepadState = GamepadState()
                    paddleMask = 0
                }
                transport.updateState(GamepadState())
                isConnecting = false
                isConnected = false
                isEncryptedConnection = false
                pairingRequired = false
                awaitingApproval = false
                pairingError = null
                if (err != null) {
                    connectionError = err
                }
            }
        },
        onRemoteModeChanged = { mode ->
            mainHandler.post {
                hostSecurityMode = when (mode.lowercase()) {
                    "encrypted" -> HostSecurityMode.ENCRYPTED
                    "free" -> HostSecurityMode.FREE
                    else -> hostSecurityMode
                }
            }
        },
    )

    private val imuEngine: ImuEngine = ImuEngine(context) { gx, gy, gz, ax, ay, az ->
        if (gyroEnabled && isConnected) {
            transport.sendImu(gx, gy, gz, ax, ay, az)
        }
    }

    val isGyroSupported: Boolean
        get() = imuEngine.isSupported

    fun toggleGyro() {
        val next = !gyroEnabled
        gyroEnabled = next
        settings.saveGyroEnabled(next)
        if (next && isConnected) {
            imuEngine.start()
        } else {
            imuEngine.stop()
        }
    }

    fun togglePaddles() {
        val next = !paddlesEnabled
        paddlesEnabled = next
        settings.savePaddlesEnabled(next)
        if (!next) {
            val sendZero = synchronized(stateLock) {
                val changed = paddleMask != 0
                paddleMask = 0
                changed
            }
            if (sendZero) transport.sendExtraButtons(0)
        }
    }

    fun setPaddle(index: Int, pressed: Boolean) {
        if (index !in 0..3) return
        val bit = 1 shl index
        val nextMask = synchronized(stateLock) {
            val updated = if (pressed) paddleMask or bit else paddleMask and bit.inv()
            if (updated == paddleMask) return
            paddleMask = updated
            updated
        }
        transport.sendExtraButtons(nextMask)
    }

    fun selectLayout(layout: ControllerLayoutSpec) {
        selectedLayout = layout
        settings.saveLayoutId(layout.id)
        if (isConnected) {
            transport.sendHandshake(layout.targetHint)
        }
    }

    fun toggleTriggerTension() {
        val next = !triggerTensionEnabled
        triggerTensionEnabled = next
        settings.saveTriggerTensionEnabled(next)
    }

    fun toggleHaptics() {
        val next = !hapticsEnabled
        hapticsEnabled = next
        settings.saveHapticsEnabled(next)
    }

    fun updateButtonOpacity(opacity: Float) {
        val clamped = opacity.coerceIn(0.10f, 1.0f)
        buttonOpacity = clamped
        settings.saveButtonOpacity(clamped)
    }

    fun customLayoutFor(layoutId: String): CustomLayoutConfig =
        customLayouts[layoutId] ?: CustomLayoutConfig()

    fun updateControlTransform(layoutId: String, control: EditableControl, transform: ControlTransform) {
        val current = customLayoutFor(layoutId)
        val updated = current.withControl(control, transform)
        replaceCustomLayout(layoutId, updated)
    }

    fun replaceCustomLayout(layoutId: String, config: CustomLayoutConfig) {
        customLayouts = customLayouts.toMutableMap().apply { put(layoutId, config) }
        settings.saveCustomLayout(layoutId, config)
    }

    fun resetCustomLayout(layoutId: String) {
        customLayouts = customLayouts.toMutableMap().apply { put(layoutId, CustomLayoutConfig()) }
        settings.clearCustomLayout(layoutId)
    }

    fun persistSettings() {
        settings.saveConnection(host.trim(), port, transportMode)
    }

    fun updateState(transform: (GamepadState) -> GamepadState) {
        val next = synchronized(stateLock) {
            val updated = transform(gamepadState)
            gamepadState = updated
            updated
        }
        transport.updateState(next)
    }

    fun sendTouchpad(active: Boolean, clicked: Boolean, trackingId: Int, x: Int, y: Int) {
        transport.sendTouchpad(active, clicked, trackingId, x, y)
    }

    fun updateHostInput(nextHost: String) {
        host = nextHost
        connectedHostLabel = null
        hostSecurityMode = HostSecurityMode.UNKNOWN
    }

    fun connect() {
        connectionError = null
        pairingError = null
        pairingRequired = false
        awaitingApproval = false
        isConnecting = true
        val (targetHost, effectiveMode) = effectiveEndpoint()
        if (effectiveMode == TransportMode.UDP && targetHost.isBlank()) {
            LanDiscovery.scan(unicastHost = null) { hosts ->
                val wifiHosts = hosts.filter { !it.viaUsb }
                val picked = wifiHosts.singleOrNull() ?: hosts.singleOrNull()
                if (picked != null) {
                    host = picked.ip
                    port = picked.port
                    connectedHostLabel = picked.name
                    hostSecurityMode = picked.securityMode
                    persistSettings()
                    val savedKey = settings.loadSessionKeyHex(hostStorageKey())
                    transport.start(
                        host = picked.ip,
                        port = picked.port,
                        mode = TransportMode.UDP,
                        targetHint = selectedLayout.targetHint,
                        deviceId = deviceId,
                        deviceName = deviceName,
                        savedSessionKeyHex = savedKey,
                        pairingCode = null,
                    )
                } else {
                    isConnecting = false
                    connectionError = if (hosts.size > 1) {
                        "Multiple PCs found — select one above"
                    } else {
                        "No PC found on Wi-Fi — enter PC IP or tap SCAN"
                    }
                }
            }
            return
        }
        persistSettings()
        val savedKey = settings.loadSessionKeyHex(hostStorageKey())
        transport.start(
            host = targetHost,
            port = port,
            mode = effectiveMode,
            targetHint = selectedLayout.targetHint,
            deviceId = deviceId,
            deviceName = deviceName,
            savedSessionKeyHex = savedKey,
            pairingCode = null,
        )
    }

    fun submitPairingCode(rawInput: String) {
        val parsed = PacketEncoder.parsePairUri(rawInput)
        if (parsed == null) {
            pairingRequired = true
            pairingError = "Enter a valid 6-digit pairing code or pair link"
            return
        }
        if (parsed.host != null && transportMode == TransportMode.UDP) {
            host = parsed.host
        }
        if (parsed.port != null) {
            port = parsed.port
        }
        persistSettings()
        pairingRequired = true
        pairingError = null
        awaitingApproval = false
        isConnecting = true
        val (targetHost, effectiveMode) = effectiveEndpoint()
        transport.start(
            host = targetHost,
            port = port,
            mode = effectiveMode,
            targetHint = selectedLayout.targetHint,
            deviceId = deviceId,
            deviceName = deviceName,
            savedSessionKeyHex = null,
            pairingCode = parsed.code,
        )
    }

    fun cancelPairing() {
        transport.stop()
        isConnecting = false
        pairingRequired = false
        awaitingApproval = false
        pairingError = null
    }

    fun disconnect() {
        imuEngine.stop()
        connectionError = null
        pairingRequired = false
        awaitingApproval = false
        pairingError = null
        transport.stop()
        synchronized(stateLock) {
            gamepadState = GamepadState()
            paddleMask = 0
        }
        transport.updateState(GamepadState())
        isConnecting = false
        isConnected = false
        isEncryptedConnection = false
    }
}
