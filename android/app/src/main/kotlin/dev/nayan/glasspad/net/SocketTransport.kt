package dev.nayan.glasspad.net

import dev.nayan.glasspad.model.GamepadState
import org.json.JSONObject
import java.io.DataInputStream
import java.io.EOFException
import java.io.IOException
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketException
import java.net.SocketTimeoutException
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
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
    private val connectionGen = AtomicLong(0L)
    private val seq = AtomicInteger(0)
    private val activeTargetHint = AtomicInteger(1)
    private val latestState = AtomicReference(GamepadState())
    private val controlQueue = ConcurrentLinkedQueue<ByteArray>()
    private val activeUdpSocket = AtomicReference<DatagramSocket?>(null)
    private val activeTcpSocket = AtomicReference<Socket?>(null)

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
        val gen = connectionGen.incrementAndGet()
        running.set(true)

        thread(isDaemon = true, name = "glasspad-tx-$gen") {
            when (mode) {
                TransportMode.UDP -> runUdp(
                    gen,
                    host,
                    port,
                    deviceId,
                    deviceName,
                    savedSessionKeyHex,
                    pairingCode,
                )
                TransportMode.TCP_ADB -> runTcp(
                    gen,
                    host,
                    port,
                    deviceId,
                    deviceName,
                    savedSessionKeyHex,
                    pairingCode,
                )
            }
        }
    }

    private fun isActiveSession(gen: Long): Boolean =
        running.get() && connectionGen.get() == gen

    private fun runUdp(
        gen: Long,
        host: String,
        port: Int,
        deviceId: String,
        deviceName: String,
        savedSessionKeyHex: String?,
        pairingCode: String?,
    ) {
        var errorMsg: String? = null
        var suppressDisconnectErr = false
        var socket: DatagramSocket? = null
        try {
            val cleanHost = host.trim()
            if (cleanHost.isEmpty()) {
                errorMsg = "Enter PC IP address or tap SCAN"
                return
            }
            val addr = InetAddress.getByName(cleanHost)
            val udp = DatagramSocket()
            socket = udp
            activeUdpSocket.set(udp)
            if (!isActiveSession(gen)) {
                suppressDisconnectErr = true
                return
            }
            udp.soTimeout = 500

            val sendAuth: (JSONObject) -> Unit = { obj ->
                val frame = PacketEncoder.encodeAuthFrame(obj)
                udp.send(DatagramPacket(frame, frame.size, addr, port))
            }
            val recvAuth: (Int) -> JSONObject? = { timeoutMs ->
                udp.soTimeout = timeoutMs
                val rx = ByteArray(4608)
                val pkt = DatagramPacket(rx, rx.size)
                val deadline = System.currentTimeMillis() + timeoutMs
                var parsed: JSONObject? = null
                while (isActiveSession(gen) && System.currentTimeMillis() < deadline) {
                    pkt.length = rx.size
                    try {
                        udp.receive(pkt)
                        val json = PacketEncoder.decodeAuthFrame(rx, pkt.length)
                        if (json != null) {
                            parsed = json
                            break
                        }
                    } catch (_: SocketTimeoutException) {
                        break
                    } catch (_: SocketException) {
                        break
                    }
                }
                parsed
            }

            val crypto: SessionCrypto? = if (pairingCode != null) {
                when (
                    val pairRes = performPairing(
                        gen,
                        pairingCode,
                        deviceId,
                        deviceName,
                        sendAuth,
                        recvAuth,
                        onNeedsStop = { suppressDisconnectErr = true },
                    )
                ) {
                    is PairOutcome.FreeModeOk -> null
                    is PairOutcome.EncryptedOk -> pairRes.crypto
                    is PairOutcome.Failed -> {
                        suppressDisconnectErr = true
                        return
                    }
                }
            } else {
                when (
                    val res = performAuthHello(
                        gen,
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
                        if (isActiveSession(gen)) {
                            onPairingRequired(res.reason)
                        }
                        return
                    }
                    is AuthOutcome.Failed -> {
                        errorMsg = res.reason
                        return
                    }
                }
            }

            if (!isActiveSession(gen)) {
                suppressDisconnectErr = true
                return
            }

            udp.soTimeout = 100
            onConnected(crypto != null)

            val rxThread = thread(isDaemon = true, name = "glasspad-udp-rx-$gen") {
                val rxBuf = ByteArray(512)
                val rxPkt = DatagramPacket(rxBuf, rxBuf.size)
                while (isActiveSession(gen) && !udp.isClosed) {
                    rxPkt.length = rxBuf.size
                    try {
                        udp.receive(rxPkt)
                        val len = rxPkt.length
                        if (crypto != null) {
                            val pt = crypto.decryptFrame(rxBuf, len) ?: continue
                            PacketEncoder.decodeRumble(pt, pt.size)?.let { (l, s) ->
                                onRumble(l, s)
                            }
                        } else {
                            PacketEncoder.decodeRumble(rxBuf, len)?.let { (l, s) ->
                                onRumble(l, s)
                            }
                        }
                    } catch (_: SocketTimeoutException) {
                        continue
                    } catch (_: SocketException) {
                        break
                    } catch (_: IOException) {
                        if (!isActiveSession(gen) || udp.isClosed) break
                    } catch (_: Throwable) {
                        if (!isActiveSession(gen)) break
                    }
                }
            }

            val txPlain = ByteArray(PacketEncoder.INPUT_PACKET_LEN)
            var ticks = 0
            var consecutiveSendErrors = 0
            while (isActiveSession(gen)) {
                if (ticks % 250 == 0) {
                    val hsPlain = PacketEncoder.encodeHandshake(activeTargetHint.get().toByte())
                    val wire = crypto?.encryptFrame(hsPlain) ?: hsPlain
                    try {
                        udp.send(DatagramPacket(wire, wire.size, addr, port))
                    } catch (_: IOException) {}
                }
                while (true) {
                    val ctrl = controlQueue.poll() ?: break
                    val wire = crypto?.encryptFrame(ctrl) ?: ctrl
                    try {
                        udp.send(DatagramPacket(wire, wire.size, addr, port))
                    } catch (_: IOException) {}
                }
                val s = seq.getAndIncrement()
                PacketEncoder.encodeInput(latestState.get(), s, txPlain)
                val wire = crypto?.encryptFrame(txPlain) ?: txPlain
                try {
                    udp.send(DatagramPacket(wire, wire.size, addr, port))
                    consecutiveSendErrors = 0
                } catch (ioe: IOException) {
                    consecutiveSendErrors++
                    if (consecutiveSendErrors >= 25) {
                        if (isActiveSession(gen)) {
                            errorMsg = ioe.message ?: "UDP send failed"
                        }
                        break
                    }
                }

                ticks++
                Thread.sleep(4)
            }

            try {
                udp.close()
            } catch (_: Throwable) {}
            rxThread.join(200)
        } catch (t: Throwable) {
            if (!suppressDisconnectErr && isActiveSession(gen)) {
                errorMsg = t.message ?: "UDP error"
            }
        } finally {
            try {
                socket?.close()
            } catch (_: Throwable) {}
            if (socket != null) {
                activeUdpSocket.compareAndSet(socket, null)
            }
            if (connectionGen.get() == gen) {
                running.set(false)
                if (!suppressDisconnectErr) {
                    onDisconnected(errorMsg)
                }
            }
        }
    }

    private fun runTcp(
        gen: Long,
        host: String,
        port: Int,
        deviceId: String,
        deviceName: String,
        savedSessionKeyHex: String?,
        pairingCode: String?,
    ) {
        var errorMsg: String? = null
        var suppressDisconnectErr = false
        var socket: Socket? = null
        try {
            val cleanHost = host.trim().ifEmpty { "127.0.0.1" }
            val tcp = Socket()
            socket = tcp
            activeTcpSocket.set(tcp)
            tcp.tcpNoDelay = true
            tcp.connect(InetSocketAddress(cleanHost, port), 2000)
            if (!isActiveSession(gen)) {
                suppressDisconnectErr = true
                return
            }
            val out: OutputStream = tcp.getOutputStream()
            val dataIn = DataInputStream(tcp.getInputStream())

            val sendAuth: (JSONObject) -> Unit = { obj ->
                val frame = PacketEncoder.encodeAuthFrame(obj)
                out.write(frame)
                out.flush()
            }
            val recvAuth: (Int) -> JSONObject? = { timeoutMs ->
                readTcpAuthJson(gen, tcp, dataIn, timeoutMs)
            }

            val crypto: SessionCrypto? = if (pairingCode != null) {
                when (
                    val pairRes = performPairing(
                        gen,
                        pairingCode,
                        deviceId,
                        deviceName,
                        sendAuth,
                        recvAuth,
                        onNeedsStop = { suppressDisconnectErr = true },
                    )
                ) {
                    is PairOutcome.FreeModeOk -> null
                    is PairOutcome.EncryptedOk -> pairRes.crypto
                    is PairOutcome.Failed -> {
                        suppressDisconnectErr = true
                        return
                    }
                }
            } else {
                when (
                    val res = performAuthHello(
                        gen,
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
                        if (isActiveSession(gen)) {
                            onPairingRequired(res.reason)
                        }
                        return
                    }
                    is AuthOutcome.Failed -> {
                        errorMsg = res.reason
                        return
                    }
                }
            }

            if (!isActiveSession(gen)) {
                suppressDisconnectErr = true
                return
            }

            tcp.soTimeout = 0
            onConnected(crypto != null)

            val rxThread = thread(isDaemon = true, name = "glasspad-tcp-rx-$gen") {
                val hdr2 = ByteArray(2)
                while (isActiveSession(gen) && !tcp.isClosed) {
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
                            } else {
                                val skipLen = extPayloadSize(ext[1]) ?: return@runCatching false
                                val skip = ByteArray(skipLen)
                                dataIn.readFully(skip)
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
            while (isActiveSession(gen)) {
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

            try {
                tcp.close()
            } catch (_: Throwable) {}
            rxThread.join(200)
        } catch (t: Throwable) {
            if (!suppressDisconnectErr && isActiveSession(gen)) {
                errorMsg = "USB ADB unreachable on $host:$port — enable USB ADB on PC"
            }
        } finally {
            try {
                socket?.close()
            } catch (_: Throwable) {}
            if (socket != null) {
                activeTcpSocket.compareAndSet(socket, null)
            }
            if (connectionGen.get() == gen) {
                running.set(false)
                if (!suppressDisconnectErr) {
                    onDisconnected(errorMsg)
                }
            }
        }
    }

    private sealed interface AuthOutcome {
        data object FreeOk : AuthOutcome
        data class EncryptedOk(val crypto: SessionCrypto) : AuthOutcome
        data class PairRequired(val reason: String) : AuthOutcome
        data class Failed(val reason: String) : AuthOutcome
    }

    private sealed interface PairOutcome {
        data object FreeModeOk : PairOutcome
        data class EncryptedOk(val crypto: SessionCrypto) : PairOutcome
        data object Failed : PairOutcome
    }

    private fun performAuthHello(
        gen: Long,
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
            if (!isActiveSession(gen)) return AuthOutcome.Failed("Cancelled")
            sendAuth(hello)
            reply = recvAuth(650)
            if (reply != null) break
        }
        val msg = reply ?: return AuthOutcome.Failed("No response from PC — check Glasspad on PC")

        return when (msg.optString("type")) {
            "auth_result" -> {
                val status = msg.optString("status")
                val mode = msg.optString("mode")
                if (status == "ok" && mode == "free") {
                    AuthOutcome.FreeOk
                } else {
                    AuthOutcome.PairRequired(
                        PacketEncoder.optCleanString(msg, "reason") ?: "Pairing required",
                    )
                }
            }
            "pair_result" -> {
                if (msg.optString("status") == "free_mode") {
                    AuthOutcome.FreeOk
                } else {
                    AuthOutcome.PairRequired(
                        PacketEncoder.optCleanString(msg, "reason") ?: "Pairing required",
                    )
                }
            }
            "auth_challenge" -> {
                val status = msg.optString("status")
                val mode = msg.optString("mode")
                if (mode == "free" || status == "free") {
                    return AuthOutcome.FreeOk
                }
                if (status == "pair_required") {
                    return AuthOutcome.PairRequired(
                        PacketEncoder.optCleanString(msg, "reason") ?: "Pairing required",
                    )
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
                    if (res.optString("mode") == "free") {
                        return AuthOutcome.FreeOk
                    }
                    val sid = res.optLong("session_id", 0L).toInt()
                    if (sid == 0) return AuthOutcome.Failed("Invalid session id from PC")
                    return AuthOutcome.EncryptedOk(SessionCrypto(sid, keyBytes))
                }
                AuthOutcome.PairRequired(
                    PacketEncoder.optCleanString(res, "reason") ?: "Pairing required",
                )
            }
            else -> AuthOutcome.Failed("Unexpected auth message")
        }
    }

    private fun performPairing(
        gen: Long,
        pairingCode: String,
        deviceId: String,
        deviceName: String,
        sendAuth: (JSONObject) -> Unit,
        recvAuth: (Int) -> JSONObject?,
        onNeedsStop: () -> Unit,
    ): PairOutcome {
        val kp = CryptoEngine.generateEphemeralP256()
        val clientPubHex = CryptoEngine.toHex(CryptoEngine.publicKeyToSec1Bytes(kp))
        val clientNonce = CryptoEngine.randomNonce16()
        val initObj = JSONObject()
            .put("type", "pair_init")
            .put("device_id", deviceId)
            .put("device_name", deviceName)
            .put("client_pub_hex", clientPubHex)
            .put("client_nonce_hex", CryptoEngine.toHex(clientNonce))

        var challenge: JSONObject? = null
        for (attempt in 0 until 3) {
            if (!isActiveSession(gen)) return PairOutcome.Failed
            sendAuth(initObj)
            challenge = recvAuth(1200)
            if (challenge != null) break
        }
        if (challenge?.optString("type") == "pair_result" &&
            challenge.optString("status") == "free_mode"
        ) {
            return PairOutcome.FreeModeOk
        }
        if (challenge == null || challenge.optString("type") != "pair_challenge") {
            onNeedsStop()
            if (isActiveSession(gen)) {
                val reason = challenge?.let { PacketEncoder.optCleanString(it, "reason") }
                onPairingError(reason ?: "No pairing challenge from PC")
            }
            return PairOutcome.Failed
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

        val verifyObj = JSONObject()
            .put("type", "pair_verify")
            .put("pair_id", pairId)
            .put("proof_hex", CryptoEngine.toHex(proof))

        var res: JSONObject? = null
        for (attempt in 0 until 2) {
            if (!isActiveSession(gen)) return PairOutcome.Failed
            sendAuth(verifyObj)
            res = recvAuth(1500)
            if (res != null) break
        }
        if (res == null) {
            onNeedsStop()
            if (isActiveSession(gen)) {
                onPairingError("Timed out verifying pairing code")
            }
            return PairOutcome.Failed
        }

        var notifiedWaiting = false
        val waitStart = System.currentTimeMillis()
        while (isActiveSession(gen)) {
            val status = res?.optString("status") ?: ""
            when (status) {
                "free_mode" -> return PairOutcome.FreeModeOk
                "bad_code" -> {
                    onNeedsStop()
                    onPairingError(
                        res?.let { PacketEncoder.optCleanString(it, "reason") }
                            ?: "Invalid pairing code",
                    )
                    return PairOutcome.Failed
                }
                "denied", "expired", "error" -> {
                    onNeedsStop()
                    onPairingError(
                        res?.let { PacketEncoder.optCleanString(it, "reason") }
                            ?: "Connection rejected on PC",
                    )
                    return PairOutcome.Failed
                }
                "approved" -> {
                    val sid = res?.optLong("session_id", 0L)?.toInt() ?: 0
                    if (sid == 0) {
                        onNeedsStop()
                        onPairingError("Invalid session ID returned")
                        return PairOutcome.Failed
                    }
                    val durLabel = res?.let { PacketEncoder.optCleanString(it, "duration_label") } ?: ""
                    onPairingCompleted(CryptoEngine.toHex(sessionKey), durLabel)
                    return PairOutcome.EncryptedOk(SessionCrypto(sid, sessionKey))
                }
                "pending_approval", "" -> {
                    if (status == "pending_approval" && !notifiedWaiting) {
                        notifiedWaiting = true
                        onAwaitingApproval()
                    }
                    if (System.currentTimeMillis() - waitStart > 180_000L) {
                        onNeedsStop()
                        onPairingError("Approval timed out on PC")
                        return PairOutcome.Failed
                    }
                    val pushed = recvAuth(500)
                    if (pushed != null && pushed.optString("type") == "pair_result") {
                        res = pushed
                    } else if (isActiveSession(gen)) {
                        sendAuth(JSONObject().put("type", "pair_poll").put("pair_id", pairId))
                        res = recvAuth(500)
                    }
                }
                else -> {
                    onNeedsStop()
                    onPairingError("Unexpected pairing status: $status")
                    return PairOutcome.Failed
                }
            }
        }
        return PairOutcome.Failed
    }

    private fun extPayloadSize(kind: Byte): Int? = when (kind.toInt() and 0xFF) {
        0x01 -> 4
        0x02 -> 14
        0x03 -> 4
        0x04 -> 6
        0x05 -> 2
        else -> null
    }

    private fun readTcpAuthJson(
        gen: Long,
        socket: Socket,
        dataIn: DataInputStream,
        timeoutMs: Int,
    ): JSONObject? {
        val deadline = System.currentTimeMillis() + timeoutMs
        while (isActiveSession(gen)) {
            val remaining = (deadline - System.currentTimeMillis()).toInt()
            if (remaining <= 0) return null
            val parsed = runCatching {
                socket.soTimeout = remaining.coerceIn(50, timeoutMs)
                val hdr2 = ByteArray(2)
                dataIn.readFully(hdr2)
                if (hdr2[0] == 0x52.toByte() && hdr2[1] == 0x4D.toByte()) {
                    dataIn.readFully(ByteArray(2))
                    return@runCatching null
                }
                if (hdr2[0] != 0x47.toByte() || hdr2[1] != 0x50.toByte()) {
                    return@runCatching null
                }
                val ext = ByteArray(2)
                dataIn.readFully(ext)
                if (ext[0] != 0x01.toByte()) return@runCatching null
                if (ext[1] == PacketEncoder.EXT_KIND_AUTH) {
                    val lenBytes = ByteArray(2)
                    dataIn.readFully(lenBytes)
                    val jsonLen = ((lenBytes[0].toInt() and 0xFF) or ((lenBytes[1].toInt() and 0xFF) shl 8))
                    if (jsonLen > PacketEncoder.MAX_AUTH_JSON_LEN) return@runCatching null
                    val body = ByteArray(jsonLen)
                    dataIn.readFully(body)
                    JSONObject(String(body, Charsets.UTF_8))
                } else {
                    val skipLen = extPayloadSize(ext[1]) ?: return@runCatching null
                    dataIn.readFully(ByteArray(skipLen))
                    null
                }
            }.getOrElse { err ->
                if (err is EOFException || err is SocketException || err is SocketTimeoutException) {
                    return null
                }
                null
            }
            if (parsed != null) return parsed
        }
        return null
    }

    fun stop() {
        running.set(false)
        connectionGen.incrementAndGet()
        try {
            activeUdpSocket.getAndSet(null)?.close()
        } catch (_: Throwable) {}
        try {
            activeTcpSocket.getAndSet(null)?.close()
        } catch (_: Throwable) {}
        controlQueue.clear()
    }
}
