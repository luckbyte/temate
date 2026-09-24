package com.tauri.temate

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.database.Cursor
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbManager
import android.net.Uri
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.os.Process
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.system.Os
import android.system.OsConstants
import android.util.Log
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.webkit.WebViewCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONObject
import java.io.InputStream
import java.nio.ByteBuffer
import java.util.UUID
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Executors
import java.util.concurrent.Semaphore
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicReference

@InvokeArg
class SelectUsbFolderArgs {
    var forceSelect: Boolean = false
}

@InvokeArg
class ListUsbDirectoryArgs {
    lateinit var directory: String
}

@InvokeArg
class ReadUsbFileArgs {
    lateinit var path: String
    var offset: Long = -1
    var length: Int = 0
    var expectedScope: String? = null
    var expectedSize: Long? = null
    var expectedIdentity: String? = null
}

@InvokeArg
class StatUsbVideoArgs {
    lateinit var path: String
}

@InvokeArg
class CreateUsbVideoArgs {
    lateinit var path: String
    lateinit var owner: String
    lateinit var origin: String
}

@InvokeArg
class ReleaseUsbVideoArgs {
    lateinit var id: String
    lateinit var owner: String
}

@TauriPlugin
class UsbPlugin(private val activity: Activity) : Plugin(activity) {
    private class SelectedTree(val tree: Uri, val root: Uri) {
        val id = UUID.randomUUID().toString()
        val allowedDirectories = mutableSetOf(root.toString())
        val allowedFiles = mutableSetOf<String>()
    }

    private data class VideoSource(
        val scope: SelectedTree,
        val uri: Uri,
        val info: VideoInfo,
        val owner: String,
        val origin: String,
        val generation: Long
    ) {
        val streams = mutableSetOf<UsbVideoStream>()
    }

    private val scopeLock = Any()
    private var selectedTree: SelectedTree? = null
    private var videoWebView: WebView? = null
    private var videoOwner: String? = null
    private var videoOrigin: String? = null
    private var videoGeneration = 0L
    private val videoSources = mutableMapOf<String, VideoSource>()
    private val streamSlots = Semaphore(8)
    private val videoIo = UsbVideoIo()
    private val queries = Executors.newSingleThreadExecutor()
    private val videoQueries = ThreadPoolExecutor(
        4, 4, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue<Runnable>(8)
    )
    // Export never occupies the metadata or playback workers. One job spans the picker.
    private val exports = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue<Runnable>(1)
    )
    private class ExportRequest(val invoke: Invoke, val scope: SelectedTree, val uri: Uri) {
        val cancellation = CancellationSignal()
        var input: ParcelFileDescriptor.AutoCloseInputStream? = null
        var descriptor: ParcelFileDescriptor? = null
        var info: VideoInfo? = null
        var identity: List<Long>? = null
        var pickerPending = false
        var finished = false
    }
    private var pendingExport: ExportRequest? = null
    private var folderPickerPending = false
    private val folderPreferences = activity.getSharedPreferences("usb_folder", Context.MODE_PRIVATE)

    override fun load(webView: WebView) {
        val client = WebViewCompat.getWebViewClient(webView)
        if (client is UsbVideoWebViewClient) return
        check(client is RustWebViewClient && webView is RustWebView) { "USB video requires the Tauri WebView" }
        synchronized(scopeLock) {
            videoWebView = webView
            videoOwner = webView.id
            videoOrigin = webView.url?.let(::webOrigin)
        }
        webView.webViewClient = UsbVideoWebViewClient(client, ::interceptVideo) { url ->
            val streams = synchronized(scopeLock) {
                videoOrigin = webOrigin(url)
                invalidateStreams()
            }
            closeVideoStreams(streams)
        }
    }

    private fun webOrigin(url: String): String? {
        val uri = Uri.parse(url)
        if (uri.scheme !in listOf("http", "https") || uri.host == null) return null
        val port = uri.port
        val suffix = if (port == -1 || uri.scheme == "http" && port == 80 || uri.scheme == "https" && port == 443) "" else ":$port"
        return "${uri.scheme}://${uri.host}$suffix"
    }

    private fun invalidateStreams(): List<UsbVideoStream> {
        val streams = videoSources.values.flatMap { it.streams }
        videoSources.clear()
        videoGeneration++
        videoIo.cancelOlderGenerations(videoGeneration)
        return streams
    }

    private fun closeVideoStreams(streams: List<UsbVideoStream>) {
        streams.forEach { stream ->
            videoIo.cleanup {
                try {
                    stream.close()
                } catch (error: Exception) {
                    Log.w("UsbVideo", "Video stream cleanup failed: ${error.javaClass.simpleName}")
                }
            }
        }
    }

    override fun onDestroy() {
        val streams = synchronized(scopeLock) {
            selectedTree = null
            folderPickerPending = false
            videoWebView = null
            videoOwner = null
            videoOrigin = null
            queries.shutdown()
            videoQueries.shutdown()
            invalidateStreams()
        }
        closeVideoStreams(streams)
        videoIo.close()
        val export = synchronized(scopeLock) { pendingExport }
        try {
            if (export != null) {
                try { export.cancellation.cancel() } catch (error: Exception) {
                    Log.w("UsbExport", "Provider cancellation failed: ${error.javaClass.simpleName}")
                }
                try {
                    exports.execute { finishExport(export, error = IllegalStateException("USB plugin is closed")) }
                } catch (_: java.util.concurrent.RejectedExecutionException) {
                    // A queued copy already owns cleanup and will observe the canceled scope.
                }
            }
        } finally {
            exports.shutdown()
        }
        super.onDestroy()
    }

    @Command
    fun hasUsbDrive(invoke: Invoke) {
        try {
            val manager = activity.getSystemService(Context.USB_SERVICE) as? UsbManager
            if (manager == null) {
                invoke.reject("USB service is unavailable")
                return
            }

            // Descriptor enumeration requires neither permission nor an open device.
            val present = manager.deviceList.values.any { device ->
                device.deviceClass == UsbConstants.USB_CLASS_MASS_STORAGE ||
                    (0 until device.interfaceCount).any { index ->
                        device.getInterface(index).interfaceClass == UsbConstants.USB_CLASS_MASS_STORAGE
                    }
            }
            invoke.resolveObject(present)
        } catch (error: Exception) {
            invoke.reject("USB enumeration failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    @Command
    fun selectUsbFolder(invoke: Invoke) {
        var acquired = false
        try {
            val args = invoke.parseArgs(SelectUsbFolderArgs::class.java)
            synchronized(scopeLock) {
                check(!queries.isShutdown) { "USB plugin is closed" }
                // Tauri shares one activity-result callback slot across native pickers.
                check(!folderPickerPending && pendingExport == null) { "Finish the current folder selection or export first" }
                folderPickerPending = true
                acquired = true
            }
            queries.execute {
                try {
                    if (!args.forceSelect) {
                        val current = synchronized(scopeLock) { selectedTree }
                        val uri = current?.tree ?: folderPreferences.getString("tree_uri", null)?.let(Uri::parse)
                        val restored = if (uri == null) null else try {
                            val granted = current != null || activity.contentResolver.persistedUriPermissions.any {
                                it.uri == uri && it.isReadPermission
                            }
                            if (granted) readFolderScope(uri) else null
                        } catch (error: Exception) {
                            Log.w("UsbFolder", "Saved folder is unavailable: ${error.javaClass.simpleName}")
                            null
                        }
                        if (restored != null) {
                            activateFolder(restored)
                            synchronized(scopeLock) { folderPickerPending = false }
                            invoke.resolveObject(restored.tree.toString())
                            return@execute
                        }
                    }
                    activity.runOnUiThread {
                        try {
                            synchronized(scopeLock) { check(!queries.isShutdown) { "USB plugin is closed" } }
                            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
                            }
                            startActivityForResult(invoke, intent, "onFolderSelected")
                        } catch (error: Exception) {
                            synchronized(scopeLock) { folderPickerPending = false }
                            invoke.reject("Folder selection failed: ${error.message ?: error.javaClass.simpleName}")
                        }
                    }
                } catch (error: Exception) {
                    synchronized(scopeLock) { folderPickerPending = false }
                    invoke.reject("Folder selection failed: ${error.message ?: error.javaClass.simpleName}")
                }
            }
        } catch (error: Exception) {
            if (acquired) synchronized(scopeLock) { folderPickerPending = false }
            invoke.reject("Folder selection failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    private fun readFolderScope(uri: Uri): SelectedTree {
        require(uri.scheme == "content" && DocumentsContract.isTreeUri(uri)) {
            "Folder selection did not return a document tree"
        }
        check(activity.checkUriPermission(uri, Process.myPid(), Process.myUid(),
            Intent.FLAG_GRANT_READ_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED) {
            "Selected USB folder read grant is no longer available"
        }
        val root = DocumentsContract.buildDocumentUriUsingTree(uri, DocumentsContract.getTreeDocumentId(uri))
        directoryName(root)
        return SelectedTree(uri, root)
    }

    private fun activateFolder(scope: SelectedTree) {
        val streams = synchronized(scopeLock) {
            check(!queries.isShutdown) { "USB plugin is closed" }
            selectedTree = scope
            invalidateStreams()
        }
        closeVideoStreams(streams)
    }

    @ActivityCallback
    private fun onFolderSelected(invoke: Invoke, result: ActivityResult) {
        if (result.resultCode == Activity.RESULT_CANCELED) {
            synchronized(scopeLock) { folderPickerPending = false }
            invoke.resolve()
            return
        }
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            synchronized(scopeLock) { folderPickerPending = false }
            invoke.reject("Folder selection returned no directory")
            return
        }
        runQuery(invoke, "Folder selection") {
            try {
                val scope = readFolderScope(uri)
                val resolver = activity.contentResolver
                val previous = folderPreferences.getString("tree_uri", null)
                val readFlag = Intent.FLAG_GRANT_READ_URI_PERMISSION
                val persistFlags = readFlag or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                synchronized(scopeLock) {
                    check(!queries.isShutdown) { "USB plugin is closed" }
                    if ((result.data!!.flags and persistFlags) == persistFlags) {
                        try {
                            resolver.takePersistableUriPermission(uri, readFlag)
                        } catch (error: SecurityException) {
                            Log.w("UsbFolder", "Provider did not persist the read grant: ${error.javaClass.simpleName}")
                        }
                    }
                    val persisted = resolver.persistedUriPermissions.any { it.uri == uri && it.isReadPermission }
                    activateFolder(scope)
                    folderPreferences.edit().apply {
                        if (persisted) putString("tree_uri", uri.toString()) else remove("tree_uri")
                    }.apply()
                }
                if (previous != null && previous != uri.toString()) {
                    try {
                        resolver.releasePersistableUriPermission(Uri.parse(previous), readFlag)
                    } catch (error: SecurityException) {
                        Log.w("UsbFolder", "Previous read grant was already unavailable: ${error.javaClass.simpleName}")
                    }
                }
            } finally {
                synchronized(scopeLock) { folderPickerPending = false }
            }
            invoke.resolveObject(uri.toString())
        }
    }

    @Command
    fun listUsbDirectory(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(ListUsbDirectoryArgs::class.java)
            val (scope, directory) = synchronized(scopeLock) {
                val scope = selectedTree ?: error("Select a USB folder first")
                val directory = if (args.directory == scope.tree.toString()) {
                    scope.root
                } else {
                    require(args.directory in scope.allowedDirectories) {
                        "Directory is outside the selected USB tree or has not been listed"
                    }
                    Uri.parse(args.directory)
                }
                Pair(scope, directory)
            }
            runQuery(invoke, "Directory listing") {
                synchronized(scopeLock) {
                    check(selectedTree === scope) { "Selected USB folder has changed" }
                }
                val name = directoryName(directory)
                val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(
                    scope.tree, DocumentsContract.getDocumentId(directory)
                )
                val projection = arrayOf(
                    Document.COLUMN_DOCUMENT_ID,
                    Document.COLUMN_DISPLAY_NAME,
                    Document.COLUMN_MIME_TYPE,
                    Document.COLUMN_SIZE,
                    Document.COLUMN_LAST_MODIFIED
                )
                val entries = mutableListOf<JSObject>()
                val childDirectories = mutableSetOf<String>()
                val childFiles = mutableSetOf<String>()
                val cursor = activity.contentResolver.query(childrenUri, projection, null, null, null)
                    ?: error("Directory provider returned no cursor")
                cursor.use {
                    while (it.moveToNext()) {
                        val id = requiredString(it, Document.COLUMN_DOCUMENT_ID)
                        val childName = requiredString(it, Document.COLUMN_DISPLAY_NAME)
                        val isDirectory = requiredString(it, Document.COLUMN_MIME_TYPE) ==
                            Document.MIME_TYPE_DIR
                        // Document IDs are opaque, not filesystem paths or path prefixes.
                        val path = DocumentsContract.buildDocumentUriUsingTree(scope.tree, id).toString()
                        val size = if (isDirectory) null else nullableLong(it, Document.COLUMN_SIZE)
                            ?.takeIf { value -> value >= 0 }
                        val modifiedAt = nullableLong(it, Document.COLUMN_LAST_MODIFIED)
                        entries.add(JSObject().apply {
                            put("name", childName)
                            put("path", path)
                            put("isDirectory", isDirectory)
                            put("size", size ?: JSONObject.NULL)
                            put("modifiedAt", modifiedAt ?: JSONObject.NULL)
                        })
                        if (isDirectory) childDirectories.add(path) else childFiles.add(path)
                    }
                    requireComplete(it)
                }
                entries.sortWith(
                    compareBy<JSObject> { !it.getBoolean("isDirectory") }
                        .thenBy { it.getString("name") }
                        .thenBy { it.getString("path") }
                )
                val response = JSObject().apply {
                    put("name", name)
                    put("entries", JSArray(entries))
                }
                synchronized(scopeLock) {
                    // Identity, not URI equality: reselecting even the same tree starts a new scope.
                    check(selectedTree === scope) { "Selected USB folder has changed" }
                    scope.allowedDirectories.addAll(childDirectories)
                    scope.allowedFiles.addAll(childFiles)
                    invoke.resolve(response)
                }
            }
        } catch (error: Exception) {
            invoke.reject("Directory listing failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    private data class VideoInfo(val size: Long, val identity: String)

    private fun videoInfo(uri: Uri, descriptor: ParcelFileDescriptor, cancellation: CancellationSignal? = null): VideoInfo {
        val stat = Os.fstat(descriptor.fileDescriptor)
        require(OsConstants.S_ISREG(stat.st_mode)) { "Video provider must supply a regular, seekable descriptor" }
        val size = descriptor.statSize
        require(size > 0 && size == stat.st_size && size <= 9_007_199_254_740_991L) {
            "Video descriptor size is unknown, empty, inconsistent, or unsupported"
        }
        val cursor = activity.contentResolver.query(uri, arrayOf(
            Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED
        ), null, null, null, cancellation) ?: error("Video provider returned no cursor")
        val identity = cursor.use {
            check(it.moveToFirst()) { "Video no longer exists or is unavailable" }
            val documentId = requiredString(it, Document.COLUMN_DOCUMENT_ID)
            check(documentId == DocumentsContract.getDocumentId(uri)) { "Video document changed" }
            val name = requiredString(it, Document.COLUMN_DISPLAY_NAME)
            val mime = requiredString(it, Document.COLUMN_MIME_TYPE)
            require(mime != Document.MIME_TYPE_DIR) { "Selected document is not a file" }
            require(name.endsWith(".mp4", ignoreCase = true)) { "USB video must have an MP4 extension" }
            val providerSize = nullableLong(it, Document.COLUMN_SIZE)?.takeIf { value -> value >= 0 }
            check(providerSize == null || providerSize == size) { "Video provider size is inconsistent" }
            val modified = nullableLong(it, Document.COLUMN_LAST_MODIFIED)
            requireComplete(it)
            // Proxy descriptor inodes vary per open. Unversioned, same-metadata edits are undetectable.
            JSArray(listOf(uri.toString(), documentId, size, name, mime,
                providerSize ?: JSONObject.NULL, modified ?: JSONObject.NULL)).toString()
        }
        return VideoInfo(size, identity)
    }

    private fun checkVideoInfo(args: ReadUsbFileArgs, info: VideoInfo) {
        check(info.size == args.expectedSize && info.identity == args.expectedIdentity) {
            "USB video has changed; reopen the source"
        }
    }

    @Command
    fun createUsbVideoSource(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(CreateUsbVideoArgs::class.java)
            val (scope, generation) = synchronized(scopeLock) {
                check(args.owner == videoOwner && args.origin == videoOrigin) { "Video webview origin changed" }
                check(videoSources.size < 16) { "At most 16 USB video sources may be active" }
                val scope = selectedTree ?: error("Select a USB folder first")
                checkReadScope(scope)
                require(args.path in scope.allowedFiles) { "Video is outside the selected USB tree" }
                scope to videoGeneration
            }
            val uri = Uri.parse(args.path)
            val cancellation = CancellationSignal()
            val opened = AtomicReference<ParcelFileDescriptor.AutoCloseInputStream?>()
            videoIo.submit(generation, scope, cancel = {
                try { cancellation.cancel() } finally { opened.get()?.close() }
            }) {
                synchronized(scopeLock) {
                    checkReadScope(scope)
                    check(generation == videoGeneration) { "Video document changed" }
                }
                cancellation.throwIfCanceled()
                val descriptor = activity.contentResolver.openFileDescriptor(uri, "r", cancellation)
                    ?: error("Video provider returned no file descriptor")
                ParcelFileDescriptor.AutoCloseInputStream(descriptor).use { input ->
                    opened.set(input)
                    cancellation.throwIfCanceled()
                    val info = videoInfo(uri, descriptor, cancellation)
                    UsbVideoRange.parse(null, info.size)
                    input.channel.position(info.size - 1)
                    check(input.read() != -1) { "Video descriptor is not readable at its reported size" }
                    input.channel.position(0)
                    check(input.read() != -1) { "Video descriptor is not readable" }
                    check(videoInfo(uri, descriptor, cancellation) == info) { "USB video changed during inspection" }
                    info
                }
            }.whenComplete { info, error ->
                if (error != null) {
                    invoke.reject("Opening USB video failed: ${error.message ?: error.javaClass.simpleName}")
                } else try {
                    synchronized(scopeLock) {
                        checkReadScope(scope)
                        check(generation == videoGeneration) { "Video document changed" }
                        check(args.owner == videoOwner && args.origin == videoOrigin) { "Video webview origin changed" }
                        check(videoSources.size < 16) { "At most 16 USB video sources may be active" }
                        val id = UUID.randomUUID().toString()
                        videoSources[id] = VideoSource(scope, uri, info, args.owner, args.origin, generation)
                        invoke.resolve(JSObject().apply {
                            put("id", id)
                            put("size", info.size)
                        })
                    }
                } catch (failure: Exception) {
                    invoke.reject("Opening USB video failed: ${failure.message ?: failure.javaClass.simpleName}")
                }
            }
        } catch (error: Exception) {
            invoke.reject("Opening USB video failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    @Command
    fun releaseUsbVideoSource(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(ReleaseUsbVideoArgs::class.java)
            val streams = synchronized(scopeLock) {
                val source = videoSources[args.id]
                require(source == null || source.owner == args.owner) { "Video belongs to another webview" }
                if (source != null) videoIo.cancelOwner(source)
                videoSources.remove(args.id)?.streams?.toList().orEmpty()
            }
            closeVideoStreams(streams)
            invoke.resolve()
        } catch (error: Exception) {
            invoke.reject("Releasing USB video failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    private fun checkVideoSource(id: String, source: VideoSource) {
        synchronized(scopeLock) {
            checkReadScope(source.scope)
            check(videoSources[id] === source) { "Video source was released" }
            check(source.owner == videoOwner && source.origin == videoOrigin) { "Video webview origin changed" }
        }
    }

    private fun emptyVideoResponse(status: Int, reason: String, headers: Map<String, String> = emptyMap()): WebResourceResponse {
        val stream = object : InputStream() {
            override fun read(): Int = -1
            override fun skip(count: Long): Long = count.coerceAtLeast(0)
        }
        return WebResourceResponse("text/plain", "UTF-8", status, reason,
            mapOf("Cache-Control" to "no-store", "Content-Length" to "0") + headers, stream)
    }

    private fun interceptVideo(view: WebView, request: WebResourceRequest): WebResourceResponse? {
        val url = request.url
        if (url.host != "usb-video.localhost") return null
        if (url.scheme !in listOf("http", "https") || url.port != -1 || url.userInfo != null ||
            url.query != null || url.fragment != null || request.isForMainFrame) {
            return emptyVideoResponse(403, "Forbidden")
        }
        val id = url.encodedPath?.removePrefix("/") ?: return emptyVideoResponse(400, "Bad Request")
        if (!Regex("[a-zA-Z0-9-]{1,64}").matches(id)) return emptyVideoResponse(400, "Bad Request")
        val source = synchronized(scopeLock) {
            if (view !== videoWebView) null else videoSources[id]
        } ?: return emptyVideoResponse(404, "Not Found")
        val requestHeaders = request.requestHeaders.entries.associate { it.key.lowercase() to it.value }
        if (requestHeaders["origin"]?.let { it != source.origin } == true) return emptyVideoResponse(403, "Forbidden")
        val headers = mutableMapOf(
            "Cache-Control" to "no-store", "Accept-Ranges" to "bytes",
            "Access-Control-Allow-Origin" to source.origin, "Vary" to "Origin",
            "Access-Control-Expose-Headers" to "Content-Range, Content-Length, Accept-Ranges"
        )
        try {
            checkVideoSource(id, source)
            if (request.method == "OPTIONS") {
                if (requestHeaders["origin"] != source.origin ||
                    requestHeaders["access-control-request-method"] !in listOf("GET", "HEAD") ||
                    requestHeaders["access-control-request-headers"]?.split(',')?.any { !it.trim().equals("range", true) } == true) {
                    return emptyVideoResponse(403, "Forbidden")
                }
                return emptyVideoResponse(204, "No Content", headers + mapOf(
                    "Access-Control-Allow-Methods" to "GET, HEAD", "Access-Control-Allow-Headers" to "Range"))
            }
            if (request.method !in listOf("GET", "HEAD")) {
                return emptyVideoResponse(405, "Method Not Allowed", headers + ("Allow" to "GET, HEAD, OPTIONS"))
            }
            val head = request.method == "HEAD"
            val rangeHeader = requestHeaders["range"]
            if (head && rangeHeader != null) return emptyVideoResponse(400, "Range Is Not Supported For HEAD", headers)
            val range = try {
                UsbVideoRange.parse(rangeHeader, source.info.size)
            } catch (error: IllegalArgumentException) {
                return emptyVideoResponse(416, "Range Not Satisfiable", headers + ("Content-Range" to "bytes */${source.info.size}"))
            }
            val cancellation = CancellationSignal()
            val opened = AtomicReference<ParcelFileDescriptor.AutoCloseInputStream?>()
            return videoIo.submit<WebResourceResponse>(source.generation, source, cancel = {
                try { cancellation.cancel() } finally { opened.get()?.close() }
            }, discard = { it.data?.close() }) {
                checkVideoSource(id, source)
                cancellation.throwIfCanceled()
                if (!streamSlots.tryAcquire()) return@submit emptyVideoResponse(503, "Service Unavailable", headers)
                var input: ParcelFileDescriptor.AutoCloseInputStream? = null
                var stream: UsbVideoStream? = null
                try {
                    val descriptor = activity.contentResolver.openFileDescriptor(source.uri, "r", cancellation)
                        ?: error("Video provider returned no file descriptor")
                    input = ParcelFileDescriptor.AutoCloseInputStream(descriptor)
                    opened.set(input)
                    cancellation.throwIfCanceled()
                    check(videoInfo(source.uri, descriptor, cancellation) == source.info) { "USB video changed; reopen the source" }
                    input.channel.position(0)
                    stream = UsbVideoStream(input, source.info.size, if (head) 0 else range.end + 1,
                        { checkVideoSource(id, source) }, { closed ->
                            synchronized(scopeLock) { source.streams.remove(closed) }
                            streamSlots.release()
                        })
                    synchronized(scopeLock) {
                        checkVideoSource(id, source)
                        source.streams.add(stream)
                    }
                    val responseHeaders = if (rangeHeader == null) headers else headers +
                        ("Content-Range" to "bytes ${range.start}-${range.end}/${source.info.size}")
                    WebResourceResponse("video/mp4", null, if (rangeHeader == null) 200 else 206,
                        if (rangeHeader == null) "OK" else "Partial Content", responseHeaders, stream)
                } catch (error: Exception) {
                    if (stream != null) stream.close() else {
                        try { input?.close() } finally { streamSlots.release() }
                    }
                    throw error
                }
            }.get()
        } catch (error: Exception) {
            if (error.cause is TimeoutException) return emptyVideoResponse(504, "Video Read Timed Out", headers)
            Log.w("UsbVideo", "Video stream could not be opened: ${error.javaClass.simpleName}")
            return emptyVideoResponse(409, "Video Unavailable", headers)
        }
    }

    @Command
    fun statUsbVideo(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(StatUsbVideoArgs::class.java)
            val (scope, uri) = synchronized(scopeLock) {
                val scope = selectedTree ?: error("Select a USB folder first")
                checkReadScope(scope)
                require(args.path in scope.allowedFiles) {
                    "File is outside the selected USB tree or has not been listed"
                }
                Pair(scope, Uri.parse(args.path))
            }
            runQuery(invoke, "Video inspection", video = true) {
                synchronized(scopeLock) { checkReadScope(scope) }
                val descriptor = activity.contentResolver.openFileDescriptor(uri, "r")
                    ?: error("Video provider returned no file descriptor")
                val info = ParcelFileDescriptor.AutoCloseInputStream(descriptor).use { input ->
                    val before = videoInfo(uri, descriptor)
                    val channel = input.channel
                    channel.position(before.size - 1)
                    check(channel.position() == before.size - 1) { "Video provider does not support seeking" }
                    check(channel.read(ByteBuffer.allocate(1)) == 1) { "Video descriptor is not readable at its reported size" }
                    channel.position(0)
                    check(channel.position() == 0L) { "Video provider does not support seeking" }
                    check(channel.read(ByteBuffer.allocate(1)) == 1) { "Video descriptor is not readable" }
                    check(videoInfo(uri, descriptor) == before) { "USB video changed during inspection" }
                    before
                }
                synchronized(scopeLock) {
                    checkReadScope(scope)
                    invoke.resolve(JSObject().apply {
                        put("size", info.size)
                        put("scope", scope.id)
                        put("identity", info.identity)
                    })
                }
            }
        } catch (error: Exception) {
            invoke.reject("Video inspection failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    @Command
    fun readUsbFile(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(ReadUsbFileArgs::class.java)
            require(args.length in 1..1_048_576) {
                "Read length must be between 1 and 1048576 bytes"
            }
            require(args.offset >= 0 && args.offset <= Long.MAX_VALUE - args.length.toLong()) {
                "Read range exceeds the supported file offset range"
            }
            val video = args.expectedScope != null
            if (video) {
                require(args.expectedSize != null && args.expectedIdentity != null) {
                    "Video reads require the expected file identity"
                }
            }
            val (scope, uri) = synchronized(scopeLock) {
                val scope = selectedTree ?: error("Select a USB folder first")
                if (video) {
                    // Rust selection completion can lag behind the native picker callback.
                    check(scope.id == args.expectedScope) { "Selected USB folder has changed" }
                    checkReadScope(scope)
                }
                // Never turn a frontend URI/document ID into a new file grant.
                require(args.path in scope.allowedFiles) {
                    "File is outside the selected USB tree or has not been listed"
                }
                Pair(scope, Uri.parse(args.path))
            }
            runQuery(invoke, "File read", video = video) {
                synchronized(scopeLock) {
                    checkReadScope(scope)
                    if (video) check(scope.id == args.expectedScope) { "Selected USB folder has changed" }
                }
                val resolver = activity.contentResolver
                val cursor = resolver.query(uri, arrayOf(Document.COLUMN_MIME_TYPE), null, null, null)
                    ?: error("File provider returned no cursor")
                cursor.use {
                    check(it.moveToFirst()) { "File no longer exists or is unavailable" }
                    require(requiredString(it, Document.COLUMN_MIME_TYPE) != Document.MIME_TYPE_DIR) {
                        "Selected document is not a file"
                    }
                    requireComplete(it)
                }
                val descriptor = resolver.openFileDescriptor(uri, "r")
                    ?: error("File provider returned no file descriptor")
                // AutoCloseInputStream is a FileInputStream that owns and closes the PFD.
                val bytes = ParcelFileDescriptor.AutoCloseInputStream(descriptor).use { input ->
                    if (video) checkVideoInfo(args, videoInfo(uri, descriptor))
                    val channel = input.channel
                    try {
                        channel.position(args.offset)
                        check(channel.position() == args.offset) {
                            "File did not seek to the requested offset"
                        }
                    } catch (error: Exception) {
                        throw IllegalStateException(
                            "File provider does not support seeking to the requested offset: " +
                                (error.message ?: error.javaClass.simpleName), error
                        )
                    }
                    val buffer = ByteBuffer.allocate(args.length)
                    while (buffer.hasRemaining()) {
                        val count = channel.read(buffer)
                        if (count == -1) break
                        check(count > 0) { "File provider made no read progress" }
                    }
                    if (video) {
                        check(buffer.position() == args.length) { "USB video was truncated" }
                        checkVideoInfo(args, videoInfo(uri, descriptor))
                    }
                    // Jackson serializes ByteArray as base64; IntArray preserves unsigned JSON bytes.
                    IntArray(buffer.position()) { index -> buffer.get(index).toInt() and 0xff }
                }
                synchronized(scopeLock) {
                    checkReadScope(scope)
                    if (video) check(scope.id == args.expectedScope) { "Selected USB folder has changed" }
                    invoke.resolveObject(bytes)
                }
            }
        } catch (error: Exception) {
            invoke.reject("File read failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    @Command
    fun exportUsbVideo(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(StatUsbVideoArgs::class.java)
            val request = synchronized(scopeLock) {
                check(!exports.isShutdown) { "USB plugin is closed" }
                check(!folderPickerPending) { "Finish selecting the USB folder first" }
                check(pendingExport == null) { "An original video export is already in progress" }
                val scope = selectedTree ?: error("Select a USB folder first")
                checkReadScope(scope)
                require(args.path in scope.allowedFiles) { "File is outside the selected USB tree or has not been listed" }
                ExportRequest(invoke, scope, Uri.parse(args.path)).also { pendingExport = it }
            }
            runExport(request) {
                checkExportScope(request)
                val descriptor = activity.contentResolver.openFileDescriptor(request.uri, "r", request.cancellation)
                    ?: error("Video provider returned no file descriptor")
                request.descriptor = descriptor
                request.input = ParcelFileDescriptor.AutoCloseInputStream(descriptor)
                request.info = videoInfo(request.uri, descriptor, request.cancellation)
                request.identity = exportIdentity(descriptor)
                val cursor = activity.contentResolver.query(request.uri, arrayOf(Document.COLUMN_DISPLAY_NAME),
                    null, null, null, request.cancellation) ?: error("Video provider returned no filename")
                val name = cursor.use {
                    check(it.moveToFirst()) { "Video no longer exists" }
                    val name = requiredString(it, Document.COLUMN_DISPLAY_NAME)
                    requireComplete(it)
                    require(name.endsWith(".mp4", true) && '/' !in name && '\u0000' !in name) { "Invalid MP4 filename" }
                    name
                }
                checkExportSource(request)
                activity.runOnUiThread {
                    try {
                        checkExportScope(request)
                        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                            addCategory(Intent.CATEGORY_OPENABLE)
                            type = "video/mp4"
                            putExtra(Intent.EXTRA_TITLE, name)
                            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                        }
                        synchronized(scopeLock) { request.pickerPending = true }
                        startActivityForResult(invoke, intent, "onExportSelected")
                    } catch (error: Exception) {
                        runExport(request) { throw error }
                    }
                }
            }
        } catch (error: Exception) {
            invoke.reject("Original video export failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    @ActivityCallback
    private fun onExportSelected(invoke: Invoke, result: ActivityResult) {
        val request = synchronized(scopeLock) {
            pendingExport?.takeIf { it.invoke.id == invoke.id && it.pickerPending && !it.finished }
                ?.also { it.pickerPending = false }
        } ?: return
        runExport(request) {
            if (result.resultCode == Activity.RESULT_CANCELED) {
                finishExport(request, saved = false)
            } else {
                val data = result.data
                val destination = data?.data
                check(result.resultCode == Activity.RESULT_OK && destination != null) { "Export picker returned no document" }
                require(data.flags and Intent.FLAG_GRANT_WRITE_URI_PERMISSION != 0 && activity.checkUriPermission(
                    destination, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                ) == PackageManager.PERMISSION_GRANTED) { "Export destination has no writable grant" }
                copyExport(request, destination)
                finishExport(request, saved = true)
            }
        }
    }

    private fun checkExportScope(request: ExportRequest) {
        request.cancellation.throwIfCanceled()
        synchronized(scopeLock) {
            check(pendingExport === request && !request.finished) { "Export is no longer active" }
            checkReadScope(request.scope)
            check(request.uri.toString() in request.scope.allowedFiles) { "Video read authorization changed" }
        }
    }

    private fun exportIdentity(descriptor: ParcelFileDescriptor): List<Long> {
        val stat = Os.fstat(descriptor.fileDescriptor)
        return listOf(stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime, stat.st_ctime)
    }

    private fun checkExportSource(request: ExportRequest) {
        checkExportScope(request)
        val descriptor = checkNotNull(request.descriptor)
        check(exportIdentity(descriptor) == request.identity &&
            videoInfo(request.uri, descriptor, request.cancellation) == request.info) { "Original video changed during export" }
        // Validate the current provider document as well as the retained read-only descriptor.
        activity.contentResolver.openFileDescriptor(request.uri, "r", request.cancellation).use { current ->
            check(current != null && videoInfo(request.uri, current, request.cancellation) == request.info &&
                exportIdentity(current) == request.identity) {
                "Original video changed or the provider cannot supply a stable file identity"
            }
        }
    }

    private fun checkExportDestination(request: ExportRequest, destination: Uri) {
        require(destination.scheme == "content" && DocumentsContract.isDocumentUri(activity, destination)) {
            "Export picker must return a document URI"
        }
        if (destination.authority == request.scope.tree.authority) {
            val id = DocumentsContract.getDocumentId(destination)
            require(id != DocumentsContract.getDocumentId(request.uri) &&
                id != DocumentsContract.getDocumentId(request.scope.root)) {
                "Cannot export onto the original recording or its root directory"
            }
        }
    }

    private fun copyExport(request: ExportRequest, destination: Uri) {
        checkExportSource(request)
        checkExportDestination(request, destination)
        val resolver = activity.contentResolver
        var createdIdentity: List<Long>? = null
        try {
            // "rw" does not truncate. Never use "w"/"rwt" before inspecting identity.
            val descriptor = resolver.openFileDescriptor(destination, "rw", request.cancellation)
                ?: error("Export provider returned no writable descriptor")
            ParcelFileDescriptor.AutoCloseOutputStream(descriptor).use { output ->
                val target = Os.fstat(descriptor.fileDescriptor)
                val source = Os.fstat(checkNotNull(request.descriptor).fileDescriptor)
                require(target.st_dev != source.st_dev || target.st_ino != source.st_ino) {
                    "Cannot export onto the original recording"
                }
                require(OsConstants.S_ISREG(target.st_mode) && target.st_size == 0L && descriptor.statSize == 0L) {
                    "Choose a new empty destination; existing files are never overwritten"
                }
                checkExportDestination(request, destination)
                createdIdentity = listOf(target.st_dev, target.st_ino)
                checkExportSource(request)
                val input = checkNotNull(request.input)
                input.channel.position(0)
                output.channel.position(0)
                val size = checkNotNull(request.info).size
                var remaining = size
                val buffer = ByteArray(256 * 1024)
                while (remaining > 0) {
                    checkExportScope(request)
                    check(exportIdentity(checkNotNull(request.descriptor)) == request.identity) { "Original video changed during export" }
                    checkExportDestination(request, destination)
                    val count = input.read(buffer, 0, minOf(remaining, buffer.size.toLong()).toInt())
                    check(count > 0) { "Original video ended before its reported size" }
                    checkExportScope(request)
                    output.write(buffer, 0, count)
                    remaining -= count
                }
                check(input.read() == -1) { "Original video grew during export" }
                output.flush()
                Os.fsync(descriptor.fileDescriptor)
                descriptor.checkError()
                check(Os.fstat(descriptor.fileDescriptor).st_size == size && descriptor.statSize == size) {
                    "Exported video size does not match the original"
                }
                checkExportSource(request)
                checkExportDestination(request, destination)
                checkExportScope(request)
            }
            checkExportScope(request)
        } catch (error: Exception) {
            if (createdIdentity != null) {
                try {
                    // Delete only the verified output, never a source URI or a replacement.
                    resolver.openFileDescriptor(destination, "r").use { current ->
                        check(current != null && exportIdentity(current).take(2) == createdIdentity) {
                            "Destination identity changed; partial export was not removed"
                        }
                        checkExportDestination(request, destination)
                        check(DocumentsContract.deleteDocument(resolver, destination)) { "Provider did not remove the partial export" }
                    }
                } catch (cleanup: Exception) {
                    throw IllegalStateException("${error.message}; partial export cleanup failed: ${cleanup.message}", error)
                }
            }
            throw error
        }
    }

    private fun runExport(request: ExportRequest, operation: () -> Unit) {
        try {
            exports.execute {
                try { operation() } catch (error: Exception) { finishExport(request, error = error) }
            }
        } catch (error: Exception) {
            finishExport(request, error = error)
        }
    }

    private fun finishExport(request: ExportRequest, saved: Boolean = false, error: Exception? = null) {
        synchronized(scopeLock) {
            if (request.finished) return
            request.finished = true
        }
        var failure = error
        try {
            if (request.input != null) request.input?.close() else request.descriptor?.close()
        } catch (close: Exception) {
            failure = IllegalStateException("${error?.message ?: "Cannot close original video"}: ${close.message}", close)
        } finally {
            synchronized(scopeLock) {
                if (failure == null && saved) {
                    try { checkReadScope(request.scope) } catch (stale: Exception) { failure = stale }
                }
                if (pendingExport === request) pendingExport = null
            }
        }
        val finalError = failure
        if (finalError == null) request.invoke.resolveObject(saved)
        else request.invoke.reject("Original video export failed: ${finalError.message ?: finalError.javaClass.simpleName}")
    }

    // Called under scopeLock before I/O and again before publishing any bytes.
    private fun checkReadScope(scope: SelectedTree) {
        check(selectedTree === scope) { "Selected USB folder has changed" }
        check(activity.checkUriPermission(
            scope.tree, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION
        ) == PackageManager.PERMISSION_GRANTED) {
            "Selected USB folder read grant is no longer available; select it again"
        }
    }

    private fun directoryName(uri: Uri): String {
        val projection = arrayOf(Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
        val cursor = activity.contentResolver.query(uri, projection, null, null, null)
            ?: error("Directory provider returned no cursor")
        return cursor.use {
            check(it.moveToFirst()) { "Directory no longer exists or is unavailable" }
            require(requiredString(it, Document.COLUMN_MIME_TYPE) == Document.MIME_TYPE_DIR) {
                "Selected document is not a directory"
            }
            requireComplete(it)
            requiredString(it, Document.COLUMN_DISPLAY_NAME)
        }
    }

    private fun requiredString(cursor: Cursor, column: String): String {
        val index = cursor.getColumnIndexOrThrow(column)
        check(!cursor.isNull(index)) { "Directory provider omitted $column" }
        return cursor.getString(index)
    }

    private fun nullableLong(cursor: Cursor, column: String): Long? {
        val index = cursor.getColumnIndex(column)
        return if (index < 0 || cursor.isNull(index)) null else cursor.getLong(index)
    }

    private fun requireComplete(cursor: Cursor) {
        val extras = cursor.extras
        val error = extras.getString(DocumentsContract.EXTRA_ERROR)
        check(error == null) { "Directory provider failed: $error" }
        check(!extras.getBoolean(DocumentsContract.EXTRA_LOADING, false)) {
            "Directory provider is still loading; retry the listing"
        }
    }

    private fun runQuery(invoke: Invoke, operation: String, video: Boolean = false, query: () -> Unit) {
        try {
            val executor = if (video) videoQueries else queries
            executor.execute {
                try {
                    query()
                } catch (error: Exception) {
                    invoke.reject("$operation failed: ${error.message ?: error.javaClass.simpleName}")
                }
            }
        } catch (error: Exception) {
            invoke.reject("$operation failed: ${error.message ?: error.javaClass.simpleName}")
        }
    }
}
