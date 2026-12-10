package ai.runmax

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * Heart Rate Measurement parsing, the one place a home-grown BLE reader breaks:
 * bit 0 of the flags byte says whether bpm is one byte or two, little-endian.
 */
class BleParseTest {

    @Test
    fun eightBitMeasurement() {
        assertEquals(72, BleHr.parse(byteArrayOf(0x00, 0x48)))
    }

    @Test
    fun sixteenBitMeasurementIsLittleEndian() {
        // flags 0x01, then 300 = 0x012C
        assertEquals(300, BleHr.parse(byteArrayOf(0x01, 0x2C.toByte(), 0x01)))
    }

    @Test
    fun missingOrShortPayloadsAreIgnored() {
        assertNull(BleHr.parse(null))
        assertNull(BleHr.parse(ByteArray(0)))
        assertNull(BleHr.parse(byteArrayOf(0x00)))
        assertNull(BleHr.parse(byteArrayOf(0x01, 0x2C.toByte())))
    }

    @Test
    fun highBpmStillParses() {
        assertEquals(201, BleHr.parse(byteArrayOf(0x00, 0xC9.toByte())))
    }
}
