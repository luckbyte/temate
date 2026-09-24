package com.tauri.temate

import java.io.Closeable
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.CancellationException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean

internal class UsbVideoIo(private val timeoutMillis: Long = 8_000) : Closeable {
    private class Pending(
        val generation: Long,
        val owner: Any,
        val future: CompletableFuture<*>,
        val cancel: () -> Unit
    )

    private val closed = AtomicBoolean(false)
    private val workers = ThreadPoolExecutor(4, 4, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue<Runnable>(8))
    private val cancellations = ThreadPoolExecutor(2, 2, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue<Runnable>(16))
    private val cleanup = ThreadPoolExecutor(2, 2, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue<Runnable>(8))
    private val deadlines = Executors.newSingleThreadScheduledExecutor()
    private val pending = ConcurrentHashMap.newKeySet<Pending>()

    fun cleanup(action: () -> Unit) {
        cleanup.execute(action)
    }

    private fun cancel(operation: Pending, reason: Exception) {
        if (operation.future.completeExceptionally(reason)) {
            try {
                cancellations.execute {
                    try {
                        operation.cancel()
                    } catch (error: Exception) {
                        reason.addSuppressed(error)
                    }
                }
            } catch (error: RejectedExecutionException) {
                reason.addSuppressed(error)
            }
        }
    }

    fun cancelOwner(owner: Any) {
        pending.filter { it.owner === owner }.forEach { cancel(it, CancellationException("Video source was released")) }
    }

    fun cancelOlderGenerations(generation: Long) {
        pending.filter { it.generation != generation }.forEach { cancel(it, CancellationException("Video document changed")) }
    }

    fun <T> submit(
        generation: Long,
        owner: Any,
        cancel: () -> Unit,
        discard: (T) -> Unit = {},
        action: () -> T
    ): CompletableFuture<T> {
        val future = CompletableFuture<T>()
        val operation = Pending(generation, owner, future, cancel)
        pending.add(operation)
        try {
            check(!closed.get()) { "USB video I/O is closed" }
            val deadline = deadlines.schedule({
                cancel(operation, TimeoutException("USB video I/O timed out"))
            }, timeoutMillis, TimeUnit.MILLISECONDS)
            try {
                workers.execute {
                    try {
                        if (!future.isDone) {
                            val result = action()
                            if (!future.complete(result)) discard(result)
                        }
                    } catch (error: Exception) {
                        future.completeExceptionally(error)
                    } finally {
                        pending.remove(operation)
                        deadline.cancel(false)
                    }
                }
            } catch (error: Exception) {
                deadline.cancel(false)
                throw error
            }
        } catch (error: Exception) {
            pending.remove(operation)
            future.completeExceptionally(error)
        }
        return future
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) {
            pending.forEach { cancel(it, CancellationException("USB video I/O is closed")) }
            deadlines.shutdown()
            workers.shutdown()
            cancellations.shutdown()
            cleanup.shutdown()
        }
    }
}
