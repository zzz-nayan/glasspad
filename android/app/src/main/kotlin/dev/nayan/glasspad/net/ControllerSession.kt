package dev.nayan.glasspad.net

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nayan.glasspad.input.ImuEngine
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.ControllerLayouts
import dev.nayan.glasspad.model.GamepadState
import dev.nayan.glasspad.storage.SettingsStore
import dev.nayan.glasspad.storage.TriggerTension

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
    var triggerTension by mutableStateOf(settings.loadTriggerTension())
        private set
    var gyroEnabled by mutableStateOf(settings.loadGyroEnabled())
        private set
    var paddlesEnabled by mutableStateOf(settings.loadPaddlesEnabled())
        private set
    var selectedLayout by mutableStateOf(ControllerLayouts.byId(settings.loadLayoutId()))
        private set
    var connectedHostLabel by mutableStateOf<String?>(null)
    var connectionError by mutableStateOf<String?>(null)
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

    private fun hostStorageKey(): String =
        if (transportMode == TransportMode.TCP_ADB) "127.0.0.1:$port" else "${host.trim()}:$port"

    private val transport: SocketTransport = SocketTransport(
        onRumble = onRumble,
        onConnected = { encrypted ->
            mainHandler.post {
                connectionError = null
                pairingRequired = false
                awaitingApproval = false
                pairingError = null
                isEncryptedConnection = encrypted
                isConnected = true
                if (gyroEnabled) imuEngine.start()
            }
        },
        onPairingRequired = { reason ->
            mainHandler.post {
                isConnected = false
                isEncryptedConnection = false
                awaitingApproval = false
                pairingRequired = true
                pairingError = if (reason == "Pairing required") null else reason
            }
        },
        onAwaitingApproval = {
            mainHandler.post {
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
                awaitingApproval = false
                pairingRequired = true
                pairingError = err
            }
        },
        onDisconnected = { err ->
            mainHandler.post {
                imuEngine.stop()
                isConnected = false
                isEncryptedConnection = false
                if (err != null) {
                    connectionError = err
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

    fun cycleTriggerTension() {
        val next = triggerTension.next()
        triggerTension = next
        settings.saveTriggerTension(next)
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

    fun connect() {
        connectionError = null
        pairingError = null
        awaitingApproval = false
        persistSettings()
        val targetHost = if (transportMode == TransportMode.TCP_ADB) "127.0.0.1" else host.trim()
        val savedKey = settings.loadSessionKeyHex(hostStorageKey())
        transport.start(
            host = targetHost,
            port = port,
            mode = transportMode,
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
        pairingError = null
        awaitingApproval = false
        val targetHost = if (transportMode == TransportMode.TCP_ADB) "127.0.0.1" else host.trim()
        transport.start(
            host = targetHost,
            port = port,
            mode = transportMode,
            targetHint = selectedLayout.targetHint,
            deviceId = deviceId,
            deviceName = deviceName,
            savedSessionKeyHex = null,
            pairingCode = parsed.code,
        )
    }

    fun cancelPairing() {
        transport.stop()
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
        isConnected = false
        isEncryptedConnection = false
    }
}
