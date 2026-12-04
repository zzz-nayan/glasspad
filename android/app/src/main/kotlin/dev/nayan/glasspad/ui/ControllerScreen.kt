package dev.nayan.glasspad.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.model.GamepadState
import dev.nayan.glasspad.net.SocketTransport
import dev.nayan.glasspad.net.TransportMode

@Composable
fun ControllerScreen(transport: SocketTransport) {
    var host by remember { mutableStateOf("192.168.1.100") }
    var connected by remember { mutableStateOf(false) }
    var mode by remember { mutableStateOf(TransportMode.UDP) }
    var state by remember { mutableStateOf(GamepadState()) }

    fun updateState(next: GamepadState) {
        state = next
        transport.updateState(next)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xFF0D1117))
            .padding(16.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        ShoulderTriggers(
            onButtonChange = { mask, pressed -> updateState(state.withButton(mask, pressed)) },
            onTriggerChange = { isLeft, value ->
                updateState(if (isLeft) state.copy(l2 = value) else state.copy(r2 = value))
            },
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AnalogStick(size = 160.dp) { x, y ->
                updateState(state.copy(lx = x, ly = y))
            }

            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = host,
                    onValueChange = { host = it },
                    label = { Text("PC IP") },
                    singleLine = true,
                    modifier = Modifier.width(170.dp),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = {
                            mode = if (mode == TransportMode.UDP) TransportMode.TCP_ADB else TransportMode.UDP
                        },
                    ) {
                        Text(if (mode == TransportMode.UDP) "UDP" else "ADB TCP")
                    }
                    Button(
                        onClick = {
                            if (connected) {
                                transport.stop()
                                connected = false
                            } else {
                                val targetHost = if (mode == TransportMode.TCP_ADB) "127.0.0.1" else host.trim()
                                transport.start(targetHost, 5555, mode)
                                connected = true
                            }
                        },
                    ) {
                        Text(if (connected) "Disconnect" else "Connect")
                    }
                }
            }

            ActionCluster { mask, pressed ->
                updateState(state.withButton(mask, pressed))
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.Center,
        ) {
            AnalogStick(size = 130.dp) { x, y ->
                updateState(state.copy(rx = x, ry = y))
            }
        }
    }
}
