package dev.nayan.glasspad.input

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.display.DisplayManager
import android.view.Display
import android.view.Surface
import kotlin.math.roundToInt
import kotlin.math.sqrt

class ImuEngine(
    context: Context,
    private val onSample: (gx: Short, gy: Short, gz: Short, ax: Short, ay: Short, az: Short) -> Unit,
) : SensorEventListener {
    private val sensorManager = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
    private val displayManager = context.getSystemService(Context.DISPLAY_SERVICE) as? DisplayManager
    private val gyroSensor = sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    private val accelSensor = sensorManager?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)

    @Volatile
    private var running = false
    private var gx: Short = 0
    private var gy: Short = 0
    private var gz: Short = 0
    private var ax: Short = 0
    private var ay: Short = 8192
    private var az: Short = 0
    private var lastAccelRaw = floatArrayOf(0f, 9.80665f, 0f)
    private var hasAccel = false
    private var lastEmitMs = 0L

    val isSupported: Boolean
        get() = gyroSensor != null || accelSensor != null

    fun start() {
        if (running || sensorManager == null) return
        running = true
        gyroSensor?.let { sensorManager.registerListener(this, it, SensorManager.SENSOR_DELAY_GAME) }
        accelSensor?.let { sensorManager.registerListener(this, it, SensorManager.SENSOR_DELAY_GAME) }
    }

    fun stop() {
        if (!running) return
        running = false
        sensorManager?.unregisterListener(this)
    }

    override fun onSensorChanged(event: SensorEvent) {
        if (!running) return
        val rotation = displayManager?.getDisplay(Display.DEFAULT_DISPLAY)?.rotation ?: Surface.ROTATION_0
        when (event.sensor.type) {
            Sensor.TYPE_GYROSCOPE -> {
                val (wRight, wUp, wOut) = rotateToScreen(
                    event.values[0],
                    event.values[1],
                    event.values[2],
                    rotation,
                )
                // Pitch: +wRight tilts controller back/camera up -> positive gyroX.
                // Yaw: dot with gravity-up vector in device coords so steering/turning right
                // yields positive gyroY regardless of vertical vs flat hold angle.
                val yawRight = computeWorldYawRight(
                    event.values[0],
                    event.values[1],
                    event.values[2],
                    wUp,
                    wOut,
                )
                // rad/s -> DS4 gyro units (~16 LSB per deg/s; 1 rad/s = 57.2958 deg/s -> ~916.73)
                gx = clampShort(wRight * 916.73f)
                gy = clampShort(yawRight * 916.73f)
                gz = clampShort(-wOut * 916.73f)
            }
            Sensor.TYPE_ACCELEROMETER -> {
                lastAccelRaw[0] = event.values[0]
                lastAccelRaw[1] = event.values[1]
                lastAccelRaw[2] = event.values[2]
                hasAccel = true
                val (aRight, aUp, aOut) = rotateToScreen(
                    event.values[0],
                    event.values[1],
                    event.values[2],
                    rotation,
                )
                // m/s^2 -> DS4 accel units (1g = 9.80665 m/s^2 = 8192 LSB)
                ax = clampShort((aRight / 9.80665f) * 8192f)
                ay = clampShort((aUp / 9.80665f) * 8192f)
                az = clampShort((aOut / 9.80665f) * 8192f)
            }
        }
        val now = android.os.SystemClock.elapsedRealtime()
        if (now - lastEmitMs >= 10L) {
            lastEmitMs = now
            onSample(gx, gy, gz, ax, ay, az)
        }
    }

    private fun computeWorldYawRight(
        rx: Float,
        ry: Float,
        rz: Float,
        wUp: Float,
        wOut: Float,
    ): Float {
        if (hasAccel) {
            val gNorm = sqrt(
                lastAccelRaw[0] * lastAccelRaw[0] +
                    lastAccelRaw[1] * lastAccelRaw[1] +
                    lastAccelRaw[2] * lastAccelRaw[2],
            )
            if (gNorm > 2.0f) {
                val ux = lastAccelRaw[0] / gNorm
                val uy = lastAccelRaw[1] / gNorm
                val uz = lastAccelRaw[2] / gNorm
                return -(rx * ux + ry * uy + rz * uz)
            }
        }
        return -0.7071f * (wUp + wOut)
    }

    private fun rotateToScreen(
        x: Float,
        y: Float,
        z: Float,
        rotation: Int,
    ): Triple<Float, Float, Float> = when (rotation) {
        Surface.ROTATION_90 -> Triple(-y, x, z)
        Surface.ROTATION_180 -> Triple(-x, -y, z)
        Surface.ROTATION_270 -> Triple(y, -x, z)
        else -> Triple(x, y, z)
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    private fun clampShort(v: Float): Short =
        v.roundToInt().coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort()
}
