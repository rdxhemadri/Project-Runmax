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
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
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
    private var scanCallback: ScanCallback? = null
    private val seen = HashSet<String>()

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

    /**
     * A device name for a list row. `BluetoothDevice.name` throws
     * `SecurityException` when BLUETOOTH_CONNECT is denied (Android 12+), and a
     * strap picker must still open in that case.
     */
    fun label(d: BluetoothDevice): String = try {
        d.name?.takeIf { it.isNotBlank() } ?: "Paired device"
    } catch (e: SecurityException) {
        "Paired device"
    }

    private fun adapter(): BluetoothAdapter? {
        val mgr = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
        return mgr?.adapter
    }

    /**
     * Scan for nearby BLE devices, not only the ones already paired in Android
     * settings. A chest strap does not need to be bonded to be used, and many
     * users never open the system Bluetooth screen, so this is the only path
     * that works for a fresh strap.
     *
     * `onFound(name, address, advertisesHeartRate)` fires on the scanner thread.
     */
    @SuppressLint("MissingPermission")
    fun startScan(onFound: (String, String, Boolean) -> Unit) {
        val a = adapter()
        if (a == null) {
            onStatus("Bluetooth not available")
            return
        }
        if (!a.isEnabled) {
            onStatus("Turn Bluetooth on")
            return
        }
        if (!hasScanPermission()) {
            onStatus("Scan permission missing")
            return
        }
        stopScan()
        val s = try {
            a.bluetoothLeScanner
        } catch (e: SecurityException) {
            Log.w(TAG, "scanner denied", e)
            null
        }
        if (s == null) {
            onStatus("This phone has no BLE scanner")
            return
        }
        seen.clear()
        val cb = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                val d = result.device ?: return
                val addr = d.address ?: return
                if (!seen.add(addr)) return
                val name = try {
                    d.name
                } catch (e: SecurityException) {
                    null
                } ?: result.scanRecord?.deviceName
                if (name.isNullOrBlank()) return
                val hr = result.scanRecord?.serviceUuids
                    ?.any { it.uuid == HR_SERVICE } == true
                onFound(name, addr, hr)
            }

            override fun onScanFailed(errorCode: Int) {
                onStatus("Scan failed ($errorCode)")
            }
        }
        scanCallback = cb
        try {
            s.startScan(
                null,
                ScanSettings.Builder()
                    .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
                    .build(),
                cb,
            )
            onStatus("Scanning")
        } catch (e: SecurityException) {
            Log.w(TAG, "scan denied", e)
            onStatus("Scan permission missing")
        }
    }

    @SuppressLint("MissingPermission")
    fun stopScan() {
        val cb = scanCallback ?: return
        scanCallback = null
        try {
            adapter()?.bluetoothLeScanner?.stopScan(cb)
        } catch (e: SecurityException) {
            Log.w(TAG, "stopScan denied", e)
        } catch (e: IllegalStateException) {
            Log.w(TAG, "stopScan failed", e)
        }
    }

    private fun hasScanPermission(): Boolean {
        val perm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            android.Manifest.permission.BLUETOOTH_SCAN
        } else {
            // Android 6-11 gates BLE scans behind location permission.
            android.Manifest.permission.ACCESS_FINE_LOCATION
        }
        return context.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED
    }

    @SuppressLint("MissingPermission")
    fun connect(target: BluetoothDevice) {
        if (!hasConnectPermission()) {
            onStatus("Bluetooth permission missing")
            return
        }
        stopScan()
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
        stopScan()
        try {
            gatt?.disconnect()
            gatt?.close()
        } catch (e: SecurityException) {
            Log.w(TAG, "disconnect denied", e)
        }
        gatt = null
    }

    internal companion object {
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
