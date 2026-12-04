package dev.nayan.glasspad.net

import dev.nayan.glasspad.model.GamepadState
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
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
) {
    private val running = AtomicBoolean(false)
    private val seq = AtomicInteger(0)
    private val latestState = AtomicReference(GamepadState())

    fun updateState(state: GamepadState) {
        latestState.set(state)
    }

    fun start(host: String, port: Int, mode: TransportMode) {
        stop()
        running.set(true)

        thread(isDaemon = true, name = "glasspad-tx") {
            when (mode) {
                TransportMode.UDP -> runUdp(host, port)
                TransportMode.TCP_ADB -> runTcp(host, port)
            }
        }
    }

    private fun runUdp(host: String, port: Int) {
        runCatching {
            val addr = InetAddress.getByName(host)
            val socket = DatagramSocket()
            socket.soTimeout = 100

            val rxThread = thread(isDaemon = true, name = "glasspad-udp-rx") {
                val rxBuf = ByteArray(16)
                val rxPkt = DatagramPacket(rxBuf, rxBuf.size)
                while (running.get()) {
                    runCatching {
                        socket.receive(rxPkt)
                        PacketEncoder.decodeRumble(rxBuf, rxPkt.length)?.let { (l, s) ->
                            onRumble(l, s)
                        }
                    }
                }
            }

            val txBuf = ByteArray(PacketEncoder.INPUT_PACKET_LEN)
            val txPkt = DatagramPacket(txBuf, txBuf.size, addr, port)
            while (running.get()) {
                val s = seq.getAndIncrement()
                PacketEncoder.encodeInput(latestState.get(), s, txBuf)
                runCatching { socket.send(txPkt) }
                Thread.sleep(4)
            }

            socket.close()
            rxThread.join(200)
        }
    }

    private fun runTcp(host: String, port: Int) {
        runCatching {
            val socket = Socket()
            socket.tcpNoDelay = true
            socket.connect(InetSocketAddress(host, port), 2000)
            val out = socket.getOutputStream()
            val inp = socket.getInputStream()

            val rxThread = thread(isDaemon = true, name = "glasspad-tcp-rx") {
                val rxBuf = ByteArray(PacketEncoder.RUMBLE_PACKET_LEN)
                while (running.get()) {
                    val read = runCatching { inp.read(rxBuf) }.getOrDefault(-1)
                    if (read <= 0) break
                    PacketEncoder.decodeRumble(rxBuf, read)?.let { (l, s) ->
                        onRumble(l, s)
                    }
                }
            }

            val txBuf = ByteArray(PacketEncoder.INPUT_PACKET_LEN)
            while (running.get()) {
                val s = seq.getAndIncrement()
                PacketEncoder.encodeInput(latestState.get(), s, txBuf)
                runCatching {
                    out.write(txBuf)
                    out.flush()
                }.onFailure { break }
                Thread.sleep(4)
            }

            socket.close()
            rxThread.join(200)
        }
    }

    fun stop() {
        running.set(false)
    }
}
