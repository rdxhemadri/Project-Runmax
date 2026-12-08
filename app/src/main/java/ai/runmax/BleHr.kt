package ai.runmax

import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import java.util.UUID

/**
 * Minimal BLE heart-rate strap reader.
 *
 * Deliberately not a "sensor framework": it connects to one device, subscribes
 * to the standard Heart Rate Measurement characteristic and emits beats per
 * minute. That is all a running app needs, it is ~150 lines instead of a
 * dependency, and it works identically on Android 7 and Android 15.
 *
 * Standard GATT layout (Bluetooth SIG):
 * * service 0x180D Heart Rate
 * * characteristic 0x2A37 Heart Rate Measurement
 * * descriptor 0x2902 Client Characteristic Configuration
 *
 * The measurement is either `uint8` or `uint16` bpm depending on bit 0 of the
 * flags byte, which is the single most common parsing bug in home-grown HR code.
 */
class BleHr(
    private val context: Context,
    private val onBpm: (Int) -> Unit,
    private val onStatus: (String) -> Unit = {},
) {
    private var gatt: BluetoothGatt? = null
    private var device: BluetoothDevice? = null
    private var retries = 0

    val isConnected: Boolean
        get() = gatt != null

    /** Devices already paired in Android settings. */
    fun bondedDevices(): List<BluetoothDevice> {
        val adapter = adapter() ?: return emptyList()
        val bonded = try {
            adapter.bondedDevices
        } catch (e: SecurityException) {
            Log.w(TAG, "bondedDevices denied", e)
            return emptyList()
        }
        return bonded.orEmpty().toList()
    }

    private fun adapter(): BluetoothAdapter? {
        val mgr = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
        return mgr?.adapter
    }

    @SuppressLint("MissingPermission")
    fun connect(target: BluetoothDevice) {
        if (!hasConnectPermission()) {
            onStatus("Bluetooth permission missing")
            return
        }
        disconnect()
        device = target
        onStatus("Connecting to ${target.name ?: target.address}")
        gatt = try {
            target.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE)
        } catch (e: SecurityException) {
            Log.w(TAG, "connect denied", e)
            null
        }
        if (gatt == null) onStatus("Could not start connection")
    }

    @SuppressLint("MissingPermission")
    fun connectAddress(address: String) {
        val a = adapter() ?: return
        val d = try {
            a.getRemoteDevice(address)
        } catch (e: Exception) {
            Log.w(TAG, "bad address", e)
            return
        }
        connect(d)
    }

    private fun hasConnectPermission(): Boolean {
        val perm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            android.Manifest.permission.BLUETOOTH_CONNECT
        } else {
            android.Manifest.permission.BLUETOOTH
        }
        return context.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED
    }

    private val callback = object : BluetoothGattCallback() {
        @SuppressLint("MissingPermission")
        override fun onConnectionStateChange(g: BluetoothGatt, status: Int, newState: Int) {
            when (newState) {
                BluetoothProfile.STATE_CONNECTED -> {
                    retries = 0
                    onStatus("Connected — discovering services")
                    g.discoverServices()
                }
                BluetoothProfile.STATE_DISCONNECTED -> {
                    onStatus("Strap disconnected")
                    g.close()
                    if (gatt === g) gatt = null
                    // Belt and braces: one retry, then give up quietly. A strap
                    // that is out of battery must not spin the radio all run.
                    val dev = device
                    if (dev != null && retries < 1) {
                        retries++
                        Log.i(TAG, "retrying HR connection")
                        gatt = dev.connectGatt(context, false, this, BluetoothDevice.TRANSPORT_LE)
                    }
                }
            }
        }

        @SuppressLint("MissingPermission")
        override fun onServicesDiscovered(g: BluetoothGatt, status: Int) {
            val ch = g.getService(HR_SERVICE)?.getCharacteristic(HR_MEASUREMENT)
            if (ch == null) {
                onStatus("This device has no heart-rate service")
                return
            }
            if (!g.setCharacteristicNotification(ch, true)) {
                onStatus("Could not subscribe")
                return
            }
            val cccd = ch.getDescriptor(CCCD)
            if (cccd != null) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    g.writeDescriptor(cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
                } else {
                    @Suppress("DEPRECATION")
                    cccd.value = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
                    @Suppress("DEPRECATION")
                    g.writeDescriptor(cccd)
                }
            }
            onStatus("Strap ready")
        }

        @Suppress("DEPRECATION")
        override fun onCharacteristicChanged(
            g: BluetoothGatt,
            ch: BluetoothGattCharacteristic,
        ) {
            if (ch.uuid != HR_MEASUREMENT) return
            val bpm = parse(ch.value) ?: return
            if (bpm > 25 && bpm < 240) onBpm(bpm)
        }

        override fun onCharacteristicChanged(
            g: BluetoothGatt,
            ch: BluetoothGattCharacteristic,
            value: ByteArray,
        ) {
            if (ch.uuid != HR_MEASUREMENT) return
            val bpm = parse(value) ?: return
            if (bpm > 25 && bpm < 240) onBpm(bpm)
        }
    }

    @SuppressLint("MissingPermission")
    fun disconnect() {
        try {
            gatt?.disconnect()
            gatt?.close()
        } catch (e: SecurityException) {
            Log.w(TAG, "disconnect denied", e)
        }
        gatt = null
    }

    private companion object {
        const val TAG = "RunmaxBle"
        val HR_SERVICE: UUID = UUID.fromString("0000180d-0000-1000-8000-00805f9b34fb")
        val HR_MEASUREMENT: UUID = UUID.fromString("00002a37-0000-1000-8000-00805f9b34fb")
        val CCCD: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")

        /** Heart Rate Measurement payload: flag byte, then bpm as u8 or u16 LE. */
        fun parse(value: ByteArray?): Int? {
            if (value == null || value.isEmpty()) return null
            val flags = value[0].toInt()
            val wide = flags and 0x01 != 0
            return if (wide) {
                if (value.size < 3) null
                else (value[1].toInt() and 0xFF) or ((value[2].toInt() and 0xFF) shl 8)
            } else {
                if (value.size < 2) null else value[1].toInt() and 0xFF
            }
        }
    }
}
