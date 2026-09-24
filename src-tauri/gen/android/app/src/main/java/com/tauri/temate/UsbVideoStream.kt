package com.tauri.temate

import java.io.FileInputStream
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.atomic.AtomicBoolean

internal data class UsbVideoRange(val start: Long, val end: Long) {
    val length: Long get() = end - start + 1

    companion object {
        fun parse(value: String?, size: Long): UsbVideoRange {
            require(size in 1..Int.MAX_VALUE.toLong()) { "Video exceeds Android WebView's 2 GiB stream limit" }
            if (value == null) return UsbVideoRange(0, size - 1)
            val match = Regex("bytes=(\\d*)-(\\d*)").matchEntire(value.trim())
                ?: throw IllegalArgumentException("Invalid or multiple video ranges")
            val (first, last) = match.destructured
            require(first.isNotEmpty() || last.isNotEmpty()) { "Invalid video range" }
            if (first.isEmpty()) {
                val suffix = last.toLongOrNull() ?: throw IllegalArgumentException("Invalid video range")
                require(suffix > 0) { "Unsatisfiable video range" }
                return UsbVideoRange((size - suffix).coerceAtLeast(0), size - 1)
            }
            val start = first.toLongOrNull() ?: throw IllegalArgumentException("Invalid video range")
            val end = if (last.isEmpty()) size - 1 else
                (last.toLongOrNull() ?: throw IllegalArgumentException("Invalid video range")).coerceAtMost(size - 1)
            require(start < size && end >= start) { "Unsatisfiable video range" }
            return UsbVideoRange(start, end)
        }
    }
}

internal class UsbVideoStream(
    private val input: FileInputStream,
    private val size: Long,
    private val endExclusive: Long,
    private val validate: () -> Unit,
    private val onClose: (UsbVideoStream) -> Unit
) : InputStream() {
    private val closed = AtomicBoolean(false)
    private var position = 0L

    private fun checkOpen() {
        if (closed.get()) throw IOException("Video stream is closed")
        try {
            validate()
            if (input.channel.size() != size) throw IOException("USB video size changed")
        } catch (error: Exception) {
            close()
            throw IOException("USB video is no longer available", error)
        }
    }

    // WebView computes Range bounds from available() and then calls skip() itself.
    override fun available(): Int {
        checkOpen()
        return (size - position).toInt()
    }

    override fun skip(count: Long): Long {
        checkOpen()
        val skipped = count.coerceIn(0, size - position)
        input.channel.position(position + skipped)
        position += skipped
        checkOpen()
        return skipped
    }

    override fun read(): Int {
        val bytes = ByteArray(1)
        return if (read(bytes, 0, 1) == -1) -1 else bytes[0].toInt() and 0xff
    }

    override fun read(bytes: ByteArray, offset: Int, length: Int): Int {
        if (offset < 0 || length < 0 || offset > bytes.size - length) throw IndexOutOfBoundsException()
        checkOpen()
        if (length == 0) return 0
        if (position >= endExclusive) {
            close()
            return -1
        }
        try {
            val count = input.read(bytes, offset, minOf(length.toLong(), endExclusive - position, 65_536L).toInt())
            if (count <= 0) throw IOException("USB video was truncated")
            position += count
            checkOpen()
            return count
        } catch (error: Exception) {
            close()
            throw error
        }
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) {
            try {
                input.close()
            } finally {
                onClose(this)
            }
        }
    }
}
