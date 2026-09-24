use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::http::{self, header, Method, StatusCode};
use tauri::Manager;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsbDirectory {
    name: String,
    entries: Vec<UsbDirectoryEntry>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct UsbDirectoryEntry {
    name: String,
    path: String,
    is_directory: bool,
    size: Option<u64>,
    modified_at: Option<i64>,
}

#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct SelectedUsbRoot(Mutex<Option<Arc<macos::SelectedScope>>>);

#[cfg(target_os = "macos")]
impl SelectedUsbRoot {
    fn snapshot(&self) -> Result<Arc<macos::SelectedScope>, String> {
        self.0
            .lock()
            .map_err(|_| "USB scope lock is poisoned")?
            .clone()
            .ok_or_else(|| "Select a USB folder first".into())
    }

    fn validate(&self, scope: &Arc<macos::SelectedScope>) -> Result<(), String> {
        let selected = self.0.lock().map_err(|_| "USB scope lock is poisoned")?;
        if selected
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, scope))
        {
            Ok(())
        } else {
            Err("Selected USB folder has changed".into())
        }
    }
}

#[cfg(target_os = "android")]
struct UsbPlugin<R: tauri::Runtime>(tauri::plugin::PluginHandle<R>);

#[cfg(target_os = "android")]
pub fn init<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("usb")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.tauri.temate", "UsbPlugin")?;
            app.manage(UsbPlugin(handle));
            Ok(())
        })
        .build()
}

/// Detect presence only; never open a device, request access, or mount media.
#[tauri::command]
pub async fn has_usb_drive_cmd<R: tauri::Runtime>(
    _app: tauri::AppHandle<R>,
) -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        let plugin = _app
            .try_state::<UsbPlugin<R>>()
            .ok_or_else(|| "USB plugin is not initialized".to_string())?;
        plugin
            .inner()
            .0
            .run_mobile_plugin_async("hasUsbDrive", serde_json::json!({}))
            .await
            .map_err(|error| format!("USB enumeration failed: {error}"))
    }

    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(macos::has_usb_drive)
            .await
            .map_err(|error| format!("USB detection task failed: {error}"))?
    }

    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        Err("USB mass-storage detection is unsupported on this platform".to_string())
    }
}

#[tauri::command]
pub async fn select_usb_folder_cmd<R: tauri::Runtime>(
    _app: tauri::AppHandle<R>,
    force_select: bool,
) -> Result<Option<String>, String> {
    #[cfg(not(target_os = "android"))]
    let _ = force_select;
    #[cfg(target_os = "android")]
    {
        let plugin = _app
            .try_state::<UsbPlugin<R>>()
            .ok_or_else(|| "USB plugin is not initialized".to_string())?;
        let selection: Option<String> = plugin
            .inner()
            .0
            .run_mobile_plugin_async(
                "selectUsbFolder",
                serde_json::json!({ "forceSelect": force_select }),
            )
            .await
            .map_err(|error| format!("Folder selection failed: {error}"))?;
        if selection.is_some() {
            invalidate_video_sources(&_app)?;
        }
        Ok(selection)
    }

    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let Some(path) = macos::select_usb_folder()? else {
                // Cancellation must not revoke the previous selection.
                return Ok(None);
            };
            let root = Arc::new(macos::SelectedScope::open(std::path::Path::new(&path))?);
            let path = macos::path_string(&root.path)?;
            let state = _app
                .try_state::<SelectedUsbRoot>()
                .ok_or_else(|| "USB scope is not initialized".to_string())?;
            let previous = {
                let mut selected = state
                    .inner()
                    .0
                    .lock()
                    .map_err(|_| "USB scope lock is poisoned")?;
                invalidate_video_sources(&_app)?;
                // A fresh Arc is the selection generation, including same-root reselections.
                selected.replace(root)
            };
            drop(previous);
            Ok(Some(path))
        })
        .await
        .map_err(|error| format!("Folder selection task failed: {error}"))?
    }

    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        Err("USB folder selection is unsupported on this platform".to_string())
    }
}

/// Enumerate metadata for one directory in the latest native picker selection.
#[tauri::command]
pub async fn list_usb_directory_cmd<R: tauri::Runtime>(
    _app: tauri::AppHandle<R>,
    directory: String,
) -> Result<UsbDirectory, String> {
    #[cfg(target_os = "android")]
    {
        let plugin = _app
            .try_state::<UsbPlugin<R>>()
            .ok_or_else(|| "USB plugin is not initialized".to_string())?;
        plugin
            .inner()
            .0
            .run_mobile_plugin_async(
                "listUsbDirectory",
                serde_json::json!({ "directory": directory }),
            )
            .await
            .map_err(|error| format!("Directory listing failed: {error}"))
    }

    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let state = _app
                .try_state::<SelectedUsbRoot>()
                .ok_or_else(|| "USB scope is not initialized".to_string())?;
            let scope = state.snapshot()?;
            let listing = macos::list_directory(&scope, std::path::Path::new(&directory))?;
            state.validate(&scope)?;
            Ok(listing)
        })
        .await
        .map_err(|error| format!("Directory listing task failed: {error}"))?
    }

    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        let _ = directory;
        Err("USB directory listing is unsupported on this platform".to_string())
    }
}

const MAX_USB_READ_LENGTH: u32 = 1_048_576;

fn validate_read_range(offset: u64, length: u32) -> Result<(), String> {
    if !(1..=MAX_USB_READ_LENGTH).contains(&length) {
        return Err(format!(
            "Read length must be between 1 and {MAX_USB_READ_LENGTH} bytes"
        ));
    }
    // Both native file APIs use signed 64-bit positions, including the end position.
    offset
        .checked_add(u64::from(length))
        .filter(|end| *end <= i64::MAX as u64)
        .ok_or_else(|| "Read range exceeds the supported file offset range".to_string())?;
    Ok(())
}

/// Read a bounded metadata range from a file in the latest native picker selection.
#[tauri::command]
pub async fn read_usb_file_cmd<R: tauri::Runtime>(
    _app: tauri::AppHandle<R>,
    path: String,
    offset: u64,
    length: u32,
) -> Result<Vec<u8>, String> {
    validate_read_range(offset, length)?;

    #[cfg(target_os = "android")]
    {
        let plugin = _app
            .try_state::<UsbPlugin<R>>()
            .ok_or_else(|| "USB plugin is not initialized".to_string())?;
        plugin
            .inner()
            .0
            .run_mobile_plugin_async(
                "readUsbFile",
                serde_json::json!({ "path": path, "offset": offset, "length": length }),
            )
            .await
            .map_err(|error| format!("File read failed: {error}"))
    }

    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let state = _app
                .try_state::<SelectedUsbRoot>()
                .ok_or_else(|| "USB scope is not initialized".to_string())?;
            let scope = state.snapshot()?;
            let bytes = macos::read_file(&scope, std::path::Path::new(&path), offset, length)?;
            state.validate(&scope)?;
            Ok(bytes)
        })
        .await
        .map_err(|error| format!("File read task failed: {error}"))?
    }

    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        let _ = path;
        Err("USB file reading is unsupported on this platform".to_string())
    }
}

// The slot covers both the picker and the copy, including cancellation/error cleanup.
#[cfg(target_os = "macos")]
static EXPORT_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "macos")]
struct ExportSlot;

#[cfg(target_os = "macos")]
impl ExportSlot {
    fn acquire() -> Result<Self, String> {
        EXPORT_ACTIVE
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .map_err(|_| "An original video export is already in progress".to_string())?;
        Ok(Self)
    }
}

#[cfg(target_os = "macos")]
impl Drop for ExportSlot {
    fn drop(&mut self) {
        EXPORT_ACTIVE.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// Save one original recording. Only the native system picker can choose a destination.
#[tauri::command]
pub async fn export_usb_video_cmd<R: tauri::Runtime>(
    _app: tauri::AppHandle<R>,
    path: String,
) -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        let plugin = _app
            .try_state::<UsbPlugin<R>>()
            .ok_or_else(|| "USB plugin is not initialized".to_string())?;
        plugin
            .inner()
            .0
            .run_mobile_plugin_async("exportUsbVideo", serde_json::json!({ "path": path }))
            .await
            .map_err(|error| format!("Original video export failed: {error}"))
    }

    #[cfg(target_os = "macos")]
    {
        let slot = ExportSlot::acquire()?;
        let scope = _app
            .try_state::<SelectedUsbRoot>()
            .ok_or("USB scope is not initialized")?
            .snapshot()?;
        tauri::async_runtime::spawn_blocking(move || {
            let _slot = slot;
            let state = _app
                .try_state::<SelectedUsbRoot>()
                .ok_or("USB scope is not initialized")?;
            macos::export_video(
                &scope,
                std::path::Path::new(&path),
                || state.validate(&scope),
                macos::select_export_file,
            )
        })
        .await
        .map_err(|error| format!("Original video export task failed: {error}"))?
    }

    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        let _ = path;
        Err("Original video export is unsupported on this platform".into())
    }
}

#[cfg(any(test, not(target_os = "android")))]
const MAX_VIDEO_SOURCES: usize = 16;
const VIDEO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

pub struct VideoSources {
    registry: Mutex<VideoRegistry>,
    requests: Arc<tokio::sync::Semaphore>,
}

impl Default for VideoSources {
    fn default() -> Self {
        Self {
            registry: Mutex::new(VideoRegistry::default()),
            requests: Arc::new(tokio::sync::Semaphore::new(8)),
        }
    }
}

#[derive(Default)]
struct VideoRegistry {
    generation: u64,
    #[cfg(any(test, not(target_os = "android")))]
    counter: u64,
    sources: HashMap<String, VideoSource>,
}

impl VideoRegistry {
    fn invalidate(&mut self) -> Result<(), String> {
        self.sources.clear();
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("USB generation exhausted")?;
        Ok(())
    }

    #[cfg(any(test, not(target_os = "android")))]
    fn insert(&mut self, source: VideoSource) -> Result<String, String> {
        if source.generation != self.generation {
            return Err("Selected USB folder changed while opening video".into());
        }
        if self.sources.len() >= MAX_VIDEO_SOURCES {
            return Err(
                "At most 16 USB video sources may be active; release unused sources first".into(),
            );
        }
        self.counter = self
            .counter
            .checked_add(1)
            .ok_or("USB source IDs exhausted")?;
        let id = format!("v-{}-{}", self.generation, self.counter);
        self.sources.insert(id.clone(), source);
        Ok(id)
    }

    #[cfg(any(test, not(target_os = "android")))]
    fn release(&mut self, owner: &str, id: &str) -> Result<(), String> {
        if self
            .sources
            .get(id)
            .is_some_and(|source| source.owner != owner)
        {
            return Err("USB video source belongs to another webview".into());
        }
        self.sources.remove(id);
        Ok(())
    }
}

type OriginReader = Arc<dyn Fn() -> Result<String, String> + Send + Sync>;

#[derive(Clone)]
struct VideoSource {
    owner: String,
    origin: String,
    origin_reader: OriginReader,
    generation: u64,
    path: String,
    metadata: VideoMetadata,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(target_os = "android", derive(serde::Deserialize))]
struct VideoMetadata {
    size: u64,
    #[cfg(target_os = "android")]
    scope: String,
    #[cfg(target_os = "android")]
    identity: String,
    #[cfg(target_os = "macos")]
    identity: macos::VideoIdentity,
}

#[derive(serde::Serialize)]
#[cfg_attr(target_os = "android", derive(serde::Deserialize))]
pub struct UsbVideoSource {
    id: String,
    size: u64,
}

#[cfg(any(target_os = "android", target_os = "macos"))]
fn invalidate_video_sources<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<(), String> {
    app.try_state::<VideoSources>()
        .ok_or("USB video state is not initialized")?
        .registry
        .lock()
        .map_err(|_| "USB video lock is poisoned")?
        .invalidate()
}

fn video_origin(url: &tauri::Url) -> Result<String, String> {
    if !matches!(url.scheme(), "http" | "https" | "tauri") || url.host_str().is_none() {
        return Err("Unsupported webview origin".into());
    }
    let mut origin = url.clone();
    origin.set_path("");
    origin.set_query(None);
    origin.set_fragment(None);
    origin
        .set_username("")
        .map_err(|_| "Invalid webview origin")?;
    origin
        .set_password(None)
        .map_err(|_| "Invalid webview origin")?;
    // URL::origin treats Tauri's macOS custom scheme as opaque.
    Ok(origin.as_str().trim_end_matches('/').to_owned())
}

async fn owner_origin(reader: OriginReader) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || reader())
        .await
        .map_err(|_| "Cannot inspect video webview")?
}

fn validate_video_size(size: u64) -> Result<(), String> {
    if size == 0 || size > 9_007_199_254_740_991 {
        return Err(
            "Video size must be known, nonzero, and representable as a JavaScript integer".into(),
        );
    }
    Ok(())
}

async fn stat_video<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    path: String,
) -> Result<VideoMetadata, String> {
    #[cfg(target_os = "android")]
    {
        let plugin = app
            .try_state::<UsbPlugin<R>>()
            .ok_or("USB plugin is not initialized")?;
        let metadata: VideoMetadata = plugin
            .inner()
            .0
            .run_mobile_plugin_async("statUsbVideo", serde_json::json!({ "path": path }))
            .await
            .map_err(|error| format!("Cannot open USB video: {error}"))?;
        validate_video_size(metadata.size)?;
        Ok(metadata)
    }
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let state = app
                .try_state::<SelectedUsbRoot>()
                .ok_or("USB scope is not initialized")?;
            let scope = state.snapshot()?;
            let metadata = macos::stat_video(&scope, std::path::Path::new(&path))?;
            state.validate(&scope)?;
            Ok(metadata)
        })
        .await
        .map_err(|_| "USB video stat task failed")?
    }
    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        let _ = (app, path);
        Err("USB video playback is unsupported on this platform".into())
    }
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn create_usb_video_source_cmd<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    path: String,
) -> Result<UsbVideoSource, String> {
    let owner = webview.label().to_owned();
    let origin = video_origin(&webview.url().map_err(|error| error.to_string())?)?;
    app.try_state::<UsbPlugin<R>>()
        .ok_or("USB plugin is not initialized")?
        .inner()
        .0
        .run_mobile_plugin_async(
            "createUsbVideoSource",
            serde_json::json!({ "path": path, "owner": owner, "origin": origin }),
        )
        .await
        .map_err(|error| format!("Cannot open USB video: {error}"))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn create_usb_video_source_cmd<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    path: String,
) -> Result<UsbVideoSource, String> {
    let state = app
        .try_state::<VideoSources>()
        .ok_or("USB video state is not initialized")?;
    let generation = {
        let registry = state
            .registry
            .lock()
            .map_err(|_| "USB video lock is poisoned")?;
        if registry.sources.len() >= MAX_VIDEO_SOURCES {
            return Err(
                "At most 16 USB video sources may be active; release unused sources first".into(),
            );
        }
        registry.generation
    };
    let permit = state
        .requests
        .clone()
        .try_acquire_owned()
        .map_err(|_| "USB video transport is busy")?;
    let owner = webview.label().to_owned();
    let origin_reader: OriginReader =
        Arc::new(move || video_origin(&webview.url().map_err(|error| error.to_string())?));
    let task_app = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        let _permit = permit;
        let origin = owner_origin(origin_reader.clone()).await?;
        let metadata = stat_video(task_app, path.clone()).await?;
        if owner_origin(origin_reader.clone()).await? != origin {
            return Err("Video webview navigated while opening the source".into());
        }
        Ok::<_, String>(VideoSource {
            owner,
            origin,
            origin_reader,
            generation,
            path,
            metadata,
        })
    });
    let source = tokio::time::timeout(VIDEO_TIMEOUT, task)
        .await
        .map_err(|_| "Opening USB video timed out")?
        .map_err(|_| "Opening USB video failed")??;
    let size = source.metadata.size;
    let id = state
        .registry
        .lock()
        .map_err(|_| "USB video lock is poisoned")?
        .insert(source)?;
    Ok(UsbVideoSource { id, size })
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn release_usb_video_source_cmd<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    id: String,
) -> Result<(), String> {
    app.try_state::<UsbPlugin<R>>()
        .ok_or("USB plugin is not initialized")?
        .inner()
        .0
        .run_mobile_plugin_async(
            "releaseUsbVideoSource",
            serde_json::json!({ "id": id, "owner": webview.label() }),
        )
        .await
        .map_err(|error| format!("Cannot release USB video: {error}"))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub fn release_usb_video_source_cmd<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    id: String,
) -> Result<(), String> {
    let state = app
        .try_state::<VideoSources>()
        .ok_or("USB video state is not initialized")?;
    let mut registry = state
        .registry
        .lock()
        .map_err(|_| "USB video lock is poisoned")?;
    registry.release(webview.label(), &id)
}

fn current_video<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    owner: &str,
    id: &str,
) -> Result<VideoSource, ()> {
    let state = app.try_state::<VideoSources>().ok_or(())?;
    let registry = state.registry.lock().map_err(|_| ())?;
    registry
        .sources
        .get(id)
        .filter(|source| source.owner == owner && source.generation == registry.generation)
        .cloned()
        .ok_or(())
}

#[derive(Debug, PartialEq, Eq)]
enum VideoRangeError {
    Invalid,
    Unsatisfiable,
}

fn video_range(value: &str, size: u64) -> Result<(u64, u32), VideoRangeError> {
    use VideoRangeError::{Invalid, Unsatisfiable};
    let value = value.trim().strip_prefix("bytes=").ok_or(Invalid)?;
    if value.contains(',') {
        return Err(Invalid);
    }
    let (start, end) = value.split_once('-').ok_or(Invalid)?;
    let number = |s: &str| -> Result<u64, VideoRangeError> {
        if s.is_empty() || !s.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Invalid);
        }
        s.parse().map_err(|_| Invalid)
    };
    if size == 0 {
        return Err(Unsatisfiable);
    }
    let (start, end) = if start.is_empty() {
        let suffix = number(end)?;
        if suffix == 0 {
            return Err(Unsatisfiable);
        }
        (size.saturating_sub(suffix), size - 1)
    } else {
        let start = number(start)?;
        let end = if end.is_empty() {
            size - 1
        } else {
            number(end)?.min(size - 1)
        };
        if start >= size || end < start {
            return Err(Unsatisfiable);
        }
        (start, end)
    };
    let length = end
        .checked_sub(start)
        .and_then(|n| n.checked_add(1))
        .ok_or(Invalid)?;
    Ok((start, length.min(u64::from(MAX_USB_READ_LENGTH)) as u32))
}

fn video_response(status: StatusCode, message: &'static str) -> http::Response<Vec<u8>> {
    let mut response = http::Response::new(message.as_bytes().to_vec());
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        http::HeaderValue::from_static("text/plain"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        http::HeaderValue::from_static("no-store"),
    );
    response
}

fn video_cors(response: &mut http::Response<Vec<u8>>, origin: &str) {
    if let Ok(value) = http::HeaderValue::from_str(origin) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        response
            .headers_mut()
            .insert(header::VARY, http::HeaderValue::from_static("Origin"));
        response.headers_mut().insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            http::HeaderValue::from_static("Content-Range, Content-Length, Accept-Ranges"),
        );
    }
}

async fn read_video<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: String,
    source: VideoSource,
    range: Option<(u64, u32)>,
) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "android")]
    {
        current_video(&app, &source.owner, &id).map_err(|_| "Video source was released")?;
        if let Some((offset, length)) = range {
            let plugin = app
                .try_state::<UsbPlugin<R>>()
                .ok_or("USB plugin is not initialized")?;
            plugin
                .inner()
                .0
                .run_mobile_plugin_async(
                    "readUsbFile",
                    serde_json::json!({
                        "path": source.path, "offset": offset, "length": length,
                        "expectedScope": source.metadata.scope,
                        "expectedSize": source.metadata.size,
                        "expectedIdentity": source.metadata.identity
                    }),
                )
                .await
                .map_err(|error| format!("USB video read failed: {error}"))
        } else {
            if stat_video(app, source.path).await? != source.metadata {
                return Err("USB video changed".into());
            }
            Ok(Vec::new())
        }
    }
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let state = app
                .try_state::<SelectedUsbRoot>()
                .ok_or("USB scope is not initialized")?;
            let scope = state.snapshot()?;
            current_video(&app, &source.owner, &id).map_err(|_| "Video source was released")?;
            let bytes = macos::read_video(
                &scope,
                std::path::Path::new(&source.path),
                &source.metadata,
                range,
            )?;
            state.validate(&scope)?;
            current_video(&app, &source.owner, &id).map_err(|_| "Video source was released")?;
            Ok(bytes)
        })
        .await
        .map_err(|_| "USB video read task failed")?
    }
    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        let _ = (app, id, source, range);
        Err("USB video playback is unsupported on this platform".into())
    }
}

async fn serve_video_inner<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    owner: String,
    request: http::Request<Vec<u8>>,
) -> http::Response<Vec<u8>> {
    let Some(id) = request.uri().path().strip_prefix('/') else {
        return video_response(StatusCode::BAD_REQUEST, "Invalid video source");
    };
    if id.is_empty()
        || id.len() > 64
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || request.uri().query().is_some()
    {
        return video_response(StatusCode::BAD_REQUEST, "Invalid video source");
    }
    let Ok(source) = current_video(&app, &owner, id) else {
        return video_response(StatusCode::NOT_FOUND, "Video source is unavailable");
    };
    let Ok(origin) = owner_origin(source.origin_reader.clone()).await else {
        return video_response(StatusCode::FORBIDDEN, "Video origin is unavailable");
    };
    if origin != source.origin
        || request.headers().get_all(header::ORIGIN).iter().count() > 1
        || request
            .headers()
            .get(header::ORIGIN)
            .is_some_and(|value| value.to_str().ok() != Some(origin.as_str()))
    {
        return video_response(StatusCode::FORBIDDEN, "Video origin is not allowed");
    }
    let origin_reader = source.origin_reader.clone();
    let mut response = serve_video_authorized(&app, &owner, id, &request, source).await;
    if response.status().is_success() {
        if owner_origin(origin_reader).await.as_deref() != Ok(origin.as_str()) {
            return video_response(StatusCode::FORBIDDEN, "Video webview origin changed");
        }
        if current_video(&app, &owner, id).is_err() {
            response = video_response(StatusCode::GONE, "Video source was released");
        }
    }
    video_cors(&mut response, &origin);
    response
}

async fn serve_video_authorized<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    owner: &str,
    id: &str,
    request: &http::Request<Vec<u8>>,
    source: VideoSource,
) -> http::Response<Vec<u8>> {
    let method = request.method();
    if method == Method::OPTIONS {
        let allowed = request.headers().get(header::ORIGIN).is_some()
            && request
                .headers()
                .get(header::ACCESS_CONTROL_REQUEST_METHOD)
                .is_some_and(|v| v == "GET" || v == "HEAD")
            && request
                .headers()
                .get_all(header::ACCESS_CONTROL_REQUEST_HEADERS)
                .iter()
                .all(|v| {
                    v.to_str()
                        .is_ok_and(|s| s.split(',').all(|h| h.trim().eq_ignore_ascii_case("range")))
                });
        if !allowed {
            return video_response(StatusCode::FORBIDDEN, "Unsupported video preflight");
        }
        let mut response = video_response(StatusCode::NO_CONTENT, "");
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            http::HeaderValue::from_static("GET, HEAD"),
        );
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            http::HeaderValue::from_static("Range"),
        );
        return response;
    }
    if method != Method::GET && method != Method::HEAD {
        let mut response = video_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "Only GET and HEAD are supported",
        );
        response.headers_mut().insert(
            header::ALLOW,
            http::HeaderValue::from_static("GET, HEAD, OPTIONS"),
        );
        return response;
    }
    let size = source.metadata.size;
    let mut partial = false;
    let range = if method == Method::HEAD {
        None
    } else {
        if request.headers().get_all(header::RANGE).iter().count() > 1 {
            return video_response(StatusCode::BAD_REQUEST, "Multiple ranges are unsupported");
        }
        if let Some(range) = request.headers().get(header::RANGE) {
            partial = true;
            match range
                .to_str()
                .map_err(|_| VideoRangeError::Invalid)
                .and_then(|value| video_range(value, size))
            {
                Ok(range) => Some(range),
                Err(VideoRangeError::Invalid) => {
                    return video_response(
                        StatusCode::BAD_REQUEST,
                        "Invalid or multiple video ranges",
                    )
                }
                Err(VideoRangeError::Unsatisfiable) => {
                    let mut response = video_response(
                        StatusCode::RANGE_NOT_SATISFIABLE,
                        "Video range is unsatisfiable",
                    );
                    if let Ok(value) = http::HeaderValue::from_str(&format!("bytes */{size}")) {
                        response.headers_mut().insert(header::CONTENT_RANGE, value);
                    }
                    return response;
                }
            }
        } else if size <= u64::from(MAX_USB_READ_LENGTH) {
            Some((0, size as u32))
        } else {
            return video_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "A Range header is required for videos larger than 1 MiB",
            );
        }
    };
    if current_video(app, owner, id).is_err() {
        return video_response(StatusCode::GONE, "Video source was released");
    }
    let Ok(bytes) = read_video(app.clone(), id.to_owned(), source, range).await else {
        return video_response(
            StatusCode::CONFLICT,
            "Video is unavailable or changed; reopen the source",
        );
    };
    if current_video(app, owner, id).is_err() {
        return video_response(StatusCode::GONE, "Video source was released");
    }
    if range.is_some_and(|(_, length)| bytes.len() != length as usize) {
        return video_response(
            StatusCode::CONFLICT,
            "Video changed or was truncated; reopen the source",
        );
    }
    let mut builder = http::Response::builder()
        .status(if partial {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(
            header::CONTENT_LENGTH,
            range.map_or(size, |(_, length)| u64::from(length)),
        )
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-store");
    if partial {
        if let Some((start, length)) = range {
            let Some(end) = start
                .checked_add(u64::from(length))
                .and_then(|n| n.checked_sub(1))
            else {
                return video_response(StatusCode::INTERNAL_SERVER_ERROR, "Invalid video range");
            };
            builder = builder.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"));
        }
    }
    builder.body(bytes).unwrap_or_else(|_| {
        video_response(StatusCode::INTERNAL_SERVER_ERROR, "Video response failed")
    })
}

pub async fn serve_video<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    owner: String,
    request: http::Request<Vec<u8>>,
) -> http::Response<Vec<u8>> {
    let head = request.method() == Method::HEAD;
    let Some(state) = app.try_state::<VideoSources>() else {
        return video_response(
            StatusCode::SERVICE_UNAVAILABLE,
            if head {
                ""
            } else {
                "Video transport is unavailable"
            },
        );
    };
    let Ok(permit) = state.requests.clone().try_acquire_owned() else {
        return video_response(
            StatusCode::SERVICE_UNAVAILABLE,
            if head { "" } else { "Video transport is busy" },
        );
    };
    // A timed-out native read keeps its slot until it finishes, bounding stuck I/O too.
    let task = tauri::async_runtime::spawn(async move {
        let _permit = permit;
        serve_video_inner(app, owner, request).await
    });
    let mut response = match tokio::time::timeout(VIDEO_TIMEOUT, task).await {
        Ok(Ok(response)) => response,
        Ok(Err(_)) => video_response(StatusCode::INTERNAL_SERVER_ERROR, "Video request failed"),
        Err(_) => video_response(StatusCode::GATEWAY_TIMEOUT, "Video request timed out"),
    };
    if head {
        response.body_mut().clear();
    }
    response
}

#[cfg(test)]
mod video_tests {
    use super::*;

    fn source(generation: u64) -> VideoSource {
        VideoSource {
            owner: "main".into(),
            origin: "tauri://localhost".into(),
            origin_reader: Arc::new(|| Ok("tauri://localhost".into())),
            generation,
            path: "test.MP4".into(),
            metadata: VideoMetadata {
                size: 10,
                #[cfg(target_os = "macos")]
                identity: Default::default(),
                #[cfg(target_os = "android")]
                scope: "test-scope".into(),
                #[cfg(target_os = "android")]
                identity: "test-file".into(),
            },
        }
    }

    #[test]
    fn ranges_support_closed_open_and_suffix_and_cap_the_actual_body() {
        for (value, expected) in [
            ("bytes=0-0", (0, 1)),
            ("bytes=4-7", (4, 4)),
            ("bytes=8-", (8, 2)),
            ("bytes=8-100", (8, 2)),
            ("bytes=-3", (7, 3)),
            ("bytes=-99", (0, 10)),
        ] {
            assert_eq!(video_range(value, 10), Ok(expected));
        }
        let large = u64::from(MAX_USB_READ_LENGTH) * 3;
        assert_eq!(video_range("bytes=0-", large), Ok((0, MAX_USB_READ_LENGTH)));
        assert_eq!(
            video_range("bytes=2-99999999", large),
            Ok((2, MAX_USB_READ_LENGTH))
        );
        assert_eq!(
            video_range("bytes=-2097152", large),
            Ok((1048576, MAX_USB_READ_LENGTH))
        );
        assert_eq!(
            video_range("bytes=18446744073709551614-", u64::MAX),
            Ok((u64::MAX - 1, 1))
        );
    }

    #[test]
    fn ranges_reject_multiple_malformed_overflow_and_unsatisfiable_requests() {
        for value in [
            "bytes=0-1,3-4",
            "bytes=",
            "bytes=-",
            "bytes=+1-3",
            "bytes=1--2",
            "items=0-1",
            "bytes=0-18446744073709551616",
            "bytes=18446744073709551616-",
        ] {
            assert_eq!(
                video_range(value, 10),
                Err(VideoRangeError::Invalid),
                "{value}"
            );
        }
        for value in ["bytes=10-", "bytes=12-30", "bytes=4-2", "bytes=-0"] {
            assert_eq!(
                video_range(value, 10),
                Err(VideoRangeError::Unsatisfiable),
                "{value}"
            );
        }
        assert_eq!(
            video_range("bytes=0-", 0),
            Err(VideoRangeError::Unsatisfiable)
        );
    }

    #[test]
    fn sources_are_bounded_owned_releasable_and_invalidated_even_for_same_root() {
        let mut registry = VideoRegistry::default();
        let stale = source(registry.generation);
        let first = registry.insert(stale.clone()).unwrap();
        assert!(first
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        assert!(registry.release("other", &first).is_err());
        for _ in 1..MAX_VIDEO_SOURCES {
            registry.insert(stale.clone()).unwrap();
        }
        assert!(registry.insert(stale.clone()).is_err());
        assert!(registry.sources.contains_key(&first));
        registry.release("main", &first).unwrap();
        registry.release("main", &first).unwrap();
        registry.insert(stale.clone()).unwrap();
        registry.invalidate().unwrap();
        assert!(registry.sources.is_empty());
        assert!(registry.insert(stale).is_err());
        let next = registry.insert(source(registry.generation)).unwrap();
        assert_ne!(first, next);
        registry.invalidate().unwrap();
        assert!(registry.sources.is_empty());
        assert_eq!(registry.generation, 2);
    }

    #[test]
    fn origins_cover_development_and_both_production_scheme_forms() {
        for (url, origin) in [
            ("http://localhost:1420/player?x=1", "http://localhost:1420"),
            ("http://[::1]:1420/", "http://[::1]:1420"),
            ("https://tauri.localhost/", "https://tauri.localhost"),
            ("http://tauri.localhost/", "http://tauri.localhost"),
            ("tauri://localhost/index.html", "tauri://localhost"),
        ] {
            assert_eq!(
                video_origin(&tauri::Url::parse(url).unwrap()).unwrap(),
                origin
            );
        }
        assert!(video_origin(&tauri::Url::parse("data:text/html,test").unwrap()).is_err());
        assert!(validate_video_size(0).is_err());
        assert!(validate_video_size(u64::MAX).is_err());
        assert!(validate_video_size(1).is_ok());
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{validate_read_range, UsbDirectory, UsbDirectoryEntry};
    use serde::{de::DeserializeOwned, Deserialize};
    use std::ffi::{c_char, c_int, c_void, CStr, CString, OsStr, OsString};
    use std::fs;
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt, fs::OpenOptionsExt};
    use std::path::{Component, Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{SystemTime, UNIX_EPOCH};

    const O_NONBLOCK: c_int = 0x4;
    const O_NOFOLLOW: c_int = 0x100;
    const O_DIRECTORY: c_int = 0x100000;
    const O_CLOEXEC: c_int = 0x1000000;

    #[repr(C)]
    struct Dirent {
        inode: u64,
        seekoff: u64,
        reclen: u16,
        namlen: u16,
        kind: u8,
        name: [c_char; 1024],
    }

    extern "C" {
        fn openat(fd: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
        fn unlinkat(fd: c_int, path: *const c_char, flags: c_int) -> c_int;
        fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
        #[cfg_attr(target_arch = "x86_64", link_name = "fdopendir$INODE64")]
        fn fdopendir(fd: c_int) -> *mut c_void;
        #[cfg_attr(target_arch = "x86_64", link_name = "readdir$INODE64")]
        fn readdir(directory: *mut c_void) -> *mut Dirent;
        fn closedir(directory: *mut c_void) -> c_int;
        fn __error() -> *mut c_int;
    }

    pub(super) struct SelectedScope {
        pub(super) path: PathBuf,
        directory: fs::File,
    }

    fn same_file(a: &fs::File, b: &fs::File) -> Result<bool, String> {
        let a = a.metadata().map_err(|e| e.to_string())?;
        let b = b.metadata().map_err(|e| e.to_string())?;
        Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
    }

    fn open_at(parent: &fs::File, name: &OsStr, directory: bool) -> Result<fs::File, String> {
        let name = CString::new(name.as_bytes()).map_err(|_| "Invalid USB path")?;
        let flags = O_NONBLOCK | O_NOFOLLOW | O_CLOEXEC | if directory { O_DIRECTORY } else { 0 };
        // Each name is a single component; the descriptor owns every successful openat result.
        let fd = unsafe { openat(parent.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(format!(
                "Cannot open USB path: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(unsafe { fs::File::from_raw_fd(fd) })
    }

    fn walk(parent: &fs::File, relative: &Path, directory: bool) -> Result<fs::File, String> {
        let mut file = open_at(parent, OsStr::new("."), true)?;
        let mut parts = relative.components().peekable();
        while let Some(part) = parts.next() {
            let Component::Normal(name) = part else {
                return Err("USB path must not contain traversal components".into());
            };
            file = open_at(&file, name, directory || parts.peek().is_some())?;
        }
        Ok(file)
    }

    fn open_absolute_directory(path: &Path) -> Result<fs::File, String> {
        let relative = path
            .strip_prefix("/")
            .map_err(|_| "USB path must be absolute")?;
        let filesystem = fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK)
            .open("/")
            .map_err(|e| e.to_string())?;
        walk(&filesystem, relative, true)
    }

    fn check_descriptor_path(file: &fs::File, path: &Path) -> Result<(), String> {
        let mut buffer = [0 as c_char; 1024];
        // Darwin F_GETPATH validates the actual vnode, not a separately resolved pathname.
        if unsafe { fcntl(file.as_raw_fd(), 50, buffer.as_mut_ptr()) } < 0 {
            return Err(format!(
                "Cannot inspect USB descriptor path: {}",
                std::io::Error::last_os_error()
            ));
        }
        let actual = unsafe { CStr::from_ptr(buffer.as_ptr()) };
        if Path::new(OsStr::from_bytes(actual.to_bytes())) != path {
            return Err("USB path changed while opening it".into());
        }
        Ok(())
    }

    impl SelectedScope {
        pub(super) fn open(path: &Path) -> Result<Self, String> {
            let path = canonical_directory(path)?;
            let directory = open_absolute_directory(&path)?;
            check_descriptor_path(&directory, &path)?;
            Ok(Self { path, directory })
        }

        fn check_root(&self) -> Result<(), String> {
            let current = open_absolute_directory(&self.path)?;
            if !same_file(&self.directory, &current)? {
                return Err("Selected USB folder has changed; select it again".into());
            }
            check_descriptor_path(&self.directory, &self.path)
        }

        fn open_path(&self, path: &Path, directory: bool) -> Result<fs::File, String> {
            let relative = path
                .strip_prefix(&self.path)
                .map_err(|_| "Path is outside the selected USB folder")?;
            self.check_root()?;
            let file = walk(&self.directory, relative, directory)?;
            check_descriptor_path(&file, path)?;
            Ok(file)
        }

        fn check_opened(
            &self,
            path: &Path,
            file: &fs::File,
            directory: bool,
        ) -> Result<(), String> {
            let current = self.open_path(path, directory)?;
            if !same_file(file, &current)? {
                return Err("USB path changed during access".into());
            }
            check_descriptor_path(file, path)
        }
    }

    fn directory_names(file: fs::File) -> Result<Vec<OsString>, String> {
        struct Directory(*mut c_void);
        impl Drop for Directory {
            fn drop(&mut self) {
                unsafe {
                    closedir(self.0);
                }
            }
        }
        let raw = unsafe { fdopendir(file.as_raw_fd()) };
        if raw.is_null() {
            return Err(format!(
                "Cannot list USB directory: {}",
                std::io::Error::last_os_error()
            ));
        }
        let _ = file.into_raw_fd(); // Ownership passed to closedir.
        let directory = Directory(raw);
        let mut names = Vec::new();
        loop {
            // readdir's result is copied before the next call, on this thread only.
            let entry = unsafe {
                *__error() = 0;
                readdir(directory.0)
            };
            if entry.is_null() {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() != Some(0) {
                    return Err(format!("Cannot read USB directory: {error}"));
                }
                return Ok(names);
            }
            if !matches!(unsafe { (*entry).kind }, 0 | 4 | 8) {
                continue;
            }
            let name =
                unsafe { CStr::from_ptr(std::ptr::addr_of!((*entry).name).cast()) }.to_bytes();
            if name != b"." && name != b".." {
                names.push(OsStr::from_bytes(name).to_owned());
            }
        }
    }

    fn canonical_directory(path: &Path) -> Result<PathBuf, String> {
        if !path.is_absolute() {
            return Err("Directory must be an absolute path".to_string());
        }
        let canonical = fs::canonicalize(path)
            .map_err(|error| format!("Cannot resolve directory {}: {error}", path.display()))?;
        let metadata = fs::metadata(&canonical)
            .map_err(|error| format!("Cannot inspect directory {}: {error}", path.display()))?;
        if !metadata.is_dir() {
            return Err(format!("Not a directory: {}", path.display()));
        }
        Ok(canonical)
    }

    pub(super) fn path_string(path: &Path) -> Result<String, String> {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| "Directory contains a path that is not valid UTF-8".to_string())
    }

    fn unix_millis(time: SystemTime) -> Option<i64> {
        match time.duration_since(UNIX_EPOCH) {
            Ok(duration) => i64::try_from(duration.as_millis()).ok(),
            Err(error) => i64::try_from(error.duration().as_millis())
                .ok()?
                .checked_neg(),
        }
    }

    pub(super) fn list_directory(
        root: &SelectedScope,
        directory: &Path,
    ) -> Result<UsbDirectory, String> {
        let opened = root.open_path(directory, true)?;
        let children = directory_names(opened.try_clone().map_err(|e| e.to_string())?)?;
        let mut entries = Vec::new();
        for name in children {
            let child = open_at(&opened, &name, false)?;
            let metadata = child.metadata().map_err(|e| e.to_string())?;
            if !metadata.is_dir() && !metadata.is_file() {
                continue;
            }
            let path = directory.join(&name);
            check_descriptor_path(&child, &path)?;
            entries.push(UsbDirectoryEntry {
                name: path_string(Path::new(&name))?,
                path: path_string(&path)?,
                is_directory: metadata.is_dir(),
                size: metadata.is_file().then_some(metadata.len()),
                modified_at: metadata.modified().ok().and_then(unix_millis),
            });
        }
        root.check_opened(directory, &opened, true)?;
        entries.sort_by(|a, b| {
            b.is_directory
                .cmp(&a.is_directory)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.path.cmp(&b.path))
        });
        Ok(UsbDirectory {
            name: path_string(directory.file_name().map(Path::new).unwrap_or(directory))?,
            entries,
        })
    }

    pub(super) fn read_file(
        root: &SelectedScope,
        path: &Path,
        offset: u64,
        length: u32,
    ) -> Result<Vec<u8>, String> {
        validate_read_range(offset, length)?;
        let mut file = root.open_path(path, false)?;
        if !file
            .metadata()
            .map_err(|error| format!("Cannot inspect opened file: {error}"))?
            .is_file()
        {
            return Err(format!("Not an ordinary file: {}", path.display()));
        }
        let position = file
            .seek(SeekFrom::Start(offset))
            .map_err(|error| format!("Cannot seek file {}: {error}", path.display()))?;
        if position != offset {
            return Err("File did not seek to the requested offset".to_string());
        }
        let mut bytes = vec![0; length as usize];
        let mut read = 0;
        while read < bytes.len() {
            match file.read(&mut bytes[read..]) {
                Ok(0) => break,
                Ok(count) => read += count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return Err(format!("Cannot read file {}: {error}", path.display()));
                }
            }
        }
        bytes.truncate(read);
        root.check_opened(path, &file, false)?;
        Ok(bytes)
    }

    #[cfg(target_os = "macos")]
    #[derive(Clone, PartialEq, Eq, Default)]
    pub(super) struct VideoIdentity {
        root: PathBuf,
        path: PathBuf,
        device: u64,
        inode: u64,
        size: u64,
        modified: (i64, i64),
        changed: (i64, i64),
    }

    #[cfg(target_os = "macos")]
    fn video_identity(
        root: &Path,
        path: &Path,
        metadata: &fs::Metadata,
    ) -> Result<VideoIdentity, String> {
        use std::os::unix::fs::MetadataExt;
        if !metadata.is_file() {
            return Err("Video is not an ordinary file".into());
        }
        super::validate_video_size(metadata.len())?;
        Ok(VideoIdentity {
            root: root.to_owned(),
            path: path.to_owned(),
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }

    #[cfg(target_os = "macos")]
    fn open_video(root: &SelectedScope, path: &Path) -> Result<(fs::File, VideoIdentity), String> {
        if !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("mp4"))
        {
            return Err("USB video must have an MP4 extension".into());
        }
        let file = root.open_path(path, false)?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("Cannot inspect USB video: {error}"))?;
        let identity = video_identity(&root.path, path, &metadata)?;
        check_video(root, path, &file, &identity)?;
        Ok((file, identity))
    }

    #[cfg(target_os = "macos")]
    fn check_video(
        root: &SelectedScope,
        path: &Path,
        file: &fs::File,
        expected: &VideoIdentity,
    ) -> Result<(), String> {
        let current = root.open_path(path, false)?;
        check_descriptor_path(file, path)?;
        let opened = file
            .metadata()
            .map_err(|error| format!("Cannot inspect opened video: {error}"))?;
        let current = current
            .metadata()
            .map_err(|error| format!("Cannot inspect USB video: {error}"))?;
        if video_identity(&root.path, path, &opened)? != *expected
            || video_identity(&root.path, path, &current)? != *expected
        {
            return Err("USB video has changed; reopen the source".into());
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn stat_video(
        root: &SelectedScope,
        path: &Path,
    ) -> Result<super::VideoMetadata, String> {
        let (mut file, identity) = open_video(root, path)?;
        let mut probe = [0; 1];
        file.read_exact(&mut probe)
            .map_err(|error| format!("USB video is not readable: {error}"))?;
        if file
            .seek(SeekFrom::End(0))
            .map_err(|error| format!("USB video is not seekable: {error}"))?
            != identity.size
        {
            return Err("USB video size changed".into());
        }
        check_video(root, path, &file, &identity)?;
        Ok(super::VideoMetadata {
            size: identity.size,
            identity,
        })
    }

    #[cfg(target_os = "macos")]
    pub(super) fn read_video(
        root: &SelectedScope,
        path: &Path,
        expected: &super::VideoMetadata,
        range: Option<(u64, u32)>,
    ) -> Result<Vec<u8>, String> {
        let (mut file, identity) = open_video(root, path)?;
        if identity != expected.identity || identity.size != expected.size {
            return Err("USB video has changed; reopen the source".into());
        }
        let bytes = if let Some((offset, length)) = range {
            validate_read_range(offset, length)?;
            if file
                .seek(SeekFrom::Start(offset))
                .map_err(|error| format!("Cannot seek USB video: {error}"))?
                != offset
            {
                return Err("USB video did not seek to the requested offset".into());
            }
            let mut bytes = vec![0; length as usize];
            file.read_exact(&mut bytes)
                .map_err(|error| format!("Cannot read USB video: {error}"))?;
            bytes
        } else {
            Vec::new()
        };
        check_video(root, path, &file, &identity)?;
        Ok(bytes)
    }

    // Check actual directory ancestry as well as the pathname (including aliases).
    fn check_export_parent(root: &SelectedScope, parent: &fs::File, path: &Path) -> Result<(), String> {
        root.check_root()?;
        check_descriptor_path(parent, path)?;
        if path.starts_with(&root.path) {
            return Err("Choose a destination outside the selected USB folder".into());
        }
        let mut ancestor = parent.try_clone().map_err(|e| e.to_string())?;
        for _ in 0..1024 {
            if same_file(&ancestor, &root.directory)? {
                return Err("Cannot export into the selected USB source tree".into());
            }
            let next = open_at(&ancestor, OsStr::new(".."), true)?;
            if same_file(&ancestor, &next)? {
                return Ok(());
            }
            ancestor = next;
        }
        Err("Cannot verify destination directory ancestry".into())
    }

    pub(super) fn export_video(
        root: &SelectedScope,
        source: &Path,
        validate_scope: impl Fn() -> Result<(), String>,
        picker: impl FnOnce(&str) -> Result<Option<String>, String>,
    ) -> Result<bool, String> {
        validate_scope()?;
        // Keep this read-only descriptor and its identity across the picker and copy.
        let (mut input, identity) = open_video(root, source)?;
        let name = source.file_name().and_then(OsStr::to_str).ok_or("Invalid video filename")?;
        let Some(destination) = picker(name)? else { return Ok(false) };
        validate_scope()?;
        check_video(root, source, &input, &identity)?;
        let destination = Path::new(&destination);
        if !destination.is_absolute() {
            return Err("Export destination must be an absolute path".into());
        }
        let name = destination.file_name().ok_or("Export destination has no filename")?;
        let parent_path = canonical_directory(destination.parent().ok_or("Invalid destination")?)?;
        let parent = open_absolute_directory(&parent_path)?;
        check_export_parent(root, &parent, &parent_path)?;
        let destination = parent_path.join(name);
        let name = CString::new(name.as_bytes()).map_err(|_| "Invalid destination filename")?;
        // Descriptor-relative create_new: O_WRONLY | O_CREAT | O_EXCL, never O_TRUNC.
        // Existing files, hard links and symlinks are rejected before any write.
        let fd = unsafe {
            openat(parent.as_raw_fd(), name.as_ptr(),
                0x1 | 0x200 | 0x800 | O_NOFOLLOW | O_CLOEXEC, 0o600 as c_int)
        };
        if fd < 0 {
            let error = std::io::Error::last_os_error();
            return Err(if error.kind() == std::io::ErrorKind::AlreadyExists {
                "Destination already exists; choose a new filename (existing files are never overwritten)".into()
            } else {
                format!("Cannot create export destination: {error}")
            });
        }
        let mut output = unsafe { fs::File::from_raw_fd(fd) };
        let copied = (|| {
            if same_file(&input, &output)? {
                return Err("Cannot export onto the original recording".into());
            }
            let mut remaining = identity.size;
            let mut buffer = vec![0; 256 * 1024];
            while remaining > 0 {
                validate_scope()?;
                check_video(root, source, &input, &identity)?;
                check_export_parent(root, &parent, &parent_path)?;
                check_descriptor_path(&output, &destination)?;
                let count = remaining.min(buffer.len() as u64) as usize;
                input.read_exact(&mut buffer[..count]).map_err(|e| format!("Cannot read original video: {e}"))?;
                validate_scope()?;
                output.write_all(&buffer[..count]).map_err(|e| format!("Cannot write exported video: {e}"))?;
                remaining -= count as u64;
            }
            if input.read(&mut [0; 1]).map_err(|e| e.to_string())? != 0 {
                return Err("Original video size changed during export".into());
            }
            output.sync_all().map_err(|e| format!("Cannot finish saving exported video: {e}"))?;
            if output.metadata().map_err(|e| e.to_string())?.len() != identity.size {
                return Err("Exported video size does not match the original".into());
            }
            check_video(root, source, &input, &identity)?;
            check_export_parent(root, &parent, &parent_path)?;
            check_descriptor_path(&output, &destination)?;
            validate_scope()?;
            Ok(true)
        })();
        if let Err(error) = copied {
            // Only unlink the file we created, relative to the retained parent descriptor.
            let cleanup = (|| -> Result<(), String> {
                let current = open_at(&parent, OsStr::from_bytes(name.as_bytes()), false)?;
                if !same_file(&output, &current)? || same_file(&input, &current)? {
                    return Err("Destination identity changed; partial file was not removed".into());
                }
                if unsafe { unlinkat(parent.as_raw_fd(), name.as_ptr(), 0) } != 0 {
                    return Err(format!("Cannot remove partial export: {}", std::io::Error::last_os_error()));
                }
                Ok(())
            })();
            return Err(match cleanup {
                Ok(()) => error,
                Err(cleanup) => format!("{error}; {cleanup}"),
            });
        }
        copied
    }

    pub(super) fn select_export_file(name: &str) -> Result<Option<String>, String> {
        let output = Command::new("/usr/bin/osascript")
            .args(["-e", r#"on run argv
    try
        return POSIX path of (choose file name with prompt "保存单路原始 MP4" default name (item 1 of argv))
    on error number -128
        return ""
    end try
end run"#, "--", name])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("Cannot open export picker: {e}"))?;
        if !output.status.success() {
            return Err(format!("Export picker failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        let path = String::from_utf8(output.stdout).map_err(|e| format!("Invalid export path: {e}"))?;
        let path = path.strip_suffix('\n').unwrap_or(&path);
        Ok((!path.is_empty()).then(|| path.to_owned()))
    }

    #[derive(Deserialize)]
    struct DiskList {
        #[serde(rename = "WholeDisks")]
        whole_disks: Vec<String>,
    }

    #[derive(Deserialize)]
    struct DiskInfo {
        #[serde(rename = "BusProtocol")]
        bus_protocol: String,
    }

    // Both diskutil operations return plists. Convert in memory without temporary files.
    fn diskutil_plist<T: DeserializeOwned>(args: &[&str]) -> Result<T, String> {
        let output = Command::new("/usr/sbin/diskutil")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("Failed to run diskutil {args:?}: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "diskutil {args:?} failed ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }

        let mut converter = Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-", "--", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Failed to run plutil: {error}"))?;
        let written = converter
            .stdin
            .take()
            .ok_or_else(|| "plutil stdin is unavailable".to_string())
            .and_then(|mut stdin| {
                stdin
                    .write_all(&output.stdout)
                    .map_err(|error| format!("Failed to send plist to plutil: {error}"))
            });
        // Close stdin and reap the child even if writing failed.
        let converted = converter
            .wait_with_output()
            .map_err(|error| format!("Failed to wait for plutil: {error}"))?;
        if !converted.status.success() {
            return Err(format!(
                "plutil failed ({}): {}{}",
                converted.status,
                String::from_utf8_lossy(&converted.stderr).trim(),
                String::from_utf8_lossy(&converted.stdout).trim()
            ));
        }
        written?;
        serde_json::from_slice(&converted.stdout)
            .map_err(|error| format!("Invalid diskutil {args:?} data: {error}"))
    }

    pub(super) fn has_usb_drive() -> Result<bool, String> {
        let disks = diskutil_plist(&["list", "-plist", "external", "physical"])?;
        has_usb_disk(disks, |disk| diskutil_plist(&["info", "-plist", disk]))
    }

    pub(super) fn select_usb_folder() -> Result<Option<String>, String> {
        let output = Command::new("/usr/bin/osascript")
            .args([
                "-e",
                r#"try
    return POSIX path of (choose folder with prompt "选择U盘文件夹")
on error number -128
    return ""
end try"#,
            ])
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("Failed to open folder picker: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "Folder selection failed ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let path = String::from_utf8(output.stdout)
            .map_err(|error| format!("Invalid folder path: {error}"))?;
        let path = path.strip_suffix('\n').unwrap_or(&path);
        Ok((!path.is_empty()).then(|| path.to_owned()))
    }

    fn has_usb_disk(
        disks: DiskList,
        mut info: impl FnMut(&str) -> Result<DiskInfo, String>,
    ) -> Result<bool, String> {
        for disk in disks.whole_disks {
            if info(&disk)?.bus_protocol == "USB" {
                return Ok(true);
            }
        }
        Ok(false)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::atomic::{AtomicU64, Ordering};

        struct Fixture(PathBuf);

        impl Fixture {
            fn new() -> Self {
                static NEXT: AtomicU64 = AtomicU64::new(0);
                loop {
                    // Keep paths short enough for macOS Unix-domain socket fixtures.
                    let path = std::env::temp_dir().join(format!(
                        "tu-{:x}-{:x}",
                        std::process::id(),
                        NEXT.fetch_add(1, Ordering::Relaxed),
                    ));
                    match fs::create_dir(&path) {
                        Ok(()) => return Self(fs::canonicalize(path).unwrap()),
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                        Err(error) => panic!("Cannot create temporary fixture: {error}"),
                    }
                }
            }

            fn root(&self) -> PathBuf {
                let root = self.0.join("TeslaCam");
                fs::create_dir(&root).unwrap();
                root
            }
        }

        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        #[cfg(target_os = "macos")]
        #[test]
        fn video_sources_validate_extension_size_and_reject_changed_files() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let path = root.join("clip.MP4");
            fs::write(&path, b"video-bytes").unwrap();
            let metadata = stat_video(&scope, &path).unwrap();
            assert_eq!(metadata.size, 11);
            assert_eq!(
                read_video(&scope, &path, &metadata, Some((6, 5))).unwrap(),
                b"bytes"
            );
            assert!(read_video(&scope, &path, &metadata, None)
                .unwrap()
                .is_empty());
            let replacement = root.join("replacement.mp4");
            fs::write(&replacement, b"other-bytes").unwrap();
            fs::rename(&replacement, &path).unwrap();
            assert!(read_video(&scope, &path, &metadata, Some((0, 5))).is_err());
            let metadata = stat_video(&scope, &path).unwrap();
            fs::write(&path, b"short").unwrap();
            assert!(read_video(&scope, &path, &metadata, Some((0, 5))).is_err());
            fs::write(&path, b"").unwrap();
            assert!(stat_video(&scope, &path).is_err());
            let non_video = root.join("event.json");
            fs::write(&non_video, b"{}").unwrap();
            assert!(stat_video(&scope, &non_video).is_err());
            let outside = fixture.0.join("outside.mp4");
            fs::write(&outside, b"private").unwrap();
            assert!(stat_video(&scope, &outside).is_err());
            assert!(stat_video(&scope, &root).is_err());
        }

        #[test]
        fn export_copies_original_bytes_and_uses_the_source_basename() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let source = root.join("camera 'quoted'\nfront.MP4");
            let destination = fixture.0.join("saved.mp4");
            let bytes: Vec<u8> = (0..800_003).map(|i| (i % 251) as u8).collect();
            fs::write(&source, &bytes).unwrap();
            let before = stat_video(&scope, &source).unwrap().identity;
            assert!(export_video(&scope, &source, || Ok(()), |name| {
                assert_eq!(name, "camera 'quoted'\nfront.MP4");
                Ok(Some(path_string(&destination).unwrap()))
            }).unwrap());
            assert_eq!(fs::read(&destination).unwrap(), bytes);
            assert_eq!(fs::read(&source).unwrap(), bytes);
            assert!(stat_video(&scope, &source).unwrap().identity == before);
        }

        #[test]
        fn export_never_clobbers_existing_files_aliases_or_the_source_tree() {
            use std::os::unix::fs::symlink;
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let source = root.join("front.mp4");
            fs::write(&source, b"original").unwrap();
            let existing = fixture.0.join("existing.mp4");
            fs::write(&existing, b"keep me").unwrap();
            let hard_link = fixture.0.join("hard-link.mp4");
            fs::hard_link(&source, &hard_link).unwrap();
            let symlink_file = fixture.0.join("symlink.mp4");
            symlink(&source, &symlink_file).unwrap();
            let tree_alias = fixture.0.join("tree-alias");
            symlink(&root, &tree_alias).unwrap();
            for destination in [source.clone(), root.join("new.mp4"), existing.clone(),
                hard_link.clone(), symlink_file, tree_alias.join("new.mp4")] {
                assert!(export_video(&scope, &source, || Ok(()), |_| {
                    Ok(Some(path_string(&destination).unwrap()))
                }).is_err());
            }
            assert_eq!(fs::read(&source).unwrap(), b"original");
            assert_eq!(fs::read(&hard_link).unwrap(), b"original");
            assert_eq!(fs::read(&existing).unwrap(), b"keep me");
            assert!(!root.join("new.mp4").exists());
        }

        #[test]
        fn export_cancel_stale_scope_and_replaced_source_do_not_create_output() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = std::sync::Arc::new(SelectedScope::open(&root).unwrap());
            let state = super::super::SelectedUsbRoot::default();
            *state.0.lock().unwrap() = Some(scope.clone());
            let source = root.join("front.mp4");
            let destination = fixture.0.join("saved.mp4");
            fs::write(&source, b"original").unwrap();
            assert!(!export_video(&scope, &source, || state.validate(&scope), |_| Ok(None)).unwrap());
            assert!(export_video(&scope, &source, || state.validate(&scope), |_| {
                *state.0.lock().unwrap() = Some(std::sync::Arc::new(SelectedScope::open(&root).unwrap()));
                Ok(Some(path_string(&destination).unwrap()))
            }).is_err());
            assert!(export_video(&scope, &source, || Ok(()), |_| {
                fs::rename(&source, root.join("old.mp4")).unwrap();
                fs::write(&source, b"replaced").unwrap();
                Ok(Some(path_string(&destination).unwrap()))
            }).is_err());
            assert!(!destination.exists());
            assert_eq!(fs::read(root.join("old.mp4")).unwrap(), b"original");
            assert!(export_video(&scope, &fixture.0.join("outside.mp4"), || Ok(()), |_| {
                panic!("Unauthorized source must not open the picker")
            }).is_err());
        }

        #[test]
        fn export_cleans_partial_output_when_scope_changes_between_chunks() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let source = root.join("front.mp4");
            let destination = fixture.0.join("saved.mp4");
            let bytes = vec![77; 800_003];
            fs::write(&source, &bytes).unwrap();
            let validations = std::cell::Cell::new(0);
            let result = export_video(&scope, &source, || {
                validations.set(validations.get() + 1);
                if validations.get() == 5 {
                    assert!(fs::metadata(&destination).unwrap().len() > 0);
                    Err("Selected USB folder has changed".into())
                } else { Ok(()) }
            }, |_| Ok(Some(path_string(&destination).unwrap())));
            assert!(result.unwrap_err().contains("folder has changed"));
            assert!(!destination.exists());
            assert_eq!(fs::read(&source).unwrap(), bytes);
        }

        #[test]
        fn export_slot_is_exclusive_and_released_after_every_outcome() {
            use super::super::ExportSlot;
            for outcome in [Ok(false), Ok(true), Err("export failed")] {
                let result = (|| {
                    let _slot = ExportSlot::acquire().unwrap();
                    assert!(ExportSlot::acquire().is_err());
                    outcome
                })();
                assert_eq!(result, outcome);
                drop(ExportSlot::acquire().unwrap());
            }
        }

        #[test]
        fn reads_subranges_as_unsigned_json_bytes_without_extension_filtering() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let nested = root.join("RecentClips");
            fs::create_dir(&nested).unwrap();
            for name in ["clip.mp4", "event.json", "no-extension"] {
                let path = nested.join(name);
                fs::write(&path, [0, 10, 127, 128, 255, 42]).unwrap();
                let bytes = read_file(&scope, &path, 2, 3).unwrap();
                assert_eq!(bytes, [127, 128, 255]);
                assert_eq!(serde_json::to_string(&bytes).unwrap(), "[127,128,255]");
                // Calls seek independently rather than retaining a stream position.
                assert_eq!(read_file(&scope, &path, 0, 1).unwrap(), [0]);
                assert_eq!(fs::read(&path).unwrap(), [0, 10, 127, 128, 255, 42]);
            }
        }

        #[test]
        fn reads_return_only_actual_bytes_at_or_beyond_eof() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let path = root.join("clip.mp4");
            fs::write(&path, b"abc").unwrap();
            assert_eq!(read_file(&scope, &path, 1, 10).unwrap(), b"bc");
            assert!(read_file(&scope, &path, 3, 1).unwrap().is_empty());
            assert!(read_file(&scope, &path, 100, 10).unwrap().is_empty());
            fs::write(&path, b"").unwrap();
            assert!(read_file(&scope, &path, 0, 1).unwrap().is_empty());
        }

        #[test]
        fn reads_enforce_length_and_signed_offset_limits() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let path = root.join("clip.mp4");
            let limit = super::super::MAX_USB_READ_LENGTH;
            fs::write(&path, vec![255; limit as usize + 1]).unwrap();
            assert_eq!(
                read_file(&scope, &path, 0, limit).unwrap(),
                vec![255; limit as usize]
            );
            for (offset, length) in [
                (0, 0),
                (0, limit + 1),
                (0, u32::MAX),
                (u64::MAX, 1),
                (u64::MAX - 1, 2),
                (i64::MAX as u64, 1),
                (i64::MAX as u64 - 1, 2),
            ] {
                assert!(read_file(&scope, &path, offset, length).is_err());
            }
            assert!(validate_read_range(i64::MAX as u64 - 1, 1).is_ok());
        }

        #[test]
        fn reads_seek_to_large_offsets() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let path = root.join("clip.mp4");
            let offset = u64::from(u32::MAX) + 16;
            // Sparse fixture: no allocation or scan of a multi-gigabyte video.
            let mut file = fs::File::create(&path).unwrap();
            file.seek(SeekFrom::Start(offset)).unwrap();
            file.write_all(b"end").unwrap();
            drop(file);
            assert_eq!(read_file(&scope, &path, offset, 8).unwrap(), b"end");
        }

        #[test]
        fn reads_reject_outside_paths_traversal_and_relative_paths() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let outside = fixture.0.join("TeslaCam-other");
            fs::create_dir(&outside).unwrap();
            fs::write(outside.join("clip.mp4"), b"private").unwrap();
            for path in [
                outside.join("clip.mp4"),
                root.join("../TeslaCam-other/clip.mp4"),
                PathBuf::from("clip.mp4"),
            ] {
                assert!(read_file(&scope, &path, 0, 1).is_err());
            }
        }

        #[test]
        fn reads_reject_missing_files_directories_and_removed_roots() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            assert!(read_file(&scope, &root.join("missing"), 0, 1).is_err());
            assert!(read_file(&scope, &root, 0, 1).is_err());
            fs::remove_dir(&root).unwrap();
            assert!(read_file(&scope, &root.join("missing"), 0, 1).is_err());
        }

        #[cfg(unix)]
        #[test]
        fn reads_reject_symlink_escapes_broken_links_special_files_and_changed_roots() {
            use std::os::unix::{fs::symlink, net::UnixListener};

            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let outside = fixture.0.join("outside");
            fs::create_dir(&outside).unwrap();
            fs::write(outside.join("clip.mp4"), b"private").unwrap();
            symlink(outside.join("clip.mp4"), root.join("file-link")).unwrap();
            symlink(&outside, root.join("directory-link")).unwrap();
            symlink(root.join("missing"), root.join("broken-link")).unwrap();
            let socket = UnixListener::bind(root.join("socket")).unwrap();
            for name in [
                "file-link",
                "directory-link/clip.mp4",
                "broken-link",
                "socket",
            ] {
                assert!(read_file(&scope, &root.join(name), 0, 1).is_err());
            }
            drop(socket);
            fs::remove_dir_all(&root).unwrap();
            symlink(&outside, &root).unwrap();
            assert!(read_file(&scope, &root.join("clip.mp4"), 0, 1).is_err());
        }

        #[test]
        fn lists_one_level_with_metadata_and_camel_case_contract() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            fs::create_dir(root.join("z-folder")).unwrap();
            fs::create_dir(root.join("a-folder")).unwrap();
            fs::write(root.join("a-folder/hidden.mp4"), b"nested").unwrap();
            for name in ["z.mp4", "event.json", "image.jpg", "A.bin", "a.txt"] {
                fs::write(root.join(name), b"abc").unwrap();
            }

            let directory = list_directory(&scope, &root).unwrap();
            assert_eq!(directory.name, "TeslaCam");
            assert_eq!(
                directory
                    .entries
                    .iter()
                    .map(|entry| entry.name.as_str())
                    .collect::<Vec<_>>(),
                [
                    "a-folder",
                    "z-folder",
                    "A.bin",
                    "a.txt",
                    "event.json",
                    "image.jpg",
                    "z.mp4"
                ]
            );
            for entry in &directory.entries {
                assert_eq!(entry.path, path_string(&root.join(&entry.name)).unwrap());
                let metadata = fs::metadata(&entry.path).unwrap();
                assert_eq!(entry.is_directory, metadata.is_dir());
                assert_eq!(entry.size, if metadata.is_dir() { None } else { Some(3) });
                assert_eq!(entry.modified_at, unix_millis(metadata.modified().unwrap()));
                assert!(entry.modified_at.unwrap() > 1_000_000_000_000);
            }
            let json = serde_json::to_value(directory).unwrap();
            assert_eq!(json["entries"][0]["isDirectory"], true);
            assert!(json["entries"][0]["size"].is_null());
            assert!(json["entries"][0]["modifiedAt"].is_i64());
            assert!(json["entries"][0].get("is_directory").is_none());
            let decoded: UsbDirectory = serde_json::from_value(serde_json::json!({
                "name": "unknown metadata",
                "entries": [{ "name": "file", "path": "opaque", "isDirectory": false,
                    "size": null, "modifiedAt": null }]
            }))
            .unwrap();
            assert_eq!(decoded.entries[0].size, None);
            assert_eq!(decoded.entries[0].modified_at, None);
        }

        #[test]
        fn nested_empty_directory_is_successful() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let nested = root.join("RecentClips/empty");
            fs::create_dir_all(&nested).unwrap();
            let directory = list_directory(&scope, &nested).unwrap();
            assert_eq!(directory.name, "empty");
            assert!(directory.entries.is_empty());
        }

        #[test]
        fn outside_root_and_traversal_are_rejected() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let outside = fixture.0.join("TeslaCam-other");
            fs::create_dir(&outside).unwrap();
            assert!(list_directory(&scope, &outside).is_err());
            assert!(list_directory(&scope, &root.join("../TeslaCam-other")).is_err());
            assert!(list_directory(&scope, &root.join("..")).is_err());
            assert!(list_directory(&scope, Path::new(".")).is_err());
        }

        #[test]
        fn missing_or_non_directory_paths_are_errors_not_empty_lists() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            assert!(list_directory(&scope, &root.join("missing")).is_err());
            let file = root.join("event.json");
            fs::write(&file, b"{}").unwrap();
            assert!(list_directory(&scope, &file).is_err());
            fs::remove_file(&file).unwrap();
            fs::remove_dir(&root).unwrap();
            assert!(list_directory(&scope, &root).is_err());
        }

        #[cfg(unix)]
        #[test]
        fn symlink_escape_is_rejected_and_links_and_special_files_are_skipped() {
            use std::os::unix::{fs::symlink, net::UnixListener};

            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let outside = fixture.0.join("outside");
            fs::create_dir(&outside).unwrap();
            fs::write(root.join("file.mp4"), b"abc").unwrap();
            symlink(&outside, root.join("escape")).unwrap();
            symlink(root.join("file.mp4"), root.join("file-link")).unwrap();
            symlink(root.join("missing"), root.join("broken-link")).unwrap();
            let socket = UnixListener::bind(root.join("socket")).unwrap();
            let directory = list_directory(&scope, &root).unwrap();
            assert_eq!(directory.entries.len(), 1);
            assert_eq!(directory.entries[0].name, "file.mp4");
            assert!(list_directory(&scope, &root.join("escape")).is_err());
            drop(socket);
        }

        #[cfg(unix)]
        #[test]
        fn selected_root_replaced_by_symlink_is_rejected() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let outside = fixture.0.join("outside");
            fs::create_dir(&outside).unwrap();
            fs::remove_dir(&root).unwrap();
            std::os::unix::fs::symlink(&outside, &root).unwrap();
            assert!(list_directory(&scope, &root).is_err());
        }

        #[test]
        fn selection_snapshots_do_not_hold_locks_and_same_root_reselection_revokes_them() {
            use super::super::SelectedUsbRoot;
            use std::sync::{mpsc, Arc};
            use std::time::Duration;

            let fixture = Fixture::new();
            let root = fixture.root();
            let state = Arc::new(SelectedUsbRoot::default());
            let initial = Arc::new(SelectedScope::open(&root).unwrap());
            *state.0.lock().unwrap() = Some(initial);
            let snapshot = state.snapshot().unwrap();
            // Cancellation leaves the existing instance untouched.
            assert!(state.validate(&snapshot).is_ok());
            let (ready_tx, ready_rx) = mpsc::channel();
            let (resume_tx, resume_rx) = mpsc::channel();
            let worker_state = state.clone();
            let worker = std::thread::spawn(move || {
                let scope = worker_state.snapshot().unwrap();
                ready_tx.send(()).unwrap();
                resume_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                worker_state.validate(&scope)
            });
            ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let replacement = Arc::new(SelectedScope::open(&root).unwrap());
            let previous = state.0.try_lock().unwrap().replace(replacement.clone());
            drop(previous);
            resume_tx.send(()).unwrap();
            assert!(worker.join().unwrap().is_err());
            assert!(state.validate(&snapshot).is_err());
            assert!(state.validate(&replacement).is_ok());
        }

        #[test]
        fn root_directory_replacement_does_not_authorize_new_contents() {
            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let path = root.join("clip.mp4");
            fs::write(&path, b"original").unwrap();
            let metadata = stat_video(&scope, &path).unwrap();
            fs::rename(&root, fixture.0.join("old-root")).unwrap();
            fs::create_dir(&root).unwrap();
            fs::write(&path, b"replaced").unwrap();
            assert!(read_file(&scope, &path, 0, 1).is_err());
            assert!(stat_video(&scope, &path).is_err());
            assert!(read_video(&scope, &path, &metadata, Some((0, 1))).is_err());
            assert!(list_directory(&scope, &root).is_err());
        }

        #[test]
        fn descriptor_checks_reject_swapped_files_ancestors_and_fifos() {
            use std::os::unix::fs::symlink;
            extern "C" {
                fn mkfifo(path: *const c_char, mode: u16) -> c_int;
            }

            let fixture = Fixture::new();
            let root = fixture.root();
            let scope = SelectedScope::open(&root).unwrap();
            let nested = root.join("nested");
            fs::create_dir(&nested).unwrap();
            let path = nested.join("clip.mp4");
            fs::write(&path, b"original").unwrap();
            let (opened, identity) = open_video(&scope, &path).unwrap();
            let replacement = nested.join("replacement.mp4");
            fs::write(&replacement, b"replaced").unwrap();
            fs::rename(&replacement, &path).unwrap();
            assert!(scope.check_opened(&path, &opened, false).is_err());
            assert!(check_video(&scope, &path, &opened, &identity).is_err());

            fs::remove_file(&path).unwrap();
            let fifo = CString::new(path.as_os_str().as_bytes()).unwrap();
            assert_eq!(unsafe { mkfifo(fifo.as_ptr(), 0o600) }, 0);
            assert!(read_file(&scope, &path, 0, 1).is_err());
            assert!(stat_video(&scope, &path).is_err());
            fs::remove_file(&path).unwrap();
            fs::write(&replacement, b"target").unwrap();
            symlink(&replacement, &path).unwrap();
            assert!(read_file(&scope, &path, 0, 1).is_err());
            assert!(stat_video(&scope, &path).is_err());
            fs::remove_file(&path).unwrap();
            fs::write(&path, b"original").unwrap();
            let (opened, identity) = open_video(&scope, &path).unwrap();
            let directory = scope.open_path(&nested, true).unwrap();
            let moved = fixture.0.join("moved");
            fs::rename(&nested, &moved).unwrap();
            symlink(&moved, &nested).unwrap();
            assert!(read_file(&scope, &path, 0, 1).is_err());
            assert!(stat_video(&scope, &path).is_err());
            assert!(check_video(&scope, &path, &opened, &identity).is_err());
            assert!(scope.check_opened(&nested, &directory, true).is_err());
            assert!(list_directory(&scope, &nested).is_err());
        }

        #[test]
        fn empty_list_is_absent_without_querying_info() {
            let disks = serde_json::from_str(r#"{"WholeDisks":[]}"#).unwrap();
            assert_eq!(
                has_usb_disk(disks, |_| panic!("unexpected disk query")),
                Ok(false)
            );
        }

        #[test]
        fn only_usb_bus_counts() {
            for bus in [
                "USB",
                "Thunderbolt",
                "Secure Digital",
                "PCI-Express",
                "SATA",
                "usb",
            ] {
                let disks = serde_json::from_str(r#"{"WholeDisks":["disk2"]}"#).unwrap();
                let result = has_usb_disk(disks, |disk| {
                    assert_eq!(disk, "disk2");
                    Ok(serde_json::from_value(serde_json::json!({"BusProtocol": bus})).unwrap())
                });
                assert_eq!(result, Ok(bus == "USB"), "bus: {bus}");
            }
        }

        #[test]
        fn checks_later_whole_disks_for_usb() {
            let disks = serde_json::from_str(r#"{"WholeDisks":["disk2","disk3"]}"#).unwrap();
            let result = has_usb_disk(disks, |disk| {
                Ok(DiskInfo {
                    bus_protocol: if disk == "disk3" {
                        "USB"
                    } else {
                        "Thunderbolt"
                    }
                    .into(),
                })
            });
            assert_eq!(result, Ok(true));
        }

        #[test]
        fn info_failure_is_not_absence() {
            let disks = serde_json::from_str(r#"{"WholeDisks":["disk2"]}"#).unwrap();
            assert_eq!(
                has_usb_disk(disks, |_| Err("disk disappeared".into())),
                Err("disk disappeared".into())
            );
        }

        #[test]
        fn malformed_metadata_is_not_absence() {
            for json in [
                "not json",
                "{}",
                r#"{"WholeDisks":null}"#,
                r#"{"WholeDisks":[2]}"#,
            ] {
                assert!(serde_json::from_str::<DiskList>(json).is_err());
            }
            for json in [
                "not json",
                "{}",
                r#"{"BusProtocol":null}"#,
                r#"{"BusProtocol":8}"#,
            ] {
                assert!(serde_json::from_str::<DiskInfo>(json).is_err());
            }
        }
    }
}
