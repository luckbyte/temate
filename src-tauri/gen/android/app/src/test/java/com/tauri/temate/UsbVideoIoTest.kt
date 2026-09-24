package com.tauri.temate

import org.junit.Assert.*
import org.junit.Test
import java.util.concurrent.CancellationException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutionException
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicInteger

class UsbVideoIoTest {
    @Test
    fun completesSuccessfulOperations() {
        UsbVideoIo().use { io ->
            val cancellations = AtomicInteger()
            assertEquals(42, io.submit(0, Any(), { cancellations.incrementAndGet() }) { 42 }.get(2, TimeUnit.SECONDS))
            assertEquals(0, cancellations.get())
        }
    }

    @Test
    fun timeoutCancelsProviderAndDiscardsLateResult() {
        val release = CountDownLatch(1)
        val cancelled = CountDownLatch(1)
        val discarded = CountDownLatch(1)
        try {
            UsbVideoIo(100).use { io ->
                val started = CountDownLatch(1)
                val future = io.submit(0, Any(), { cancelled.countDown() }, { discarded.countDown() }) {
                    started.countDown()
                    release.await()
                    42
                }
                assertTrue(started.await(2, TimeUnit.SECONDS))
                val error = assertThrows(ExecutionException::class.java) { future.get(2, TimeUnit.SECONDS) }
                assertTrue(error.cause is TimeoutException)
                assertTrue(cancelled.await(2, TimeUnit.SECONDS))
                release.countDown()
                assertTrue(discarded.await(2, TimeUnit.SECONDS))
            }
        } finally {
            release.countDown()
        }
    }

    @Test
    fun releasingOneSourceDoesNotCancelAnother() {
        val release = CountDownLatch(1)
        try {
            UsbVideoIo().use { io ->
                val owner = Any()
                val first = io.submit(0, owner, {}) { release.await(); 1 }
                val second = io.submit(0, Any(), {}) { release.await(); 2 }
                io.cancelOwner(owner)
                assertThrows(CancellationException::class.java) { first.get(2, TimeUnit.SECONDS) }
                release.countDown()
                assertEquals(2, second.get(2, TimeUnit.SECONDS))
            }
        } finally {
            release.countDown()
        }
    }

    @Test
    fun oldDocumentCannotSurviveReloadOrReturnNavigation() {
        val release = CountDownLatch(1)
        try {
            UsbVideoIo().use { io ->
                val old = io.submit(0, Any(), {}) { release.await(); 1 }
                val current = io.submit(2, Any(), {}) { release.await(); 2 }
                io.cancelOlderGenerations(2)
                assertThrows(CancellationException::class.java) { old.get(2, TimeUnit.SECONDS) }
                release.countDown()
                assertEquals(2, current.get(2, TimeUnit.SECONDS))
            }
        } finally {
            release.countDown()
        }
    }

    @Test
    fun shutdownCancelsPendingAndRejectsNewWork() {
        val release = CountDownLatch(1)
        val io = UsbVideoIo()
        try {
            val future = io.submit(0, Any(), {}) { release.await(); 1 }
            io.close()
            assertThrows(CancellationException::class.java) { future.get(2, TimeUnit.SECONDS) }
            val rejected = io.submit(0, Any(), {}) { 2 }
            val error = assertThrows(ExecutionException::class.java) { rejected.get(2, TimeUnit.SECONDS) }
            assertTrue(error.cause is IllegalStateException)
        } finally {
            release.countDown()
            io.close()
        }
    }

    @Test
    fun stalledCancellationDoesNotBlockDeadlinesOrStreamCleanup() {
        val release = CountDownLatch(1)
        val cleanupFinished = CountDownLatch(1)
        try {
            UsbVideoIo(100).use { io ->
                val first = io.submit(0, Any(), { release.await() }) { release.await(); 1 }
                val second = io.submit(0, Any(), { release.await() }) { release.await(); 2 }
                for (future in listOf(first, second)) {
                    val error = assertThrows(ExecutionException::class.java) { future.get(2, TimeUnit.SECONDS) }
                    assertTrue(error.cause is TimeoutException)
                }
                io.cleanup { cleanupFinished.countDown() }
                assertTrue(cleanupFinished.await(2, TimeUnit.SECONDS))
            }
        } finally {
            release.countDown()
        }
    }

    @Test
    fun stuckProvidersCannotCreateUnboundedWork() {
        val release = CountDownLatch(1)
        val io = UsbVideoIo()
        try {
            val started = CountDownLatch(4)
            val calls = AtomicInteger()
            val operations = (0 until 12).map {
                io.submit(0, Any(), {}) {
                    calls.incrementAndGet()
                    started.countDown()
                    release.await()
                }
            }
            assertTrue(started.await(2, TimeUnit.SECONDS))
            val overflow = io.submit(0, Any(), {}) { fail("Queue limit was not enforced") }
            val error = assertThrows(ExecutionException::class.java) { overflow.get(2, TimeUnit.SECONDS) }
            assertTrue(error.cause is RejectedExecutionException)
            io.close()
            operations.forEach { assertThrows(CancellationException::class.java) { it.get(2, TimeUnit.SECONDS) } }
            assertEquals(4, calls.get())
        } finally {
            release.countDown()
            io.close()
        }
    }
}
