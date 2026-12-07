package dev.nayan.glasspad.net

import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.math.BigInteger
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

class SocketTransportAndEncoderTest {
    @Test
    fun parseDiscoveryReply_parsesFreeEncryptedAndLegacyFormats() {
        val free = PacketEncoder.parseDiscoveryReply("GLASSPAD|Gaming-PC|5555|free", "192.168.1.40", false)
        assertNotNull(free)
        assertEquals("Gaming-PC", free!!.name)
        assertEquals("192.168.1.40", free.ip)
        assertEquals(5555, free.port)
        assertEquals(HostSecurityMode.FREE, free.securityMode)
        assertFalse(free.viaUsb)

        val enc = PacketEncoder.parseDiscoveryReply("GLASSPAD|Desk|6000|encrypted", "192.168.42.5", true)
        assertNotNull(enc)
        assertEquals(6000, enc!!.port)
        assertEquals(HostSecurityMode.ENCRYPTED, enc.securityMode)
        assertTrue(enc.viaUsb)

        val legacy = PacketEncoder.parseDiscoveryReply("GLASSPAD|Legacy|5555", "10.0.0.2", false)
        assertNotNull(legacy)
        assertEquals(HostSecurityMode.UNKNOWN, legacy!!.securityMode)

        assertNull(PacketEncoder.parseDiscoveryReply("OTHER|PC|5555", "10.0.0.2", false))
    }

    @Test
    fun optCleanString_ignoresJsonNullAndBlankValues() {
        val json = JSONObject("""{"reason":null,"blank":"   ","valid":"Device disabled"}""")
        assertNull(PacketEncoder.optCleanString(json, "reason"))
        assertNull(PacketEncoder.optCleanString(json, "blank"))
        assertNull(PacketEncoder.optCleanString(json, "missing"))
        assertEquals("Device disabled", PacketEncoder.optCleanString(json, "valid"))
    }

    @Test
    fun parsePairUri_supportsCodeAndFullUri() {
        val rawCode = PacketEncoder.parsePairUri("123-456")
        assertNotNull(rawCode)
        assertEquals("123456", rawCode!!.code)
        assertNull(rawCode.host)

        val uri = PacketEncoder.parsePairUri("glasspad://pair?host=192.168.1.77&port=5555&code=654321")
        assertNotNull(uri)
        assertEquals("192.168.1.77", uri!!.host)
        assertEquals(5555, uri.port)
        assertEquals("654321", uri.code)

        val ipv6 = PacketEncoder.parsePairUri("glasspad://pair?host=[fe80::1]&port=5555&code=654321")
        assertNotNull(ipv6)
        assertEquals("[fe80::1]", ipv6!!.host)
        assertEquals(5555, ipv6.port)
        assertEquals("654321", ipv6.code)
        assertNotNull(InetAddress.getByName(ipv6.host))
    }

    @Test
    fun encodeAuthFrame_rejectsOversizedJsonInsteadOfTruncating() {
        val oversized = JSONObject()
            .put("type", "auth_hello")
            .put("device_id", "dev-1")
            .put("device_name", "A".repeat(PacketEncoder.MAX_AUTH_JSON_LEN + 32))
        assertThrows(IllegalArgumentException::class.java) {
            PacketEncoder.encodeAuthFrame(oversized)
        }
    }

    @Test
    fun sessionCrypto_forgedHugeCounterDoesNotBreakSubsequentValidFrames() {
        val key = ByteArray(32) { 42 }
        val client = SessionCrypto(77, key)
        // Use a peer SessionCrypto helper with matching key to produce valid PC2P frames
        val peerSender = SessionCrypto(77, key)

        val pkt1 = peerSender.encryptFrameWithDir(CryptoEngine.DIR_PC2P, byteArrayOf(0x52, 0x4D, 10, 20))
        assertArrayEquals(byteArrayOf(0x52, 0x4D, 10, 20), client.decryptFrame(pkt1, pkt1.size))

        // Forged packet with huge counter 1_000_000 and wrong key (invalid AES-GCM tag)
        val attacker = SessionCrypto(77, ByteArray(32) { 99 })
        val forgedHuge = ByteBuffer.allocate(CryptoEngine.ENC_HEADER_LEN + CryptoEngine.AES_GCM_TAG_LEN + 4)
            .order(ByteOrder.LITTLE_ENDIAN)
            .apply {
                put(CryptoEngine.ENC_MAGIC)
                putInt(77)
                putLong(1_000_000L)
                putShort((CryptoEngine.AES_GCM_TAG_LEN + 4).toShort())
                put(ByteArray(CryptoEngine.AES_GCM_TAG_LEN + 4) { 0x5A })
            }
            .array()
        assertNull(client.decryptFrame(forgedHuge, forgedHuge.size))

        // Forged packet at exact counter 2
        val forged2 = attacker.encryptFrameWithDir(CryptoEngine.DIR_PC2P, byteArrayOf(1, 2, 3, 4)).also {
            // Force counter field to 2 (txCounter=1 was first, send one more to get counter=2)
        }
        val forged2RealCounter = attacker.encryptFrameWithDir(CryptoEngine.DIR_PC2P, byteArrayOf(1, 2, 3, 4))
        assertNull(client.decryptFrame(forged2, forged2.size))
        assertNull(client.decryptFrame(forged2RealCounter, forged2RealCounter.size))

        // Legitimate packet with counter 2 MUST still succeed!
        val pkt2 = peerSender.encryptFrameWithDir(CryptoEngine.DIR_PC2P, byteArrayOf(0x52, 0x4D, 99, 88))
        assertArrayEquals(byteArrayOf(0x52, 0x4D, 99, 88), client.decryptFrame(pkt2, pkt2.size))
        // Replaying counter 2 must fail
        assertNull(client.decryptFrame(pkt2, pkt2.size))
    }

    @Test
    fun cryptoEngine_spake2MatchesRustCrossPlatformVector() {
        assertTrue(CryptoEngine.isPointOnCurve(CryptoEngine.P256_G))
        assertTrue(CryptoEngine.isPointOnCurve(CryptoEngine.SPAKE2_M))
        assertTrue(CryptoEngine.isPointOnCurve(CryptoEngine.SPAKE2_N))
        assertTrue(CryptoEngine.scalarMul(CryptoEngine.P256_G, CryptoEngine.P256_N).isInfinity)

        val expectedPa = "04e321cd0c7dbba913645e4522ed01101c4bffad32eca11ed49713b5fb7d9dd4cc3d78baeeb21831facb16e723d52f04cc89e468482f61c150853d8e1cf78593a8"
        val pbHex = "0469f1c7bcd8161e9d980a52a8a2b832b4314738c9d180ccc4a3189bf80762116b7d4ff5a496ff8c099c70904e2e0138a62f885f519e29094d6f4055e1c064755a"
        val expectedSk = "41837813dfec164386cde36464119b6d9a0a9419b365d5951e45ebc10c1662eb"
        val expectedCa = "4de95bff72fe1a01a0c476167af505096bed6ec4b07731ed18c3f6917dad6362"
        val expectedCb = "8e86531ed425ec7e6581eada3c01ee322b90ed622c0c85a47b98661e95d7d146"

        val x = BigInteger.valueOf(7L)
        val paBytes = CryptoEngine.spake2ClientPubWithScalar("123456", x)
        assertEquals(expectedPa, CryptoEngine.toHex(paBytes))

        val out = CryptoEngine.spake2ClientFinish(
            code = "123456",
            scalarX = x,
            clientPubBytes = paBytes,
            serverPubBytes = CryptoEngine.fromHex(pbHex),
            deviceId = "gp-test-1",
            deviceName = "Pixel 9",
            clientNonce = ByteArray(16) { 1 },
            serverNonce = ByteArray(16) { 2 },
        )
        assertEquals(expectedSk, CryptoEngine.toHex(out.sessionKey))
        assertEquals(expectedCa, CryptoEngine.toHex(out.clientProof))
        assertEquals(expectedCb, CryptoEngine.toHex(out.expectedServerProof))
    }

    @Test
    fun udpFreeMode_disconnectsWhenPcSendsModeSwitchDisconnectFrame() {
        val serverSocket = DatagramSocket(0, InetAddress.getByName("127.0.0.1"))
        serverSocket.soTimeout = 2000
        val port = serverSocket.localPort
        val stopServer = AtomicBoolean(false)
        val switched = AtomicBoolean(false)

        val serverThread = thread(isDaemon = true) {
            val buf = ByteArray(2048)
            val pkt = DatagramPacket(buf, buf.size)
            while (!stopServer.get()) {
                pkt.length = buf.size
                val ok = try {
                    serverSocket.receive(pkt)
                    true
                } catch (_: Throwable) {
                    false
                }
                if (!ok) continue
                val auth = PacketEncoder.decodeAuthFrame(buf, pkt.length)
                if (auth != null && auth.optString("type") == "auth_hello") {
                    val reply = PacketEncoder.encodeAuthFrame(
                        JSONObject()
                            .put("type", "auth_result")
                            .put("status", "ok")
                            .put("mode", "free"),
                    )
                    serverSocket.send(DatagramPacket(reply, reply.size, pkt.address, pkt.port))
                } else if (pkt.length == PacketEncoder.INPUT_PACKET_LEN && switched.compareAndSet(false, true)) {
                    val disc = PacketEncoder.encodeAuthFrame(
                        JSONObject()
                            .put("type", "auth_result")
                            .put("status", "disconnected")
                            .put("mode", "encrypted")
                            .put("reason", "PC switched to Encrypted mode — pairing required"),
                    )
                    serverSocket.send(DatagramPacket(disc, disc.size, pkt.address, pkt.port))
                }
            }
        }

        val connectedLatch = CountDownLatch(1)
        val disconnectedLatch = CountDownLatch(1)
        val disconnectErr = AtomicReference<String?>(null)
        val transport = SocketTransport(
            onRumble = { _, _ -> },
            onConnected = { connectedLatch.countDown() },
            onDisconnected = { err ->
                disconnectErr.set(err)
                disconnectedLatch.countDown()
            },
        )

        transport.start("127.0.0.1", port, TransportMode.UDP, 1, "dev-free", "Phone", null, null)
        assertTrue(connectedLatch.await(3, TimeUnit.SECONDS))
        assertTrue(disconnectedLatch.await(3, TimeUnit.SECONDS))
        assertEquals("PC switched to Encrypted mode — pairing required", disconnectErr.get())

        transport.stop()
        stopServer.set(true)
        serverSocket.close()
        serverThread.join(500)
    }

    @Test
    fun udpFreeMode_connectsWithoutPairingPromptEvenWithStaleSavedKeyAndStrayRumblePacket() {
        val serverSocket = DatagramSocket(0, InetAddress.getByName("127.0.0.1"))
        serverSocket.soTimeout = 2000
        val port = serverSocket.localPort
        val stopServer = AtomicBoolean(false)
        val sawInputPacket = CountDownLatch(1)

        val serverThread = thread(isDaemon = true) {
            val buf = ByteArray(2048)
            val pkt = DatagramPacket(buf, buf.size)
            while (!stopServer.get()) {
                pkt.length = buf.size
                val ok = try {
                    serverSocket.receive(pkt)
                    true
                } catch (_: Throwable) {
                    false
                }
                if (!ok) continue

                val auth = PacketEncoder.decodeAuthFrame(buf, pkt.length)
                if (auth != null && auth.optString("type") == "auth_hello") {
                    // Send a stray 4-byte RM packet first to verify recvAuth resets DatagramPacket.length!
                    val stray = byteArrayOf(0x52, 0x4D, 10, 20)
                    serverSocket.send(DatagramPacket(stray, stray.size, pkt.address, pkt.port))

                    val reply = PacketEncoder.encodeAuthFrame(
                        JSONObject()
                            .put("type", "auth_result")
                            .put("status", "ok")
                            .put("mode", "free"),
                    )
                    serverSocket.send(DatagramPacket(reply, reply.size, pkt.address, pkt.port))
                } else if (pkt.length == PacketEncoder.INPUT_PACKET_LEN && buf[0] == 0x44.toByte() && buf[1] == 0x53.toByte()) {
                    sawInputPacket.countDown()
                    val rumble = byteArrayOf(0x52, 0x4D, 180.toByte(), 90.toByte())
                    serverSocket.send(DatagramPacket(rumble, rumble.size, pkt.address, pkt.port))
                }
            }
        }

        val connectedLatch = CountDownLatch(1)
        val rumbleLatch = CountDownLatch(1)
        val encryptedRef = AtomicReference<Boolean?>(null)
        val pairingPrompted = AtomicBoolean(false)
        val errorRef = AtomicReference<String?>(null)

        val transport = SocketTransport(
            onRumble = { large, small ->
                if (large == 180 && small == 90) rumbleLatch.countDown()
            },
            onConnected = { encrypted ->
                encryptedRef.set(encrypted)
                connectedLatch.countDown()
            },
            onPairingRequired = { pairingPrompted.set(true) },
            onPairingError = { pairingPrompted.set(true) },
            onDisconnected = { err -> if (err != null) errorRef.set(err) },
        )

        val staleSavedKey = "01".repeat(32)
        transport.start(
            host = "127.0.0.1",
            port = port,
            mode = TransportMode.UDP,
            targetHint = 2,
            deviceId = "test-dev",
            deviceName = "Test Phone",
            savedSessionKeyHex = staleSavedKey,
            pairingCode = null,
        )

        assertTrue("Expected Free mode connection", connectedLatch.await(3, TimeUnit.SECONDS))
        assertEquals(false, encryptedRef.get())
        assertFalse("Must not prompt for pairing in Free mode", pairingPrompted.get())
        assertTrue("Expected DS input packets", sawInputPacket.await(2, TimeUnit.SECONDS))
        assertTrue("Expected rumble feedback in Free mode", rumbleLatch.await(2, TimeUnit.SECONDS))
        assertNull(errorRef.get())

        transport.stop()
        stopServer.set(true)
        serverSocket.close()
        serverThread.join(500)
    }

    @Test
    fun udpEncryptedMode_triggersPairingRequiredWhenUnpaired() {
        val serverSocket = DatagramSocket(0, InetAddress.getByName("127.0.0.1"))
        serverSocket.soTimeout = 2000
        val port = serverSocket.localPort
        val stopServer = AtomicBoolean(false)

        val serverThread = thread(isDaemon = true) {
            val buf = ByteArray(2048)
            val pkt = DatagramPacket(buf, buf.size)
            while (!stopServer.get()) {
                pkt.length = buf.size
                val ok = try {
                    serverSocket.receive(pkt)
                    true
                } catch (_: Throwable) {
                    false
                }
                if (!ok) continue
                val auth = PacketEncoder.decodeAuthFrame(buf, pkt.length)
                if (auth != null && auth.optString("type") == "auth_hello") {
                    val reply = PacketEncoder.encodeAuthFrame(
                        JSONObject()
                            .put("type", "auth_challenge")
                            .put("mode", "encrypted")
                            .put("status", "pair_required")
                            .put("reason", JSONObject.NULL),
                    )
                    serverSocket.send(DatagramPacket(reply, reply.size, pkt.address, pkt.port))
                }
            }
        }

        val pairLatch = CountDownLatch(1)
        val reasonRef = AtomicReference<String?>(null)
        val transport = SocketTransport(
            onRumble = { _, _ -> },
            onPairingRequired = { reason ->
                reasonRef.set(reason)
                pairLatch.countDown()
            },
        )

        transport.start(
            host = "127.0.0.1",
            port = port,
            mode = TransportMode.UDP,
            targetHint = 1,
            deviceId = "test-dev",
            deviceName = "Test Phone",
            savedSessionKeyHex = null,
            pairingCode = null,
        )

        assertTrue("Expected pairing prompt in Encrypted mode", pairLatch.await(3, TimeUnit.SECONDS))
        assertEquals("Pairing required", reasonRef.get())

        transport.stop()
        stopServer.set(true)
        serverSocket.close()
        serverThread.join(500)
    }

    @Test
    fun tcpFreeMode_connectsWithoutPairingAndRapidRestartDoesNotKillNewSession() {
        val server = ServerSocket(0, 4, InetAddress.getByName("127.0.0.1"))
        val port = server.localPort
        val stopServer = AtomicBoolean(false)

        val serverThread = thread(isDaemon = true) {
            while (!stopServer.get()) {
                val client = try {
                    server.accept()
                } catch (_: Throwable) {
                    break
                }
                thread(isDaemon = true) {
                    client.use { sock ->
                        val dataIn = java.io.DataInputStream(sock.getInputStream())
                        val out = sock.getOutputStream()
                        val hdr2 = ByteArray(2)
                        while (!stopServer.get()) {
                            val ok = try {
                                dataIn.readFully(hdr2)
                                if (hdr2[0] == 0x44.toByte() && hdr2[1] == 0x53.toByte()) {
                                    dataIn.readFully(ByteArray(PacketEncoder.INPUT_PACKET_LEN - 2))
                                } else if (hdr2[0] == 0x47.toByte() && hdr2[1] == 0x50.toByte()) {
                                    val ext = ByteArray(2)
                                    dataIn.readFully(ext)
                                    if (ext[1] == PacketEncoder.EXT_KIND_AUTH) {
                                        val lenBytes = ByteArray(2)
                                        dataIn.readFully(lenBytes)
                                        val jl = ByteBuffer.wrap(lenBytes).order(ByteOrder.LITTLE_ENDIAN).short.toInt() and 0xFFFF
                                        val body = ByteArray(jl)
                                        dataIn.readFully(body)
                                        val json = JSONObject(String(body, Charsets.UTF_8))
                                        if (json.optString("type") == "auth_hello") {
                                            val reply = PacketEncoder.encodeAuthFrame(
                                                JSONObject()
                                                    .put("type", "auth_result")
                                                    .put("status", "ok")
                                                    .put("mode", "free"),
                                            )
                                            out.write(reply)
                                            out.flush()
                                        }
                                    } else if (ext[1] == 0x03.toByte()) {
                                        dataIn.readFully(ByteArray(4))
                                    } else {
                                        break
                                    }
                                } else {
                                    break
                                }
                                true
                            } catch (_: Throwable) {
                                false
                            }
                            if (!ok) break
                        }
                    }
                }
            }
        }

        val connectedLatch = CountDownLatch(1)
        val disconnectedCount = java.util.concurrent.atomic.AtomicInteger(0)
        val transport = SocketTransport(
            onRumble = { _, _ -> },
            onConnected = { connectedLatch.countDown() },
            onDisconnected = { disconnectedCount.incrementAndGet() },
        )

        // Rapidly restart start() to simulate tapping Launch Controller right after Connect
        transport.start("127.0.0.1", port, TransportMode.TCP_ADB, 2, "d1", "Phone", null, null)
        transport.start("127.0.0.1", port, TransportMode.TCP_ADB, 2, "d1", "Phone", null, null)

        assertTrue("Second session must stay connected", connectedLatch.await(3, TimeUnit.SECONDS))
        Thread.sleep(150)
        assertEquals("Cancelled first session must not emit onDisconnected for new session", 0, disconnectedCount.get())

        transport.stop()
        stopServer.set(true)
        server.close()
        serverThread.join(500)
    }

    @Test
    fun udpEncryptedMode_rejectsTamperedServerProofInSpake2Pairing() {
        val serverSocket = DatagramSocket(0, InetAddress.getByName("127.0.0.1"))
        serverSocket.soTimeout = 2000
        val port = serverSocket.localPort
        val stopServer = AtomicBoolean(false)

        val serverThread = thread(isDaemon = true) {
            val buf = ByteArray(4096)
            val pkt = DatagramPacket(buf, buf.size)
            while (!stopServer.get()) {
                pkt.length = buf.size
                val ok = try {
                    serverSocket.receive(pkt)
                    true
                } catch (_: Throwable) {
                    false
                }
                if (!ok) continue
                val auth = PacketEncoder.decodeAuthFrame(buf, pkt.length) ?: continue
                when (auth.optString("type")) {
                    "pair_init" -> {
                        val fakePb = CryptoEngine.spake2ClientPubWithScalar("999999", BigInteger.valueOf(13L))
                        val challenge = PacketEncoder.encodeAuthFrame(
                            JSONObject()
                                .put("type", "pair_challenge")
                                .put("pair_id", "pair-mitm")
                                .put("server_pub_hex", CryptoEngine.toHex(fakePb))
                                .put("server_nonce_hex", CryptoEngine.toHex(ByteArray(16) { 5 })),
                        )
                        serverSocket.send(DatagramPacket(challenge, challenge.size, pkt.address, pkt.port))
                    }
                    "pair_verify" -> {
                        val forgedResult = PacketEncoder.encodeAuthFrame(
                            JSONObject()
                                .put("type", "pair_result")
                                .put("pair_id", "pair-mitm")
                                .put("status", "approved")
                                .put("session_id", 42)
                                .put("duration_label", "Always")
                                .put("server_proof_hex", "00".repeat(32)),
                        )
                        serverSocket.send(DatagramPacket(forgedResult, forgedResult.size, pkt.address, pkt.port))
                    }
                }
            }
        }

        val errLatch = CountDownLatch(1)
        val connected = AtomicBoolean(false)
        val savedKey = AtomicBoolean(false)
        val errRef = AtomicReference<String?>(null)
        val transport = SocketTransport(
            onRumble = { _, _ -> },
            onConnected = { connected.set(true) },
            onPairingCompleted = { _, _ -> savedKey.set(true) },
            onPairingError = { err ->
                errRef.set(err)
                errLatch.countDown()
            },
        )

        transport.start("127.0.0.1", port, TransportMode.UDP, 1, "dev-mitm", "Phone", null, "123456")
        assertTrue("Expected MitM server proof rejection", errLatch.await(3, TimeUnit.SECONDS))
        assertFalse(connected.get())
        assertFalse(savedKey.get())
        assertTrue(errRef.get()?.contains("authentication failed", ignoreCase = true) == true)

        transport.stop()
        stopServer.set(true)
        serverSocket.close()
        serverThread.join(500)
    }

    @Test
    fun tcpFreeMode_disconnectsWhenPcSendsModeSwitchDisconnectFrame() {
        val server = ServerSocket(0, 4, InetAddress.getByName("127.0.0.1"))
        val port = server.localPort
        val stopServer = AtomicBoolean(false)

        val serverThread = thread(isDaemon = true) {
            while (!stopServer.get()) {
                val client = try {
                    server.accept()
                } catch (_: Throwable) {
                    break
                }
                thread(isDaemon = true) {
                    client.use { sock ->
                        val dataIn = java.io.DataInputStream(sock.getInputStream())
                        val out = sock.getOutputStream()
                        val hdr2 = ByteArray(2)
                        var sentDisconnect = false
                        while (!stopServer.get()) {
                            val ok = try {
                                dataIn.readFully(hdr2)
                                if (hdr2[0] == 0x44.toByte() && hdr2[1] == 0x53.toByte()) {
                                    dataIn.readFully(ByteArray(PacketEncoder.INPUT_PACKET_LEN - 2))
                                    if (!sentDisconnect) {
                                        sentDisconnect = true
                                        val disc = PacketEncoder.encodeAuthFrame(
                                            JSONObject()
                                                .put("type", "auth_result")
                                                .put("status", "disconnected")
                                                .put("mode", "encrypted")
                                                .put("reason", "PC switched to Encrypted mode — pairing required"),
                                        )
                                        out.write(disc)
                                        out.flush()
                                    }
                                } else if (hdr2[0] == 0x47.toByte() && hdr2[1] == 0x50.toByte()) {
                                    val ext = ByteArray(2)
                                    dataIn.readFully(ext)
                                    if (ext[1] == PacketEncoder.EXT_KIND_AUTH) {
                                        val lenBytes = ByteArray(2)
                                        dataIn.readFully(lenBytes)
                                        val jl = ByteBuffer.wrap(lenBytes).order(ByteOrder.LITTLE_ENDIAN).short.toInt() and 0xFFFF
                                        val body = ByteArray(jl)
                                        dataIn.readFully(body)
                                        val json = JSONObject(String(body, Charsets.UTF_8))
                                        if (json.optString("type") == "auth_hello") {
                                            val reply = PacketEncoder.encodeAuthFrame(
                                                JSONObject()
                                                    .put("type", "auth_result")
                                                    .put("status", "ok")
                                                    .put("mode", "free"),
                                            )
                                            out.write(reply)
                                            out.flush()
                                        }
                                    } else if (ext[1] == 0x03.toByte()) {
                                        dataIn.readFully(ByteArray(4))
                                    } else {
                                        break
                                    }
                                } else {
                                    break
                                }
                                true
                            } catch (_: Throwable) {
                                false
                            }
                            if (!ok) break
                        }
                    }
                }
            }
        }

        val connectedLatch = CountDownLatch(1)
        val disconnectedLatch = CountDownLatch(1)
        val disconnectErr = AtomicReference<String?>(null)
        val transport = SocketTransport(
            onRumble = { _, _ -> },
            onConnected = { connectedLatch.countDown() },
            onDisconnected = { err ->
                disconnectErr.set(err)
                disconnectedLatch.countDown()
            },
        )

        transport.start("127.0.0.1", port, TransportMode.TCP_ADB, 2, "d-tcp", "Phone", null, null)
        assertTrue(connectedLatch.await(3, TimeUnit.SECONDS))
        assertTrue(disconnectedLatch.await(3, TimeUnit.SECONDS))
        assertEquals("PC switched to Encrypted mode — pairing required", disconnectErr.get())

        transport.stop()
        stopServer.set(true)
        server.close()
        serverThread.join(500)
    }

    @Test
    fun decodeAuthFrame_rejectsTrailingGarbageAndHighBitSessionIdWorks() {
        val valid = PacketEncoder.encodeAuthFrame(JSONObject().put("type", "auth_result").put("status", "ok"))
        assertNotNull(PacketEncoder.decodeAuthFrame(valid, valid.size))
        val withTrailing = valid + byteArrayOf(0x00)
        assertNull(PacketEncoder.decodeAuthFrame(withTrailing, withTrailing.size))

        // Unsigned 32-bit session ID with MSB set (> Int.MAX_VALUE)
        val highSid = 0xB2D05E00L.toInt()
        val key = ByteArray(32) { 0x33 }
        val client = SessionCrypto(highSid, key)
        val server = SessionCrypto(highSid, key)
        val frame = server.encryptFrameWithDir(CryptoEngine.DIR_PC2P, byteArrayOf(0x52, 0x4D, 50, 60))
        assertArrayEquals(byteArrayOf(0x52, 0x4D, 50, 60), client.decryptFrame(frame, frame.size))
    }

    @Test
    fun tcpFreeMode_disconnectNoticeSurvivesImmediateShutdownOutputAndClose() {
        val server = ServerSocket(0, 4, InetAddress.getByName("127.0.0.1"))
        val port = server.localPort
        val stopServer = AtomicBoolean(false)

        val serverThread = thread(isDaemon = true) {
            while (!stopServer.get()) {
                val client = try {
                    server.accept()
                } catch (_: Throwable) {
                    break
                }
                thread(isDaemon = true) {
                    client.use { sock ->
                        val dataIn = java.io.DataInputStream(sock.getInputStream())
                        val out = sock.getOutputStream()
                        val hdr2 = ByteArray(2)
                        var dsCount = 0
                        while (!stopServer.get()) {
                            val ok = try {
                                dataIn.readFully(hdr2)
                                if (hdr2[0] == 0x44.toByte() && hdr2[1] == 0x53.toByte()) {
                                    dataIn.readFully(ByteArray(PacketEncoder.INPUT_PACKET_LEN - 2))
                                    dsCount++
                                    if (dsCount == 3) {
                                        val disc = PacketEncoder.encodeAuthFrame(
                                            JSONObject()
                                                .put("type", "auth_result")
                                                .put("status", "disconnected")
                                                .put("mode", "encrypted")
                                                .put("reason", "PC switched to Encrypted mode — pairing required"),
                                        )
                                        out.write(disc)
                                        out.flush()
                                        sock.shutdownOutput()
                                        break
                                    }
                                } else if (hdr2[0] == 0x47.toByte() && hdr2[1] == 0x50.toByte()) {
                                    val ext = ByteArray(2)
                                    dataIn.readFully(ext)
                                    if (ext[1] == PacketEncoder.EXT_KIND_AUTH) {
                                        val lenBytes = ByteArray(2)
                                        dataIn.readFully(lenBytes)
                                        val jl = ByteBuffer.wrap(lenBytes).order(ByteOrder.LITTLE_ENDIAN).short.toInt() and 0xFFFF
                                        val body = ByteArray(jl)
                                        dataIn.readFully(body)
                                        val json = JSONObject(String(body, Charsets.UTF_8))
                                        if (json.optString("type") == "auth_hello") {
                                            val reply = PacketEncoder.encodeAuthFrame(
                                                JSONObject()
                                                    .put("type", "auth_result")
                                                    .put("status", "ok")
                                                    .put("mode", "free"),
                                            )
                                            out.write(reply)
                                            out.flush()
                                        }
                                    } else if (ext[1] == 0x03.toByte()) {
                                        dataIn.readFully(ByteArray(4))
                                    } else {
                                        break
                                    }
                                } else {
                                    break
                                }
                                true
                            } catch (_: Throwable) {
                                false
                            }
                            if (!ok) break
                        }
                    }
                }
            }
        }

        val connectedLatch = CountDownLatch(1)
        val disconnectedLatch = CountDownLatch(1)
        val disconnectErr = AtomicReference<String?>(null)
        val remoteMode = AtomicReference<String?>(null)
        val transport = SocketTransport(
            onRumble = { _, _ -> },
            onConnected = { connectedLatch.countDown() },
            onDisconnected = { err ->
                disconnectErr.set(err)
                disconnectedLatch.countDown()
            },
            onRemoteModeChanged = { mode -> remoteMode.set(mode) },
        )

        transport.start("127.0.0.1", port, TransportMode.TCP_ADB, 2, "d-tcp-race", "Phone", null, null)
        assertTrue(connectedLatch.await(3, TimeUnit.SECONDS))
        assertTrue(disconnectedLatch.await(3, TimeUnit.SECONDS))
        assertEquals("PC switched to Encrypted mode — pairing required", disconnectErr.get())
        assertEquals("encrypted", remoteMode.get())

        transport.stop()
        stopServer.set(true)
        server.close()
        serverThread.join(500)
    }
}
