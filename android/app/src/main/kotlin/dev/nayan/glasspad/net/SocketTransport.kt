package dev.nayan.glasspad.net

import dev.nayan.glasspad.model.GamepadState
import org.json.JSONObject
import java.io.DataInputStream
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

enum class TransportMode {
    UDP,
    TCP_ADB,
}

class SocketTransport(
    private val onRumble: (large: Int, small: Int) -> Unit,
    private val onConnected: (encrypted: Boolean) -> Unit = {},
    private val onPairingRequired: (reason: String) -> Unit = {},
    private val onAwaitingApproval: () -> Unit = {},
    private val onPairingCompleted: (sessionKeyHex: String, durationLabel: String) -> Unit = { _, _ -> },
    private val onPairingError: (error: String) -> Unit = {},
    private val onDisconnected: (error: String?) -> Unit = {},
) {
    private val running = AtomicBoolean(false)
    private val seq = AtomicInteger(0)
    private val activeTargetHint = AtomicInteger(1)
    private val latestState = AtomicReference(GamepadState())
    private val controlQueue = ConcurrentLinkedQueue<ByteArray>()

    fun updateState(state: GamepadState) {
        latestState.set(state)
    }

    fun sendHandshake(targetHint: Byte) {
        activeTargetHint.set(targetHint.toInt())
        if (!running.get()) return
        controlQueue.offer(PacketEncoder.encodeHandshake(targetHint))
    }

    fun sendTouchpad(
        active: Boolean,
        clicked: Boolean,
        trackingId: Int,
        x: Int,
        y: Int,
    ) {
        if (!running.get()) return
        controlQueue.offer(PacketEncoder.encodeTouchpad(active, clicked, trackingId, x, y))
    }

    fun sendImu(gx: Short, gy: Short, gz: Short, ax: Short, ay: Short, az: Short) {
        if (!running.get()) return
        val s = seq.get()
        controlQueue.offer(PacketEncoder.encodeImu(gx, gy, gz, ax, ay, az, s))
    }

    fun sendExtraButtons(paddles: Int) {
        if (!running.get()) return
        controlQueue.offer(PacketEncoder.encodeExtraButtons(paddles))
    }

    fun start(
        host: String,
        port: Int,
        mode: TransportMode,
        targetHint: Byte = 1,
        deviceId: String,
        deviceName: String,
        savedSessionKeyHex: String?,
        pairingCode: String? = null,
    ) {
        stop()
        controlQueue.clear()
        seq.set(0)
        activeTargetHint.set(targetHint.toInt())
        running.set(true)

        thread(isDaemon = true, name = "glasspad-tx") {
            when (mode) {
                TransportMode.UDP -> runUdp(
                    host,
                    port,
                    targetHint,
                    deviceId,
                    deviceName,
                    savedSessionKeyHex,
                    pairingCode,
                )
                TransportMode.TCP_ADB -> runTcp(
                    host,
                    port,
                    targetHint,
                    deviceId,
                    deviceName,
                    savedSessionKeyHex,
                    pairingCode,
                )
            }
        }
    }

    private fun runUdp(
        host: String,
        port: Int,
        targetHint: Byte,
        deviceId: String,
        deviceName: String,
        savedSessionKeyHex: String?,
        pairingCode: String?,
    ) {
        var errorMsg: String? = null
        var suppressDisconnectErr = false
        try {
            val addr = InetAddress.getByName(host)
            val socket = DatagramSocket()
            socket.soTimeout = 500

            val sendAuth: (JSONObject) -> Unit = { obj ->
                val frame = PacketEncoder.encodeAuthFrame(obj)
                socket.send(DatagramPacket(frame, frame.size, addr, port))
            }
            val recvAuth: (Int) -> JSONObject? = { timeoutMs ->
                socket.soTimeout = timeoutMs
                val rx = ByteArray(4608)
                val pkt = DatagramPacket(rx, rx.size)
                val deadline = System.currentTimeMillis() + timeoutMs
                var parsed: JSONObject? = null
                while (running.get() && System.currentTimeMillis() < deadline) {
                    try {
                        socket.receive(pkt)
                        val json = PacketEncoder.decodeAuthFrame(rx, pkt.length)
                        if (json != null) {
                            parsed = json
                            break
                        }
                    } catch (_: SocketTimeoutException) {
                        break
                    }
                }
                parsed
            }

            val crypto = if (pairingCode != null) {
                performPairing(
                    pairingCode,
                    deviceId,
                    deviceName,
                    sendAuth,
                    recvAuth,
                    onNeedsStop = { suppressDisconnectErr = true },
                )
            } else {
                when (
                    val res = performAuthHello(
                        deviceId,
                        deviceName,
                        savedSessionKeyHex,
                        sendAuth,
                        recvAuth,
                    )
                ) {
                    is AuthOutcome.FreeOk -> null
                    is AuthOutcome.EncryptedOk -> res.crypto
                    is AuthOutcome.PairRequired -> {
                        suppressDisconnectErr = true
                        onPairingRequired(res.reason)
                        socket.close()
                        return
                    }
                    is AuthOutcome.Failed -> {
                        errorMsg = res.reason
                        socket.close()
                        return
                    }
                }
            }

            if (!running.get() || (pairingCode != null && crypto == null)) {
                socket.close()
                return
            }

            socket.soTimeout = 100
            onConnected(crypto != null)

            val rxThread = thread(isDaemon = true, name = "glasspad-udp-rx") {
                val rxBuf = ByteArray(256)
                val rxPkt = DatagramPacket(rxBuf, rxBuf.size)
                while (running.get()) {
                    runCatching {
                        socket.receive(rxPkt)
                        val len = rxPkt.length
                        if (crypto != null) {
                            val pt = crypto.decryptFrame(rxBuf, len) ?: return@runCatching
                            PacketEncoder.decodeRumble(pt, pt.size)?.let { (l, s) ->
                                onRumble(l, s)
                            }
                        } else {
                            PacketEncoder.decodeRumble(rxBuf, len)?.let { (l, s) ->
                                onRumble(l, s)
                            }
                        }
                    }
                }
            }

            val txPlain = ByteArray(PacketEncoder.INPUT_PACKET_LEN)
            var ticks = 0
            while (running.get()) {
                if (ticks % 250 == 0) {
                    val hsPlain = PacketEncoder.encodeHandshake(activeTargetHint.get().toByte())
                    val wire = crypto?.encryptFrame(hsPlain) ?: hsPlain
                    try {
                        socket.send(DatagramPacket(wire, wire.size, addr, port))
                    } catch (_: Throwable) {}
                }
                while (true) {
                    val ctrl = controlQueue.poll() ?: break
                    val wire = crypto?.encryptFrame(ctrl) ?: ctrl
                    try {
                        socket.send(DatagramPacket(wire, wire.size, addr, port))
                    } catch (_: Throwable) {}
                }
                val s = seq.getAndIncrement()
                PacketEncoder.encodeInput(latestState.get(), s, txPlain)
                val wire = crypto?.encryptFrame(txPlain) ?: txPlain
                try {
                    socket.send(DatagramPacket(wire, wire.size, addr, port))
                } catch (_: Throwable) {}

                ticks++
                Thread.sleep(4)
            }

            socket.close()
            rxThread.join(200)
        } catch (t: Throwable) {
            if (!suppressDisconnectErr && running.get()) {
                errorMsg = t.message ?: "UDP error"
            }
        } finally {
            running.set(false)
            if (!suppressDisconnectErr) {
                onDisconnected(errorMsg)
            }
        }
    }

    private fun runTcp(
        host: String,
        port: Int,
        targetHint: Byte,
        deviceId: String,
        deviceName: String,
        savedSessionKeyHex: String?,
        pairingCode: String?,
    ) {
        var errorMsg: String? = null
        var suppressDisconnectErr = false
        try {
            val socket = Socket()
            socket.tcpNoDelay = true
            socket.connect(InetSocketAddress(host, port), 2000)
            val out: OutputStream = socket.getOutputStream()
            val dataIn = DataInputStream(socket.getInputStream())

            val sendAuth: (JSONObject) -> Unit = { obj ->
                val frame = PacketEncoder.encodeAuthFrame(obj)
                out.write(frame)
                out.flush()
            }
            val recvAuth: (Int) -> JSONObject? = { timeoutMs ->
                socket.soTimeout = timeoutMs
                readTcpAuthJson(dataIn)
            }

            val crypto = if (pairingCode != null) {
                performPairing(
                    pairingCode,
                    deviceId,
                    deviceName,
                    sendAuth,
                    recvAuth,
                    onNeedsStop = { suppressDisconnectErr = true },
                )
            } else {
                when (
                    val res = performAuthHello(
                        deviceId,
                        deviceName,
                        savedSessionKeyHex,
                        sendAuth,
                        recvAuth,
                    )
                ) {
                    is AuthOutcome.FreeOk -> null
                    is AuthOutcome.EncryptedOk -> res.crypto
                    is AuthOutcome.PairRequired -> {
                        suppressDisconnectErr = true
                        onPairingRequired(res.reason)
                        socket.close()
                        return
                    }
                    is AuthOutcome.Failed -> {
                        errorMsg = res.reason
                        socket.close()
                        return
                    }
                }
            }

            if (!running.get() || (pairingCode != null && crypto == null)) {
                socket.close()
                return
            }

            socket.soTimeout = 0
            onConnected(crypto != null)

            val rxThread = thread(isDaemon = true, name = "glasspad-tcp-rx") {
                val hdr2 = ByteArray(2)
                while (running.get()) {
                    val ok = runCatching {
                        dataIn.readFully(hdr2)
                        if (hdr2[0] == 0x52.toByte() && hdr2[1] == 0x4D.toByte()) {
                            val motors = ByteArray(2)
                            dataIn.readFully(motors)
                            if (crypto == null) {
                                onRumble(motors[0].toInt() and 0xFF, motors[1].toInt() and 0xFF)
                            }
                        } else if (hdr2[0] == CryptoEngine.ENC_MAGIC[0] && hdr2[1] == CryptoEngine.ENC_MAGIC[1]) {
                            val rest = ByteArray(CryptoEngine.ENC_HEADER_LEN - 2)
                            dataIn.readFully(rest)
                            val cipherLen = ((rest[12].toInt() and 0xFF) or ((rest[13].toInt() and 0xFF) shl 8))
                            if (cipherLen < CryptoEngine.AES_GCM_TAG_LEN || cipherLen > 4096) {
                                return@runCatching false
                            }
                            val body = ByteArray(cipherLen)
                            dataIn.readFully(body)
                            val full = ByteArray(CryptoEngine.ENC_HEADER_LEN + cipherLen)
                            full[0] = hdr2[0]
                            full[1] = hdr2[1]
                            System.arraycopy(rest, 0, full, 2, rest.size)
                            System.arraycopy(body, 0, full, CryptoEngine.ENC_HEADER_LEN, body.size)
                            crypto?.decryptFrame(full, full.size)?.let { pt ->
                                PacketEncoder.decodeRumble(pt, pt.size)?.let { (l, s) ->
                                    onRumble(l, s)
                                }
                            }
                        } else if (hdr2[0] == 0x47.toByte() && hdr2[1] == 0x50.toByte()) {
                            val ext = ByteArray(2)
                            dataIn.readFully(ext)
                            if (ext[1] == PacketEncoder.EXT_KIND_AUTH) {
                                val lb = ByteArray(2)
                                dataIn.readFully(lb)
                                val jl = ((lb[0].toInt() and 0xFF) or ((lb[1].toInt() and 0xFF) shl 8))
                                    .coerceAtMost(PacketEncoder.MAX_AUTH_JSON_LEN)
                                val payload = ByteArray(jl)
                                dataIn.readFully(payload)
                            }
                        } else {
                            return@runCatching false
                        }
                        true
                    }.getOrDefault(false)
                    if (!ok) break
                }
            }

            val txPlain = ByteArray(PacketEncoder.INPUT_PACKET_LEN)
            var ticks = 0
            while (running.get()) {
                if (ticks % 250 == 0) {
                    val hsPlain = PacketEncoder.encodeHandshake(activeTargetHint.get().toByte())
                    val hsWire = crypto?.encryptFrame(hsPlain) ?: hsPlain
                    out.write(hsWire)
                    out.flush()
                }
                var flushedCtrl = false
                while (true) {
                    val ctrl = controlQueue.poll() ?: break
                    val wire = crypto?.encryptFrame(ctrl) ?: ctrl
                    out.write(wire)
                    flushedCtrl = true
                }
                if (flushedCtrl) {
                    out.flush()
                }
                val s = seq.getAndIncrement()
                PacketEncoder.encodeInput(latestState.get(), s, txPlain)
                val wire = crypto?.encryptFrame(txPlain) ?: txPlain
                out.write(wire)
                out.flush()
                ticks++
                Thread.sleep(4)
            }

            socket.close()
            rxThread.join(200)
        } catch (t: Throwable) {
            if (!suppressDisconnectErr && running.get()) {
                errorMsg = "USB ADB unreachable on $host:$port — enable USB ADB on PC"
            }
        } finally {
            running.set(false)
            if (!suppressDisconnectErr) {
                onDisconnected(errorMsg)
            }
        }
    }

    private sealed interface AuthOutcome {
        data object FreeOk : AuthOutcome
        data class EncryptedOk(val crypto: SessionCrypto) : AuthOutcome
        data class PairRequired(val reason: String) : AuthOutcome
        data class Failed(val reason: String) : AuthOutcome
    }

    private fun performAuthHello(
        deviceId: String,
        deviceName: String,
        savedSessionKeyHex: String?,
        sendAuth: (JSONObject) -> Unit,
        recvAuth: (Int) -> JSONObject?,
    ): AuthOutcome {
        val clientNonce = CryptoEngine.randomNonce16()
        val hello = JSONObject()
            .put("type", "auth_hello")
            .put("device_id", deviceId)
            .put("device_name", deviceName)
            .put("client_nonce_hex", CryptoEngine.toHex(clientNonce))

        var reply: JSONObject? = null
        for (attempt in 0 until 3) {
            if (!running.get()) return AuthOutcome.Failed("Cancelled")
            sendAuth(hello)
            reply = recvAuth(650)
            if (reply != null) break
        }
        val msg = reply ?: return AuthOutcome.Failed("No response from PC — check Glasspad on PC")

        when (msg.optString("type")) {
            "auth_result" -> {
                if (msg.optString("status") == "ok" && msg.optString("mode") == "free") {
                    return AuthOutcome.FreeOk
                }
                return AuthOutcome.PairRequired(msg.optString("reason", "Pairing required"))
            }
            "auth_challenge" -> {
                val status = msg.optString("status")
                if (status == "pair_required") {
                    return AuthOutcome.PairRequired(msg.optString("reason", "Pairing required"))
                }
                if (status != "verify" || savedSessionKeyHex.isNullOrBlank()) {
                    return AuthOutcome.PairRequired("Saved key missing — please pair again")
                }
                val keyBytes = runCatching { CryptoEngine.fromHex(savedSessionKeyHex) }.getOrNull()
                    ?.takeIf { it.size == 32 }
                    ?: return AuthOutcome.PairRequired("Invalid saved key — please pair again")

                val serverNonce = CryptoEngine.fromHex(msg.optString("server_nonce_hex"))
                val serverProof = CryptoEngine.fromHex(msg.optString("server_proof_hex"))
                val expectedSrv = CryptoEngine.computeAuthHmac(keyBytes, "glasspad-srv", clientNonce, serverNonce)
                if (!CryptoEngine.constantTimeEquals(serverProof, expectedSrv)) {
                    return AuthOutcome.PairRequired("Key mismatch — please pair again")
                }

                val cliProof = CryptoEngine.computeAuthHmac(keyBytes, "glasspad-cli", clientNonce, serverNonce)
                sendAuth(
                    JSONObject()
                        .put("type", "auth_verify")
                        .put("device_id", deviceId)
                        .put("proof_hex", CryptoEngine.toHex(cliProof)),
                )

                val res = recvAuth(1500)
                    ?: return AuthOutcome.Failed("Timed out waiting for auth verification")
                if (res.optString("type") == "auth_result" && res.optString("status") == "ok") {
                    val sid = res.optLong("session_id", 0L).toInt()
                    if (sid == 0) return AuthOutcome.Failed("Invalid session id from PC")
                    return AuthOutcome.EncryptedOk(SessionCrypto(sid, keyBytes))
                }
                return AuthOutcome.PairRequired(res.optString("reason", "Pairing required"))
            }
            else -> return AuthOutcome.Failed("Unexpected auth message")
        }
    }

    private fun performPairing(
        pairingCode: String,
        deviceId: String,
        deviceName: String,
        sendAuth: (JSONObject) -> Unit,
        recvAuth: (Int) -> JSONObject?,
        onNeedsStop: () -> Unit,
    ): SessionCrypto? {
        val kp = CryptoEngine.generateEphemeralP256()
        val clientPubHex = CryptoEngine.toHex(CryptoEngine.publicKeyToSec1Bytes(kp))
        val clientNonce = CryptoEngine.randomNonce16()

        sendAuth(
            JSONObject()
                .put("type", "pair_init")
                .put("device_id", deviceId)
                .put("device_name", deviceName)
                .put("client_pub_hex", clientPubHex)
                .put("client_nonce_hex", CryptoEngine.toHex(clientNonce)),
        )

        val challenge = recvAuth(2000)
        if (challenge == null || challenge.optString("type") != "pair_challenge") {
            onNeedsStop()
            onPairingError(challenge?.optString("reason") ?: "No pairing challenge from PC")
            return null
        }

        val pairId = challenge.optString("pair_id")
        val serverPubBytes = CryptoEngine.fromHex(challenge.optString("server_pub_hex"))
        val serverNonce = CryptoEngine.fromHex(challenge.optString("server_nonce_hex"))
        val sharedSecret = CryptoEngine.computeEcdhSharedSecret(kp, serverPubBytes)
        val sessionKey = CryptoEngine.deriveSessionKey(sharedSecret, clientNonce, serverNonce)

        val proof = CryptoEngine.computePairCodeHmac(
            pairingCode.trim(),
            sharedSecret,
            clientNonce,
            serverNonce,
            deviceId,
            deviceName,
        )

        sendAuth(
            JSONObject()
                .put("type", "pair_verify")
                .put("pair_id", pairId)
                .put("proof_hex", CryptoEngine.toHex(proof)),
        )

        var res = recvAuth(2000)
        if (res == null) {
            onNeedsStop()
            onPairingError("Timed out verifying pairing code")
            return null
        }

        var notifiedWaiting = false
        val waitStart = System.currentTimeMillis()
        while (running.get()) {
            val status = res?.optString("status") ?: ""
            when (status) {
                "bad_code" -> {
                    onNeedsStop()
                    onPairingError(res?.optString("reason") ?: "Invalid pairing code")
                    return null
                }
                "denied", "expired", "error" -> {
                    onNeedsStop()
                    onPairingError(res?.optString("reason") ?: "Connection rejected on PC")
                    return null
                }
                "approved" -> {
                    val sid = res?.optLong("session_id", 0L)?.toInt() ?: 0
                    if (sid == 0) {
                        onNeedsStop()
                        onPairingError("Invalid session ID returned")
                        return null
                    }
                    val durLabel = res?.optString("duration_label", "") ?: ""
                    onPairingCompleted(CryptoEngine.toHex(sessionKey), durLabel)
                    return SessionCrypto(sid, sessionKey)
                }
                "pending_approval" -> {
                    if (!notifiedWaiting) {
                        notifiedWaiting = true
                        onAwaitingApproval()
                    }
                    if (System.currentTimeMillis() - waitStart > 180_000L) {
                        onNeedsStop()
                        onPairingError("Approval timed out on PC")
                        return null
                    }
                    val pushed = recvAuth(500)
                    if (pushed != null && pushed.optString("type") == "pair_result") {
                        res = pushed
                    } else {
                        sendAuth(JSONObject().put("type", "pair_poll").put("pair_id", pairId))
                        res = recvAuth(500)
                    }
                }
                else -> {
                    onNeedsStop()
                    onPairingError("Unexpected pairing status: $status")
                    return null
                }
            }
        }
        return null
    }

    private fun readTcpAuthJson(dataIn: DataInputStream): JSONObject? {
        return runCatching {
            val hdr = ByteArray(4)
            dataIn.readFully(hdr)
            if (hdr[0] != 0x47.toByte() || hdr[1] != 0x50.toByte() ||
                hdr[2] != 0x01.toByte() || hdr[3] != PacketEncoder.EXT_KIND_AUTH
            ) {
                return@runCatching null
            }
            val lenBytes = ByteArray(2)
            dataIn.readFully(lbOrEmpty(lenBytes))
            val jsonLen = ((lenBytes[0].toInt() and 0xFF) or ((lenBytes[1].toInt() and 0xFF) shl 8))
            if (jsonLen > PacketEncoder.MAX_AUTH_JSON_LEN) return@runCatching null
            val body = ByteArray(jsonLen)
            dataIn.readFully(body)
            JSONObject(String(body, Charsets.UTF_8))
        }.getOrNull()
    }

    private fun lbOrEmpty(b: ByteArray): ByteArray = b

    fun stop() {
        running.set(false)
        controlQueue.clear()
    }
}
