package com.tauri.temate

import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.io.FileInputStream
import java.io.IOException
import java.io.RandomAccessFile

class UsbVideoStreamTest {
    private fun fixture(test: (File, ByteArray) -> Unit) {
        val file = File.createTempFile("usb-video-stream", ".mp4")
        try {
            val bytes = ByteArray(2 * 1024 * 1024 + 79) { (it % 251).toByte() }
            file.writeBytes(bytes)
            test(file, bytes)
        } finally {
            file.delete()
        }
    }

    private fun readRange(file: File, header: String?): ByteArray {
        val range = UsbVideoRange.parse(header, file.length())
        return UsbVideoStream(FileInputStream(file), file.length(), range.end + 1, {}, {}).use { stream ->
            assertEquals(file.length().toInt(), stream.available())
            assertEquals(range.start, stream.skip(range.start))
            stream.readBytes()
        }
    }

    @Test
    fun webViewSeekDoesNotApplyRangeTwice() = fixture { file, bytes ->
        for (offset in listOf(0, 1, 64, 1024, 1024 * 1024, bytes.size - 64)) {
            assertArrayEquals(bytes.copyOfRange(offset, offset + 64), readRange(file, "bytes=$offset-${offset + 63}"))
        }
    }

    @Test
    fun supportsOpenEndedSuffixAndClampedRanges() = fixture { file, bytes ->
        assertArrayEquals(bytes.copyOfRange(1_048_576, bytes.size), readRange(file, "bytes=1048576-"))
        assertArrayEquals(bytes.takeLast(64).toByteArray(), readRange(file, "bytes=-64"))
        assertArrayEquals(bytes, readRange(file, "bytes=-9999999"))
        assertArrayEquals(bytes.takeLast(79).toByteArray(), readRange(file, "bytes=2097152-9999999"))
    }

    @Test
    fun noRangeStreamsTheWholeFileWithoutOneMiBLimit() = fixture { file, bytes ->
        assertArrayEquals(bytes, readRange(file, null))
    }

    @Test
    fun rejectsMalformedAndUnsatisfiableRanges() {
        for (header in listOf("bytes=", "bytes=-", "bytes=-0", "bytes=10-9", "bytes=20-", "bytes=0-1,3-4",
            "items=0-1", "bytes=+1-2", "bytes=9999999999999999999999-")) {
            assertThrows(IllegalArgumentException::class.java) { UsbVideoRange.parse(header, 20) }
        }
        assertThrows(IllegalArgumentException::class.java) { UsbVideoRange.parse(null, 0) }
        assertThrows(IllegalArgumentException::class.java) { UsbVideoRange.parse(null, Int.MAX_VALUE.toLong() + 1) }
    }

    @Test
    fun readsStayBoundedAndStopAtTheRequestedEnd() = fixture { file, bytes ->
        UsbVideoStream(FileInputStream(file), file.length(), 70_000, {}, {}).use { stream ->
            val buffer = ByteArray(1024 * 1024)
            assertEquals(65_536, stream.read(buffer))
            assertArrayEquals(bytes.copyOfRange(0, 65_536), buffer.copyOfRange(0, 65_536))
            assertEquals(4_464, stream.read(buffer))
            assertEquals(-1, stream.read(buffer))
        }
    }

    @Test
    fun headKeepsFullLengthButReturnsNoBody() = fixture { file, _ ->
        UsbVideoStream(FileInputStream(file), file.length(), 0, {}, {}).use { stream ->
            assertEquals(file.length().toInt(), stream.available())
            assertEquals(-1, stream.read())
        }
    }

    @Test
    fun closeReleasesDescriptorAndSlotExactlyOnce() = fixture { file, _ ->
        var closes = 0
        val input = FileInputStream(file)
        val stream = UsbVideoStream(input, file.length(), file.length(), {}, { closes++ })
        stream.close()
        stream.close()
        assertEquals(1, closes)
        assertFalse(input.channel.isOpen)
        assertThrows(IOException::class.java) { stream.read() }
        assertThrows(IOException::class.java) { stream.skip(64) }
    }

    @Test
    fun endOfRangeReleasesTheStreamSlot() = fixture { file, _ ->
        var closes = 0
        val input = FileInputStream(file)
        UsbVideoStream(input, file.length(), 64, {}, { closes++ }).use { stream ->
            assertEquals(64, stream.readBytes().size)
            assertEquals(1, closes)
            assertFalse(input.channel.isOpen)
        }
        assertEquals(1, closes)
    }

    @Test
    fun releasedSourceCannotPublishBytes() = fixture { file, _ ->
        var valid = true
        val input = FileInputStream(file)
        UsbVideoStream(input, file.length(), file.length(), { check(valid) }, {}).use { stream ->
            assertTrue(stream.read() >= 0)
            valid = false
            assertThrows(IOException::class.java) { stream.read(ByteArray(64)) }
            assertFalse(input.channel.isOpen)
        }
    }

    @Test
    fun validatesAgainAfterRead() = fixture { file, _ ->
        var validations = 0
        val input = FileInputStream(file)
        UsbVideoStream(input, file.length(), file.length(), { check(++validations < 2) }, {}).use { stream ->
            assertThrows(IOException::class.java) { stream.read(ByteArray(64)) }
            assertFalse(input.channel.isOpen)
        }
    }

    @Test
    fun truncationFailsRatherThanReturningPartialVideo() = fixture { file, _ ->
        UsbVideoStream(FileInputStream(file), file.length(), file.length(), {}, {}).use { stream ->
            RandomAccessFile(file, "rw").use { it.setLength(64) }
            assertThrows(IOException::class.java) { stream.read() }
        }
    }

    @Test
    fun seeksNearWebViewSizeLimitWithoutReadingPrefix() {
        val file = File.createTempFile("usb-video-sparse", ".mp4")
        try {
            RandomAccessFile(file, "rw").use {
                it.setLength(Int.MAX_VALUE.toLong())
                it.seek(file.length() - 1)
                it.write(42)
            }
            assertArrayEquals(byteArrayOf(42), readRange(file, "bytes=-1"))
        } finally {
            file.delete()
        }
    }
}
