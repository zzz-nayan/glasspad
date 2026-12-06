package dev.nayan.glasspad.net

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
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
}
