<script setup lang="ts">
import { computed, onUnmounted, ref, watch, type ComponentPublicInstance, type Ref } from 'vue';
import { create_usb_video_source, release_usb_video_source } from '../api/usb';
import { cameraNames, formatVideoTime, type DashcamClip, type DashcamVideo } from '../utils/dashcamLibrary';

const props = defineProps<{ clip: DashcamClip | null; autoplay?: boolean; loop?: boolean }>();
const emit = defineEmits<{
    (event: 'duration', id: string, seconds: number): void;
    (event: 'playbackActive', active: boolean): void;
}>();
interface CameraSource { id: string; url: string; name: string; path: string; error: string; duration: number | null; frameReady: boolean }
const sources: Ref<CameraSource[]> = ref([]);
const focusedCamera = ref<number | null>(null);
const videos: (HTMLVideoElement | null)[] = [];
const loading = ref(false);
const playing = ref(false);
const buffering = ref(false);
const time = ref(0);
const seekVersion = ref(0);
const scrubTime = ref<number | null>(null);
const displayTime = computed(() => scrubTime.value ?? time.value);
watch(() => playing.value || scrubTime.value !== null, active => emit('playbackActive', active), { immediate: true });
const rate = ref(1);
const playbackError = ref('');
const cameraSet = ref<'main' | 'pillar'>('main');
const hasPillars = computed(() => props.clip?.videos.some(video => video.camera.endsWith('_pillar')) ?? false);
const available = computed(() => sources.value.filter(source => source.url && !source.error));
const duration = computed(() => {
    const durations = available.value.map(source => source.duration).filter((value): value is number => value !== null && value > 0);
    return durations.length ? Math.min(...durations) : 0;
});
const ready = computed(() => !loading.value && available.value.length > 0 && available.value.every(source => source.duration !== null) && duration.value > 0);
const progressStyle = computed(() => ({ '--progress': `${duration.value > 0 ? Math.max(0, Math.min(100, displayTime.value / duration.value * 100)) : 0}%` }));
const rates = [1, 2, 4, 8, 16, 32];
let revision = 0;
let frame = 0;
let lastTick = 0;
let disposed = false;
let starting = false;
let playId = 0;
let autoplayPending = false;
let resumeAfterScrub = false;

const zoom = ref(1);
const pan = ref({ x: 0, y: 0 });
const zoomStyle = computed(() => ({ transform: `translate(${pan.value.x}px, ${pan.value.y}px) scale(${zoom.value})` }));
const pointers = new Map<number, { x: number; y: number; startX: number; startY: number }>();
let gestureTarget: HTMLButtonElement | null = null;
let suppressCameraClick = false;
const releasePointer = (target: HTMLButtonElement | null, id: number) => {
    if (!target) return;
    try { if (target.hasPointerCapture(id)) target.releasePointerCapture(id); }
    catch { /* The pointer or its element may already have been removed. */ }
};
const clearGesture = () => {
    const target = gestureTarget;
    const ids = [...pointers.keys()];
    pointers.clear();
    gestureTarget = null;
    for (const id of ids) releasePointer(target, id);
};
const resetZoom = () => {
    // Keep delayed gesture clicks suppressed until the next pointerdown; keyboard clicks still work.
    if (pointers.size) suppressCameraClick = true;
    clearGesture();
    zoom.value = 1;
    pan.value = { x: 0, y: 0 };
};
watch(focusedCamera, resetZoom, { flush: 'sync' });
const toggleCamera = (index: number, event: MouseEvent) => {
    if (event.detail > 0 && suppressCameraClick) { event.preventDefault(); return; }
    const source: CameraSource | undefined = sources.value[index];
    if (!source || !source.url || source.error) return;
    focusedCamera.value = focusedCamera.value === index ? null : index;
};
const pointerDown = (index: number, event: PointerEvent) => {
    if (event.button !== 0) return;
    if (!pointers.size) suppressCameraClick = false;
    const source: CameraSource | undefined = sources.value[index];
    if (focusedCamera.value !== index || !source || !source.url || source.error || pointers.size >= 2) return;
    gestureTarget = event.currentTarget as HTMLButtonElement;
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY, startX: event.clientX, startY: event.clientY });
    if (pointers.size === 2) suppressCameraClick = true;
    try { gestureTarget.setPointerCapture(event.pointerId); }
    catch { suppressCameraClick = true; clearGesture(); }
};
const pointerMove = (event: PointerEvent) => {
    const point = pointers.get(event.pointerId);
    if (!point || !gestureTarget) return;
    const before = [...pointers.values()].map(pointer => ({ ...pointer }));
    point.x = event.clientX;
    point.y = event.clientY;
    if (Math.hypot(point.x - point.startX, point.y - point.startY) > 6) suppressCameraClick = true;
    if (!suppressCameraClick || (pointers.size === 1 && zoom.value === 1)) return;
    event.preventDefault();
    const after = [...pointers.values()];
    const rect = gestureTarget.getBoundingClientRect();
    const center = (points: typeof before) => ({
        x: points.reduce((sum, pointer) => sum + pointer.x, 0) / points.length - rect.left - rect.width / 2,
        y: points.reduce((sum, pointer) => sum + pointer.y, 0) / points.length - rect.top - rect.height / 2,
    });
    const previousCenter = center(before);
    const nextCenter = center(after);
    let nextZoom = zoom.value;
    if (after.length === 2) {
        const previousDistance = Math.hypot(before[0].x - before[1].x, before[0].y - before[1].y);
        const nextDistance = Math.hypot(after[0].x - after[1].x, after[0].y - after[1].y);
        if (previousDistance > 0) nextZoom = Math.max(1, Math.min(4, zoom.value * nextDistance / previousDistance));
    }
    const ratio = nextZoom / zoom.value;
    const maxX = rect.width * (nextZoom - 1) / 2;
    const maxY = rect.height * (nextZoom - 1) / 2;
    pan.value = {
        x: Math.max(-maxX, Math.min(maxX, nextCenter.x - (previousCenter.x - pan.value.x) * ratio)),
        y: Math.max(-maxY, Math.min(maxY, nextCenter.y - (previousCenter.y - pan.value.y) * ratio)),
    };
    zoom.value = nextZoom;
};
const pointerUp = (event: PointerEvent) => {
    if (!pointers.has(event.pointerId)) return;
    pointers.delete(event.pointerId);
    releasePointer(gestureTarget, event.pointerId);
    if (!pointers.size) gestureTarget = null;
};
const cancelGesture = (event: PointerEvent) => {
    if (!pointers.has(event.pointerId)) return;
    suppressCameraClick = true;
    clearGesture();
};
const activeVideos = () => videos.filter((video, index): video is HTMLVideoElement => {
    const source: CameraSource | undefined = sources.value[index];
    return !!video && !!source && !!source.url && !source.error;
});
const pauseElements = () => activeVideos().forEach(video => video.pause());
const stop = () => {
    autoplayPending = false;
    scrubTime.value = null;
    resumeAfterScrub = false;
    playing.value = false;
    buffering.value = false;
    starting = false;
    playId++;
    cancelAnimationFrame(frame);
    frame = 0;
    pauseElements();
};
const release = async (id: string) => {
    try { await release_usb_video_source(id); }
    catch (error) { console.error('Failed to release video source:', error); }
};
const seek = (seconds: number) => {
    const position = Math.max(0, Math.min(seconds, duration.value));
    if (position !== time.value) seekVersion.value++;
    time.value = position;
    for (const video of activeVideos()) {
        if (video.readyState >= 1 && Math.abs(video.currentTime - time.value) > 0.015) video.currentTime = time.value;
    }
};
const setVideo = (element: Element | ComponentPublicInstance | null, index: number) => {
    videos[index] = element instanceof HTMLVideoElement ? element : null;
};
const reportError = (index: number, event: Event) => {
    if (event.target !== videos[index]) return;
    const video = videos[index];
    if (!video || !video.error) return;
    sources.value[index].error = video.error.code === 4 ? '设备无法播放此编码或读取视频源' : '录像读取失败，请确认U盘连接后重试';
    resetZoom();
    if (focusedCamera.value === index) focusedCamera.value = null;
    stop();
};
const loaded = (index: number, event: Event) => {
    const video = videos[index];
    if (!video || event.target !== video) return;
    if (!Number.isFinite(video.duration) || video.duration <= 0) {
        sources.value[index].error = '无法获取录像时长';
        resetZoom();
        if (focusedCamera.value === index) focusedCamera.value = null;
        stop();
        return;
    }
    sources.value[index].duration = video.duration;
    video.currentTime = Math.min(time.value, video.duration);
};
const showFrame = (index: number, event: Event) => {
    const video = videos[index];
    if (!video || event.target !== video || video.readyState < 2) return;
    sources.value[index].frameReady = true;
};
watch([ready, duration], () => {
    const clip: DashcamClip | null = props.clip;
    if (!ready.value || !clip) return;
    emit('duration', clip.id, duration.value);
    if (autoplayPending) {
        autoplayPending = false;
        if (!sources.value.some(source => source.error)) togglePlay();
    }
});

const startElements = async () => {
    if (starting || !playing.value || rate.value > 8) return;
    const elements = activeVideos();
    if (elements.some(video => video.readyState < 3 || video.seeking)) { buffering.value = true; return; }
    starting = true;
    buffering.value = false;
    const current = revision;
    const attempt = playId;
    try {
        await Promise.all(elements.map(video => { video.playbackRate = rate.value; return video.play(); }));
    } catch (error) {
        if (current !== revision || attempt !== playId || !playing.value) return;
        if (error instanceof DOMException && error.name === 'AbortError' && buffering.value) return;
        stop();
        playbackError.value = '无法开始播放，请重试或降低播放速度；设备可能不支持此录像编码。';
        console.error('Failed to play dashcam videos:', error);
    } finally {
        if (current === revision && attempt === playId) starting = false;
    }
};
const tick = (now: number) => {
    if (!playing.value) return;
    const elements = activeVideos();
    if (rate.value > 8) {
        if (now - lastTick >= 200 && elements.every(video => !video.seeking)) {
            seek(time.value + Math.min((now - lastTick) / 1000, 0.5) * rate.value);
            lastTick = now;
        }
    } else if (elements.some(video => video.readyState < 3 || video.seeking)) {
        pauseElements();
        buffering.value = true;
    } else {
        if (buffering.value) void startElements();
        const leader = elements[0];
        if (leader) {
            time.value = Math.min(leader.currentTime, duration.value);
            for (const follower of elements.slice(1)) {
                if (Math.abs(follower.currentTime - leader.currentTime) > 0.2) follower.currentTime = leader.currentTime;
            }
        }
    }
    if (time.value >= duration.value - 0.025 || (rate.value <= 8 && elements.some(video => video.ended))) {
        stop();
        seek(props.loop ? 0 : duration.value);
        if (props.loop) togglePlay();
        return;
    }
    frame = requestAnimationFrame(tick);
};
const togglePlay = () => {
    if (playing.value) { stop(); return; }
    if (!ready.value) return;
    playbackError.value = '';
    if (time.value >= duration.value - 0.025) seek(0);
    playing.value = true;
    lastTick = performance.now();
    if (rate.value <= 8) void startElements();
    frame = requestAnimationFrame(tick);
};
const changeRate = () => {
    const resume = playing.value;
    stop();
    rate.value = rates[(rates.indexOf(rate.value) + 1) % rates.length];
    if (resume) togglePlay();
};
const scrub = (event: Event) => {
    if (!ready.value) return;
    if (scrubTime.value === null) {
        const resume = playing.value;
        stop();
        resumeAfterScrub = resume;
    }
    scrubTime.value = Math.max(0, Math.min(Number((event.target as HTMLInputElement).value), duration.value));
};
const finishScrub = (commit: boolean) => {
    if (scrubTime.value === null) return;
    const position = scrubTime.value;
    const resume = resumeAfterScrub;
    scrubTime.value = null;
    resumeAfterScrub = false;
    if (commit) seek(position);
    if (resume && time.value < duration.value - 0.025) togglePlay();
};

const load = async (allowAutoplay = false) => {
    const current = ++revision;
    stop();
    autoplayPending = allowAutoplay && props.autoplay;
    resetZoom();
    focusedCamera.value = null;
    playbackError.value = '';
    time.value = 0;
    loading.value = true;
    const previous = sources.value;
    for (const video of videos) {
        if (!video) continue;
        video.pause();
        video.removeAttribute('src');
        video.load();
    }
    sources.value = [];
    await Promise.all(previous.filter(source => source.id).map(source => release(source.id)));
    if (current !== revision || disposed) return;
    const clip: DashcamClip | null = props.clip;
    if (!clip) { autoplayPending = false; loading.value = false; return; }
    const slots = cameraSet.value === 'pillar'
        ? [['front'], ['back'], ['left_pillar'], ['right_pillar']]
        : [['front'], ['back'], ['left_repeater', 'left', 'left_pillar'], ['right_repeater', 'right', 'right_pillar']];
    const assigned = new Set<string>();
    const selected = slots.map((aliases, index) => {
        const candidate = clip.videos.find((video: DashcamVideo): boolean => aliases.includes(video.camera))
            ?? (index === 0 && clip.videos.length === 1 ? clip.videos[0] : undefined);
        if (candidate && !assigned.has(candidate.entry.path)) { assigned.add(candidate.entry.path); return candidate; }
        return undefined;
    });
    sources.value = selected.map((video, index) => ({
        id: '', url: '', name: video ? cameraNames[video.camera] ?? video.camera : ['前方', '后方', '左侧', '右侧'][index],
        path: video?.entry.path ?? '', error: '', duration: null, frameReady: false,
    }));
    await Promise.all(selected.map(async (video, index) => {
        if (!video) return;
        try {
            const source = await create_usb_video_source(video.entry.path);
            if (current !== revision || disposed) { await release(source.id); return; }
            Object.assign(sources.value[index], { id: source.id, url: source.url });
        } catch (error) {
            if (current !== revision || disposed) return;
            autoplayPending = false;
            sources.value[index].error = typeof error === 'string' ? error : error instanceof Error ? error.message : '无法打开录像';
            resetZoom();
        }
    }));
    if (current === revision && !disposed) loading.value = false;
};
const switchCameras = () => {
    cameraSet.value = cameraSet.value === 'main' ? 'pillar' : 'main';
    void load();
};
watch(() => props.clip?.id, () => { cameraSet.value = 'main'; void load(true); }, { immediate: true });
onUnmounted(() => {
    disposed = true;
    revision++;
    stop();
    resetZoom();
    for (const video of videos) {
        if (!video) continue;
        video.pause();
        video.removeAttribute('src');
        video.load();
    }
    for (const source of sources.value) if (source.id) void release(source.id);
});
</script>

<template>
    <section class="dashcam-player" aria-label="四路录像播放器" :aria-busy="loading || available.some(source => !source.frameReady)">
        <div class="camera-mosaic" :class="{ 'is-focused': focusedCamera !== null }" @keydown.esc="focusedCamera = null">
            <figure v-for="(source, index) in sources.length ? sources : ['前方', '后方', '左侧', '右侧'].map(name => ({ name, path: '', url: '', id: '', error: '', duration: null, frameReady: false }))" v-show="focusedCamera === null || focusedCamera === index" :key="`${index}-${source.path}`" class="camera-view">
                <video v-if="source.url && !source.error" :key="source.id" :ref="element => setVideo(element, index)" :src="source.url" :class="{ 'has-frame': source.frameReady }" :style="focusedCamera === index ? zoomStyle : undefined" muted playsinline preload="auto" :aria-label="`${source.name}录像`" @loadedmetadata="loaded(index, $event)" @loadeddata="showFrame(index, $event)" @canplay="showFrame(index, $event)" @error="reportError(index, $event)"></video>
                <div v-if="!source.frameReady || source.error" class="camera-empty">
                    <span v-if="!source.path || source.error" class="i-mdi-video-outline" aria-hidden="true"></span>
                    <p>{{ source.error || (source.path ? '正在读取录像…' : clip ? '此片段缺少该视角' : '选择片段后显示录像') }}</p>
                </div>
                <button v-if="source.url && !source.error" type="button" class="camera-focus" :class="{ 'is-zoomed': focusedCamera === index && zoom > 1 }" :aria-label="focusedCamera === index ? '返回四路画面' : `放大${source.name}录像`" :title="focusedCamera === index ? '返回四路画面' : `放大${source.name}录像`" :aria-pressed="focusedCamera === index" @click="toggleCamera(index, $event)" @pointerdown="pointerDown(index, $event)" @pointermove="pointerMove" @pointerup="pointerUp" @pointercancel="cancelGesture" @lostpointercapture="cancelGesture"></button>
                <figcaption :aria-label="`${source.name}摄像头`" :title="`${source.name}摄像头`"><span aria-hidden="true">{{ source.name.slice(0, 1) }}</span><small v-if="source.name.endsWith('柱')" aria-hidden="true">柱</small></figcaption>
            </figure>
        </div>
        <slot :time="time" :playing="playing" :seekVersion="seekVersion"></slot>
        <div class="playback-controls" :title="`同步时长 ${formatVideoTime(duration || undefined)}`">
            <button type="button" class="play-toggle" :disabled="!ready" :aria-label="playing ? '暂停录像' : '播放录像'" @click="togglePlay"><span :class="playing ? 'i-mdi-pause' : 'i-mdi-play'" aria-hidden="true"></span></button>
            <input type="range" min="0" :max="duration || 1" step="0.01" :value="displayTime" :style="progressStyle" :disabled="!ready" aria-label="录像进度" :aria-valuetext="`${formatVideoTime(displayTime)} / ${formatVideoTime(duration || undefined)}`" @input="scrub" @change="finishScrub(true)" @pointerup="finishScrub(true)" @pointercancel="finishScrub(false)" @blur="finishScrub(true)" @keydown.esc.prevent="finishScrub(false)">
            <output class="playback-time" aria-live="off" aria-label="剩余时长" title="剩余时长">{{ formatVideoTime(Math.max(0, duration - displayTime)) }}</output>
            <button type="button" class="playback-rate" :disabled="!ready" :aria-label="`播放速度 ${rate} 倍，点击切换`" @click="changeRate">{{ rate }}x</button>
        </div>
        <div class="player-status">
            <p role="status">{{ loading ? '正在打开录像…' : rate > 8 && playing ? '跳帧快进预览' : '' }}</p>
            <div v-if="hasPillars || sources.some(source => source.error) || playbackError">
                <button v-if="hasPillars" type="button" :aria-pressed="cameraSet === 'pillar'" @click="switchCameras">{{ cameraSet === 'main' ? '查看柱摄像头' : '查看侧摄像头' }}</button>
                <button v-if="sources.some(source => source.error) || playbackError" type="button" :disabled="loading" @click="load()">重新读取</button>
            </div>
        </div>
        <p v-if="playbackError" class="player-error" role="alert">{{ playbackError }}</p>
    </section>
</template>

<style scoped>
.dashcam-player { min-width: 0; font-variant-numeric: tabular-nums; }
.camera-mosaic { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); grid-template-rows: repeat(2, minmax(0, 1fr)); aspect-ratio: 10 / 7; overflow: hidden; border-radius: 1rem; background: #e8e9ee; }
.camera-mosaic.is-focused { grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); }
.camera-view { position: relative; min-width: 0; min-height: 0; margin: 0; aspect-ratio: 10 / 7; background: #e8e9ee; overflow: hidden; }
.camera-view video { display: block; width: 100%; height: 100%; object-fit: contain; background: #202329; opacity: 0; }
.camera-view video.has-frame { opacity: 1; }
/*noinspection CssInvalidPseudoSelector*/
.camera-view video::-webkit-media-controls, .camera-view video::-webkit-media-controls-start-playback-button { display: none; }
.camera-focus { position: absolute; inset: 0; width: 100%; height: 100%; padding: 0; border: 0; background: transparent; touch-action: manipulation; user-select: none; -webkit-user-select: none; }
.camera-mosaic.is-focused .camera-focus { touch-action: pan-y; }
.camera-mosaic.is-focused .camera-focus.is-zoomed { touch-action: none; cursor: grab; }
.camera-mosaic.is-focused .camera-focus.is-zoomed:active { cursor: grabbing; }
.camera-focus:focus-visible { outline-offset: -3px; }
.camera-view figcaption { position: absolute; bottom: .375rem; right: .375rem; display: flex; align-items: baseline; gap: .125rem; min-width: 1.375rem; padding: .125rem .3rem; border-radius: .25rem; color: #fff; background: rgb(26 31 38 / 65%); font-size: .8125rem; line-height: 1.5; text-align: center; pointer-events: none; }
.camera-view figcaption small { font-size: .5625rem; }
.camera-empty { position: absolute; inset: 0; box-sizing: border-box; display: flex; flex-direction: column; justify-content: center; align-items: center; gap: .375rem; padding: .5rem .625rem 1.75rem; color: #767c88; background: #e8e9ee; text-align: center; }
.camera-empty > span { flex-shrink: 0; font-size: 1.25rem; }
.camera-empty p { margin: 0; font-size: .6875rem; line-height: 1.5; overflow-wrap: anywhere; max-height: 6em; overflow: auto; }
.playback-controls { display: grid; grid-template-columns: 2.5rem minmax(0, 1fr) auto 2.5rem; align-items: center; gap: .625rem; min-height: 3.75rem; padding: .5rem .625rem; margin-top: .5rem; border-radius: .75rem; background: #f5f4f9; }
.play-toggle { display: grid; place-items: center; min-height: 2.75rem; color: #2489fb; border-radius: .375rem; }
.play-toggle span { font-size: 2rem; }
.playback-controls input { --progress: 0%; appearance: none; -webkit-appearance: none; width: 100%; min-width: 0; height: 2.75rem; margin: 0; padding: 0; border: 0; background: transparent; cursor: pointer; }
.playback-controls input::-webkit-slider-runnable-track { height: 3px; border: 0; border-radius: 3px; background: linear-gradient(to right, #2489fb 0 var(--progress), #d8d7df var(--progress) 100%); }
.playback-controls input::-webkit-slider-thumb { appearance: none; -webkit-appearance: none; box-sizing: border-box; width: 1.375rem; height: 1.375rem; margin-top: calc((3px - 1.375rem) / 2); border: 1px solid #f0eff3; border-radius: 50%; background: #fff; box-shadow: 0 2px 5px rgb(41 43 58 / 18%); }
.playback-controls input::-moz-range-track { height: 3px; border: 0; border-radius: 3px; background: #d8d7df; }
.playback-controls input::-moz-range-progress { height: 3px; border-radius: 3px; background: #2489fb; }
.playback-controls input::-moz-range-thumb { box-sizing: border-box; width: 1.375rem; height: 1.375rem; border: 1px solid #f0eff3; border-radius: 50%; background: #fff; box-shadow: 0 2px 5px rgb(41 43 58 / 18%); }
.playback-time { min-width: 2.625rem; font-size: .9375rem; white-space: nowrap; text-align: right; }
.playback-rate { min-height: 2.5rem; border-radius: .5rem; background: #2489fb; color: #fff; font-size: 1rem; font-weight: 400; }
.player-status { display: flex; align-items: center; justify-content: space-between; gap: .25rem .5rem; min-height: 2rem; margin-top: .25rem; font-size: .6875rem; color: #858a93; }
.player-status > p { min-width: 0; margin: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.player-status > div { display: flex; flex-wrap: wrap; gap: .75rem; margin-inline-start: auto; }
.player-status button { color: #2489fb; min-height: 2rem; }
.player-error { color: #b43c32; font-size: .75rem; line-height: 1.6; overflow-wrap: anywhere; }
button { cursor: pointer; transition: opacity 160ms, background-color 160ms; }
button:hover:not(:disabled) { opacity: .8; }
button:active:not(:disabled) { opacity: .6; }
button:focus-visible, input:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; }
button:disabled, input:disabled { opacity: .4; cursor: default; }
@media (max-width: 359px) { .playback-controls { gap: .375rem; padding-inline: .375rem; } }
@media (prefers-reduced-motion: reduce) { button { transition: none; } }
</style>
