package dev.nayan.glasspad.input

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import kotlin.math.roundToInt

class ImuEngine(
    context: Context,
    private val onSample: (gx: Short, gy: Short, gz: Short, ax: Short, ay: Short, az: Short) -> Unit,
) : SensorEventListener {
    private val sensorManager = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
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
        when (event.sensor.type) {
            Sensor.TYPE_GYROSCOPE -> {
                // rad/s -> DS4 gyro units (~16 LSB per deg/s; 1 rad/s = 57.2958 deg/s -> ~916.73)
                gx = clampShort(event.values[0] * 916.73f)
                gy = clampShort(event.values[1] * 916.73f)
                gz = clampShort(event.values[2] * 916.73f)
            }
            Sensor.TYPE_ACCELEROMETER -> {
                // m/s^2 -> DS4 accel units (1g = 9.80665 m/s^2 = 8192 LSB)
                ax = clampShort((event.values[0] / 9.80665f) * 8192f)
                ay = clampShort((event.values[1] / 9.80665f) * 8192f)
                az = clampShort((event.values[2] / 9.80665f) * 8192f)
            }
        }
        val now = android.os.SystemClock.elapsedRealtime()
        if (now - lastEmitMs >= 10L) {
            lastEmitMs = now
            onSample(gx, gy, gz, ax, ay, az)
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    private fun clampShort(v: Float): Short =
        v.roundToInt().coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort()
}
