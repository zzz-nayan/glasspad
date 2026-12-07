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
    private val onRemoteModeChanged: (mode: String) -> Unit = {},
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
        val disconnectErr = AtomicReference<String?>(null)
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
                val rxBuf = ByteArray(4608)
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
                            PacketEncoder.decodeAuthFrame(pt, pt.size)?.let { auth ->
                                if (auth.optString("type") == "auth_result" &&
                                    auth.optString("status") == "disconnected"
                                ) {
                                    val mode = PacketEncoder.optCleanString(auth, "mode").orEmpty()
                                    if (mode.isNotEmpty() && isActiveSession(gen)) {
                                        onRemoteModeChanged(mode)
                                    }
                                    val reason = PacketEncoder.optCleanString(auth, "reason")
                                        ?: "Disconnected by PC"
                                    disconnectErr.compareAndSet(null, reason)
                                    running.set(false)
                                    udp.close()
                                    break
                                }
                            }
                        } else {
                            PacketEncoder.decodeRumble(rxBuf, len)?.let { (l, s) ->
                                onRumble(l, s)
                            }
                            PacketEncoder.decodeAuthFrame(rxBuf, len)?.let { auth ->
                                if (auth.optString("type") == "auth_result" &&
                                    auth.optString("status") == "disconnected"
                                ) {
                                    val mode = PacketEncoder.optCleanString(auth, "mode").orEmpty()
                                    if (mode.isNotEmpty() && isActiveSession(gen)) {
                                        onRemoteModeChanged(mode)
                                    }
                                    val reason = PacketEncoder.optCleanString(auth, "reason")
                                        ?: "Disconnected by PC"
                                    disconnectErr.compareAndSet(null, reason)
                                    running.set(false)
                                    udp.close()
                                    break
                                }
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
            disconnectErr.get()?.let { errorMsg = it }
        } catch (t: Throwable) {
            if (!suppressDisconnectErr && isActiveSession(gen)) {
                errorMsg = t.message ?: "UDP error"
            }
        } finally {
            disconnectErr.get()?.let { errorMsg = it }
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
        val disconnectErr = AtomicReference<String?>(null)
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

            tcp.soTimeout = 250
            onConnected(crypto != null)

            val rxThread = thread(isDaemon = true, name = "glasspad-tcp-rx-$gen") {
                val input = tcp.getInputStream()
                while (isActiveSession(gen) && !tcp.isClosed) {
                    val b0 = try {
                        input.read()
                    } catch (_: SocketTimeoutException) {
                        continue
                    } catch (_: Throwable) {
                        break
                    }
                    if (b0 < 0) {
                        break
                    }
                    val ok = runCatching {
                        val b1 = dataIn.readUnsignedByte()
                        val h0 = b0.toByte()
                        val h1 = b1.toByte()
                        if (h0 == 0x52.toByte() && h1 == 0x4D.toByte()) {
                            val motors = ByteArray(2)
                            dataIn.readFully(motors)
                            if (crypto == null) {
                                onRumble(motors[0].toInt() and 0xFF, motors[1].toInt() and 0xFF)
                            }
                        } else if (h0 == CryptoEngine.ENC_MAGIC[0] && h1 == CryptoEngine.ENC_MAGIC[1]) {
                            val rest = ByteArray(CryptoEngine.ENC_HEADER_LEN - 2)
                            dataIn.readFully(rest)
                            val cipherLen = ((rest[12].toInt() and 0xFF) or ((rest[13].toInt() and 0xFF) shl 8))
                            val maxEncCipherLen = PacketEncoder.MAX_AUTH_JSON_LEN + 6 + CryptoEngine.AES_GCM_TAG_LEN
                            if (cipherLen < CryptoEngine.AES_GCM_TAG_LEN || cipherLen > maxEncCipherLen) {
                                return@runCatching false
                            }
                            val body = ByteArray(cipherLen)
                            dataIn.readFully(body)
                            val full = ByteArray(CryptoEngine.ENC_HEADER_LEN + cipherLen)
                            full[0] = h0
                            full[1] = h1
                            System.arraycopy(rest, 0, full, 2, rest.size)
                            System.arraycopy(body, 0, full, CryptoEngine.ENC_HEADER_LEN, body.size)
                            crypto?.decryptFrame(full, full.size)?.let { pt ->
                                PacketEncoder.decodeRumble(pt, pt.size)?.let { (l, s) ->
                                    onRumble(l, s)
                                }
                                PacketEncoder.decodeAuthFrame(pt, pt.size)?.let { auth ->
                                    if (auth.optString("type") == "auth_result" &&
                                        auth.optString("status") == "disconnected"
                                    ) {
                                        val mode = PacketEncoder.optCleanString(auth, "mode").orEmpty()
                                        if (mode.isNotEmpty() && isActiveSession(gen)) {
                                            onRemoteModeChanged(mode)
                                        }
                                        val reason = PacketEncoder.optCleanString(auth, "reason")
                                            ?: "Disconnected by PC"
                                        disconnectErr.compareAndSet(null, reason)
                                        running.set(false)
                                        return@runCatching false
                                    }
                                }
                            }
                        } else if (h0 == 0x47.toByte() && h1 == 0x50.toByte()) {
                            val ext = ByteArray(2)
                            dataIn.readFully(ext)
                            if (ext[0] != 0x01.toByte()) {
                                return@runCatching false
                            }
                            if (ext[1] == PacketEncoder.EXT_KIND_AUTH) {
                                val lb = ByteArray(2)
                                dataIn.readFully(lb)
                                val jl = ((lb[0].toInt() and 0xFF) or ((lb[1].toInt() and 0xFF) shl 8))
                                if (jl > PacketEncoder.MAX_AUTH_JSON_LEN) {
                                    return@runCatching false
                                }
                                val payload = ByteArray(jl)
                                dataIn.readFully(payload)
                                if (crypto == null) {
                                    val auth = JSONObject(String(payload, Charsets.UTF_8))
                                    if (auth.optString("type") == "auth_result" &&
                                        auth.optString("status") == "disconnected"
                                    ) {
                                        val mode = PacketEncoder.optCleanString(auth, "mode").orEmpty()
                                        if (mode.isNotEmpty() && isActiveSession(gen)) {
                                            onRemoteModeChanged(mode)
                                        }
                                        val reason = PacketEncoder.optCleanString(auth, "reason")
                                            ?: "Disconnected by PC"
                                        disconnectErr.compareAndSet(null, reason)
                                        running.set(false)
                                        return@runCatching false
                                    }
                                }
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
                if (isActiveSession(gen)) {
                    running.set(false)
                }
                if (disconnectErr.get() != null) {
                    try {
                        tcp.close()
                    } catch (_: Throwable) {}
                }
            }

            val txPlain = ByteArray(PacketEncoder.INPUT_PACKET_LEN)
            var ticks = 0
            try {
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
            } catch (t: Throwable) {
                // Allow rxThread a brief window to finish reading any buffered disconnect frame
                // before tearing down the socket or reporting a generic transport error.
                rxThread.join(250)
                if (disconnectErr.get() == null && !suppressDisconnectErr && isActiveSession(gen)) {
                    errorMsg = t.message ?: "USB ADB connection closed by PC"
                }
            }

            try {
                tcp.close()
            } catch (_: Throwable) {}
            rxThread.join(200)
            disconnectErr.get()?.let { errorMsg = it }
        } catch (t: Throwable) {
            if (!suppressDisconnectErr && isActiveSession(gen)) {
                errorMsg = "USB ADB unreachable on $host:$port — enable USB ADB on PC"
            }
        } finally {
            disconnectErr.get()?.let { errorMsg = it }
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
        val trimmedCode = pairingCode.trim()
        val spakeStart = CryptoEngine.spake2ClientStart(trimmedCode)
        val clientPubHex = CryptoEngine.toHex(spakeStart.clientPubBytes)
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
        val spake = runCatching {
            val serverPubBytes = CryptoEngine.fromHex(challenge.optString("server_pub_hex"))
            val serverNonce = CryptoEngine.fromHex(challenge.optString("server_nonce_hex"))
            CryptoEngine.spake2ClientFinish(
                code = trimmedCode,
                scalarX = spakeStart.scalarX,
                clientPubBytes = spakeStart.clientPubBytes,
                serverPubBytes = serverPubBytes,
                deviceId = deviceId,
                deviceName = deviceName,
                clientNonce = clientNonce,
                serverNonce = serverNonce,
            )
        }.getOrElse {
            onNeedsStop()
            if (isActiveSession(gen)) {
                onPairingError("Invalid pairing challenge from PC")
            }
            return PairOutcome.Failed
        }
        val sessionKey = spake.sessionKey

        val verifyObj = JSONObject()
            .put("type", "pair_verify")
            .put("pair_id", pairId)
            .put("proof_hex", CryptoEngine.toHex(spake.clientProof))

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

        var serverAuthenticated = false
        fun verifyServerProof(msg: JSONObject): Boolean {
            if (serverAuthenticated) return true
            val hex = PacketEncoder.optCleanString(msg, "server_proof_hex") ?: return false
            val bytes = runCatching { CryptoEngine.fromHex(hex) }.getOrNull() ?: return false
            val ok = CryptoEngine.constantTimeEquals(bytes, spake.expectedServerProof)
            if (ok) serverAuthenticated = true
            return ok
        }

        var notifiedWaiting = false
        val waitStart = System.currentTimeMillis()
        while (isActiveSession(gen)) {
            val currentRes = res
            val status = currentRes?.optString("status") ?: ""
            when (status) {
                "free_mode" -> return PairOutcome.FreeModeOk
                "bad_code" -> {
                    onNeedsStop()
                    onPairingError(
                        currentRes?.let { PacketEncoder.optCleanString(it, "reason") }
                            ?: "Invalid pairing code",
                    )
                    return PairOutcome.Failed
                }
                "denied", "expired", "error" -> {
                    onNeedsStop()
                    onPairingError(
                        currentRes?.let { PacketEncoder.optCleanString(it, "reason") }
                            ?: "Connection rejected on PC",
                    )
                    return PairOutcome.Failed
                }
                "approved" -> {
                    if (currentRes == null || !verifyServerProof(currentRes)) {
                        onNeedsStop()
                        onPairingError("PC authentication failed — pairing rejected")
                        return PairOutcome.Failed
                    }
                    val sid = currentRes.optLong("session_id", 0L).toInt()
                    if (sid == 0) {
                        onNeedsStop()
                        onPairingError("Invalid session ID returned")
                        return PairOutcome.Failed
                    }
                    val durLabel = PacketEncoder.optCleanString(currentRes, "duration_label") ?: ""
                    onPairingCompleted(CryptoEngine.toHex(sessionKey), durLabel)
                    return PairOutcome.EncryptedOk(SessionCrypto(sid, sessionKey))
                }
                "pending_approval", "" -> {
                    if (status == "pending_approval") {
                        if (currentRes == null || !verifyServerProof(currentRes)) {
                            onNeedsStop()
                            onPairingError("PC authentication failed — pairing rejected")
                            return PairOutcome.Failed
                        }
                        if (!notifiedWaiting) {
                            notifiedWaiting = true
                            onAwaitingApproval()
                        }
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
