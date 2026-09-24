<script lang="ts" setup>
import { computed, onMounted, onUnmounted, ref, type Ref } from 'vue';
import { useRouter } from 'vue-router';
import { export_usb_video, list_usb_directory, read_usb_file, select_usb_folder, type UsbEntry } from '../api/usb';
import DashcamPlayer from '../components/DashcamPlayer.vue';
import DashcamTelemetry from '../components/DashcamTelemetry.vue';
import { cameraNames, formatVideoTime, scanDashcamClips, type DashcamClip, type DashcamVideo } from '../utils/dashcamLibrary';
import { inspectDashcamVideo, type VideoMetadata } from '../utils/dashcamMetadata';

const router = useRouter();
const savedFolder = router.options.history.state.usbFolder;
const selectedFolder = ref(typeof savedFolder === 'string' ? savedFolder : '');
const rootName = ref('TeslaCam');
const rootEntries: Ref<UsbEntry[]> = ref([]);
const categories = [
    { name: '最近', directory: 'RecentClips' },
    { name: '保存', directory: 'SavedClips' },
    { name: '哨兵', directory: 'SentryClips' },
];
const activeCategory = ref('RecentClips');
const categoryEntries = computed(() => categories.map(category => rootEntries.value.find((entry: UsbEntry): boolean => entry.isDirectory && entry.name.toLowerCase() === category.directory.toLowerCase())));
const clips: Ref<DashcamClip[]> = ref([]);
const selectedClip: Ref<DashcamClip | null> = ref(null);
const selectedFiles = computed((): UsbEntry[] => {
    const clip: DashcamClip | null = selectedClip.value;
    return clip ? clip.files : [];
});
const autoplayClip = ref(false);
const loopClip = ref(true);
const exportOpen = ref(false);
const exportPath = ref('');
const exporting = ref(false);
const exportMessage = ref('');
const exportError = ref('');
const durations = ref<Record<string, number>>({});
const durationErrors = ref<Record<string, string>>({});
const loading = ref(false);
const selecting = ref(false);
const errorMessage = ref('');
const selectionError = ref('');
const scanProgress = ref('');
const detailsOpen = ref(false);
const selectedVideo: Ref<UsbEntry | null> = ref(null);
const videoMetadata: Ref<VideoMetadata | null> = ref(null);
const videoLoading = ref(false);
const videoError = ref('');
const eventDetails = ref<{ label: string; value: string }[]>([]);
const eventError = ref('');
let requestId = 0;
let videoRequestId = 0;
let disposed = false;
let playbackActive = false;
let resumeDurationRead: (() => void) | undefined;
const wakeDurationRead = () => {
    const resume = resumeDurationRead;
    resumeDurationRead = undefined;
    resume?.();
};
const onPlaybackActive = (active: boolean) => {
    playbackActive = active;
    if (!active) wakeDurationRead();
};
const dates = computed(() => {
    const groups = new Map<string, DashcamClip[]>();
    for (const clip of clips.value) {
        const group = groups.get(clip.date) ?? [];
        group.push(clip);
        groups.set(clip.date, group);
    }
    return [...groups].map(([date, entries]) => ({ date, entries }));
});
const dateFormatter = new Intl.DateTimeFormat('zh-CN', { dateStyle: 'short', timeStyle: 'short' });
const formatSize = (size: number | null) => {
    if (size === null) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let value = size;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++; }
    return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
};
const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);
const primaryVideo = (videos: DashcamVideo[]) => {
    for (const video of videos) {
        if (video.camera === 'front') return video;
    }
    return videos[0];
};
const chooseClip = (clip: DashcamClip | null, autoplay = false) => {
    videoRequestId++;
    autoplayClip.value = autoplay;
    selectedClip.value = clip;
    exportOpen.value = false;
    exportPath.value = clip ? primaryVideo(clip.videos)?.entry.path ?? '' : '';
    if (!exporting.value) { exportMessage.value = ''; exportError.value = ''; }
    detailsOpen.value = false;
    selectedVideo.value = null;
    videoMetadata.value = null;
    videoLoading.value = false;
    videoError.value = '';
    eventDetails.value = [];
    eventError.value = '';
};
const readDurations = async (loaded: DashcamClip[], request: number) => {
    for (const clip of loaded) {
        if (request !== requestId || disposed) return;
        if (durations.value[clip.id] !== undefined) continue;
        const file = primaryVideo(clip.videos).entry;
        try {
            if (file.size === null) continue;
            const metadata = await inspectDashcamVideo(async (offset, length) => {
                // Leave the serial USB query worker to telemetry during playback.
                while (playbackActive && request === requestId && !disposed) {
                    await new Promise<void>(resolve => { resumeDurationRead = () => resolve(undefined); });
                }
                if (request !== requestId || disposed) throw new Error('读取已取消');
                return read_usb_file(file.path, offset, length);
            }, file.size, false);
            if (request !== requestId || disposed) return;
            if (durations.value[clip.id] === undefined) durations.value[clip.id] = metadata.durationSeconds;
        } catch (error) {
            if (request !== requestId || disposed) return;
            durationErrors.value[clip.id] = errorText(error);
        }
    }
};
const loadCategory = async (directory: string) => {
    const request = ++requestId;
    wakeDurationRead();
    activeCategory.value = directory;
    chooseClip(null);
    clips.value = [];
    durations.value = {};
    durationErrors.value = {};
    errorMessage.value = '';
    scanProgress.value = '';
    const entry = rootEntries.value.find((file: UsbEntry): boolean => file.isDirectory && file.name.toLowerCase() === directory.toLowerCase());
    if (!entry) { loading.value = false; return; }
    loading.value = true;
    try {
        const loaded = await scanDashcamClips(entry.path, list_usb_directory,
            () => request !== requestId || disposed,
            (folders, count) => { if (request === requestId) scanProgress.value = `已读取 ${folders} 个文件夹 · ${count} 个片段`; });
        if (request !== requestId || disposed) return;
        clips.value = loaded;
        chooseClip(loaded[0] ?? null);
        void readDurations(loaded, request);
    } catch (error) {
        if (request !== requestId || disposed) return;
        errorMessage.value = `无法读取 ${directory}：${errorText(error)}`;
    } finally {
        if (request === requestId) loading.value = false;
    }
};
const loadRoot = async () => {
    const request = ++requestId;
    wakeDurationRead();
    chooseClip(null);
    clips.value = [];
    rootEntries.value = [];
    errorMessage.value = '';
    loading.value = true;
    try {
        let path = selectedFolder.value;
        let directory = await list_usb_directory(path);
        if (request !== requestId || disposed) return;
        const teslaCam = directory.entries.find(entry => entry.isDirectory && entry.name.toLowerCase() === 'teslacam');
        if (teslaCam && !directory.entries.some(entry => entry.isDirectory && categories.some(category => category.directory.toLowerCase() === entry.name.toLowerCase()))) {
            path = teslaCam.path;
            directory = await list_usb_directory(path);
            if (request !== requestId || disposed) return;
        }
        rootName.value = directory.name;
        const directCategory = categories.find(category => category.directory.toLowerCase() === directory.name.toLowerCase());
        rootEntries.value = directCategory
            ? [{ name: directCategory.directory, path, isDirectory: true, size: null, modifiedAt: null }]
            : directory.entries;
        const available = categories.filter(category => rootEntries.value.some(entry => entry.isDirectory && entry.name.toLowerCase() === category.directory.toLowerCase()));
        if (!available.length) throw new Error('未找到 RecentClips、SavedClips 或 SentryClips，请选择 TeslaCam 文件夹。');
        const current = available.find(category => category.directory === activeCategory.value) ?? available[0];
        await loadCategory(current.directory);
    } catch (error) {
        if (request !== requestId || disposed) return;
        errorMessage.value = `无法读取录像目录：${errorText(error)}`;
    } finally {
        if (request === requestId) loading.value = false;
    }
};
const chooseFolder = async (forceSelect = false) => {
    if (selecting.value || exporting.value) return;
    selecting.value = true;
    selectionError.value = '';
    try {
        const folder = await select_usb_folder(forceSelect);
        if (disposed || folder === null) return;
        await router.replace({ name: 'dashcam', state: { usbFolder: folder }, force: true });
        if (disposed) return;
        selectedFolder.value = folder;
        await loadRoot();
    } catch (error) {
        if (!disposed) selectionError.value = `无法选择文件夹：${errorText(error)}`;
    } finally {
        if (!disposed) selecting.value = false;
    }
};
const exportVideo = async () => {
    const clip: DashcamClip | null = selectedClip.value;
    let video: DashcamVideo | undefined;
    if (clip) {
        for (const candidate of clip.videos) {
            if (candidate.entry.path === exportPath.value) { video = candidate; break; }
        }
    }
    if (exporting.value || !video) return;
    exporting.value = true;
    exportMessage.value = `正在保存 ${video.entry.name}…`;
    exportError.value = '';
    try {
        const saved = await export_usb_video(video.entry.path);
        if (!disposed) {
            exportMessage.value = saved ? `已保存 ${video.entry.name}` : '';
            if (saved) exportOpen.value = false;
        }
    } catch (error) {
        if (!disposed) { exportMessage.value = ''; exportError.value = `保存失败：${errorText(error)}`; }
    } finally {
        if (!disposed) exporting.value = false;
    }
};
const inspectVideo = async (entry: UsbEntry) => {
    const request = ++videoRequestId;
    selectedVideo.value = entry;
    videoMetadata.value = null;
    videoLoading.value = true;
    videoError.value = '';
    eventDetails.value = [];
    eventError.value = '';
    let sidecar: UsbEntry | undefined;
    for (const file of selectedFiles.value) {
        if (file.name.toLowerCase() === 'event.json') { sidecar = file; break; }
    }
    try {
        if (entry.size === null) throw new Error('无法获取视频大小，请刷新列表或重新选择文件夹。');
        const metadata = await inspectDashcamVideo(async (offset, length) => {
            if (request !== videoRequestId) throw new Error('读取已取消');
            const bytes = await read_usb_file(entry.path, offset, length);
            if (request !== videoRequestId) throw new Error('读取已取消');
            return bytes;
        }, entry.size, false);
        if (request !== videoRequestId) return;
        videoMetadata.value = metadata;
    } catch (error) {
        if (request !== videoRequestId) return;
        videoError.value = errorText(error);
    } finally {
        if (request === videoRequestId) videoLoading.value = false;
    }
    if (!sidecar || request !== videoRequestId) return;
    try {
        const bytes = await read_usb_file(sidecar.path, 0, 65537);
        if (request !== videoRequestId) return;
        if (bytes.length > 65536) throw new Error('事件信息文件超过64 KB');
        const data: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
        if (!data || typeof data !== 'object' || Array.isArray(data)) throw new Error('事件信息格式错误');
        const fields: Record<string, string> = { timestamp: '事件时间', reason: '触发原因', camera: '事件摄像头原始值', city: '城市', street: '街道', est_lat: '估计纬度', est_lon: '估计经度' };
        const details: { label: string; value: string }[] = [];
        for (const [key, label] of Object.entries(fields)) {
            const value = (data as Record<string, unknown>)[key];
            if (value == null) continue;
            if (typeof value !== 'string' && typeof value !== 'number') throw new Error(`事件字段 ${key} 格式错误`);
            details.push({ label, value: String(value) });
        }
        eventDetails.value = details;
    } catch (error) {
        if (request !== videoRequestId) return;
        eventError.value = `无法读取 event.json：${errorText(error)}`;
    }
};
const toggleDetails = () => {
    detailsOpen.value = !detailsOpen.value;
    const clip: DashcamClip | null = selectedClip.value;
    if (detailsOpen.value && !selectedVideo.value && clip) {
        void inspectVideo(primaryVideo(clip.videos).entry);
    }
};
onMounted(() => { if (selectedFolder.value) void loadRoot(); });
onUnmounted(() => { disposed = true; requestId++; videoRequestId++; wakeDurationRead(); });
</script>

<template>
    <div class="dashcam-page">
        <header class="dashcam-header">
            <nav class="dashcam-nav" aria-label="行车记录仪导航">
                <button type="button" class="dashcam-back" aria-label="返回首页" @click="router.options.history.state.back === '/' ? router.back() : router.replace({ name: 'home' })"><span class="i-mdi-chevron-left" aria-hidden="true"></span>返回</button>
                <h1 class="sr-only">Temate 行车记录仪</h1>
                <div class="dashcam-actions">
                    <button type="button" :aria-label="loopClip ? '关闭单段循环' : '开启单段循环'" :title="loopClip ? '单段循环' : '播放一次'" :aria-pressed="loopClip" :disabled="!selectedClip" @click="loopClip = !loopClip"><span :class="loopClip ? 'i-mdi-repeat-once' : 'i-mdi-repeat-off'" aria-hidden="true"></span></button>
                    <button type="button" aria-label="下载录像" title="保存原始录像" :aria-expanded="exportOpen" aria-controls="dashcam-export" :disabled="!selectedClip || selecting || exporting" @click="exportOpen = !exportOpen"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 2v13m-4-4 4 4 4-4M8 6H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-3" /></svg></button>
                </div>
            </nav>
        </header>
        <main class="dashcam-content">
            <nav class="dashcam-categories" aria-label="录像分类">
                <button v-for="(category, index) in categories" :key="category.directory" type="button" :class="{ 'is-active': activeCategory === category.directory }" :aria-current="activeCategory === category.directory ? 'page' : undefined" :disabled="!categoryEntries[index] || selecting" :title="`TeslaCam/${category.directory}`" @click="loadCategory(category.directory)">{{ category.name }}</button>
            </nav>
            <p v-if="selectionError" class="dashcam-error" role="alert">{{ selectionError }}</p>
            <section v-if="exportOpen && selectedClip" id="dashcam-export" class="dashcam-export" aria-label="下载原始录像">
                <label for="export-camera">选择录像视角</label>
                <select id="export-camera" v-model="exportPath" :disabled="exporting"><option v-for="video in selectedClip.videos" :key="video.entry.path" :value="video.entry.path">{{ cameraNames[video.camera] ?? video.camera }}</option></select>
                <button type="button" :disabled="exporting || !exportPath" @click="exportVideo">{{ exporting ? '正在保存…' : '保存原始 MP4' }}</button>
                <p>保存单路原片，不合成四路画面或车辆数据。</p>
            </section>
            <p v-if="exportMessage" class="dashcam-info-note" role="status">{{ exportMessage }}</p>
            <p v-if="exportError" class="dashcam-error" role="alert">{{ exportError }}</p>
            <section v-if="!selectedFolder" class="dashcam-empty">
                <span class="i-mdi-folder-open-outline" aria-hidden="true"></span><h2>选择车机录像文件夹</h2><p>选择 TeslaCam，读取最近、保存和哨兵录像。</p>
                <button type="button" class="dashcam-choose" :disabled="selecting" @click="chooseFolder()">{{ selecting ? '正在加载…' : '选择 TeslaCam 文件夹' }}</button>
            </section>
            <div v-else class="dashcam-workspace">
                <div class="dashcam-preview">
                    <DashcamPlayer :clip="selectedClip" :autoplay="autoplayClip" :loop="loopClip" @playback-active="onPlaybackActive" @duration="(id, seconds) => durations[id] = seconds">
                        <template #default="{ time, playing, seekVersion }"><DashcamTelemetry :clip="selectedClip" :time="time" :playing="playing" :seek-version="seekVersion" :details="detailsOpen" /></template>
                    </DashcamPlayer>
                    <section v-if="selectedClip" v-show="detailsOpen" id="clip-details" class="dashcam-details" aria-label="所选片段的文件与事件信息">
                        <template v-if="detailsOpen">
                            <p class="dashcam-info-note">{{ selectedClip.date }} {{ selectedClip.time }} · {{ selectedClip.folder }} · 文件名时间未推断时区</p>
                            <div class="detail-cameras" aria-label="选择信息摄像头"><button v-for="video in selectedClip.videos" :key="video.entry.path" type="button" :aria-pressed="selectedVideo?.path === video.entry.path" @click="inspectVideo(video.entry)">{{ cameraNames[video.camera] ?? video.camera }}</button></div>
                            <p class="dashcam-filename">{{ selectedVideo?.name }}</p>
                            <p v-if="videoLoading" class="dashcam-info-note" role="status">正在读取视频参数…</p><p v-else-if="videoError" class="dashcam-error" role="alert">{{ videoError }}</p>
                            <dl v-else-if="videoMetadata && selectedVideo" class="dashcam-info-grid">
                                <div><dt>时长</dt><dd>{{ videoMetadata.durationSeconds.toFixed(2) }} 秒</dd></div><div><dt>分辨率</dt><dd>{{ videoMetadata.width }} × {{ videoMetadata.height }}</dd></div><div><dt>编码</dt><dd>{{ videoMetadata.codec }}</dd></div>
                                <div><dt>平均帧率</dt><dd>{{ (videoMetadata.frameRate ?? 0).toFixed(2) }} fps</dd></div><div><dt>文件大小</dt><dd>{{ formatSize(selectedVideo.size) }}</dd></div><div><dt>修改时间</dt><dd>{{ selectedVideo.modifiedAt === null ? '0' : dateFormatter.format(selectedVideo.modifiedAt) }}</dd></div>
                            </dl>
                            <template v-if="eventDetails.length"><h2>录像事件</h2><dl class="dashcam-info-grid"><div v-for="detail in eventDetails" :key="detail.label"><dt>{{ detail.label }}</dt><dd>{{ detail.value }}</dd></div></dl></template>
                            <p v-if="eventError" class="dashcam-error" role="alert">{{ eventError }}</p>
                            <details class="clip-files"><summary>所在文件夹的文件 · {{ selectedFiles.length }}</summary><ul><li v-for="file in selectedFiles" :key="file.path"><span>{{ file.name }}</span><small>{{ formatSize(file.size) }}</small></li></ul></details>
                        </template>
                    </section>
                </div>
                <section class="dashcam-library" :aria-label="`录像片段列表，${rootName === activeCategory ? rootName : `${rootName}/${activeCategory}`}，${clips.length} 个片段`" :aria-busy="loading">
                    <div v-if="loading" class="dashcam-loading" role="status"><p>{{ scanProgress || '正在读取录像目录…' }}</p><div v-for="index in 5" :key="index" class="clip-skeleton" aria-hidden="true"></div></div>
                    <div v-else-if="errorMessage" class="dashcam-message" role="alert"><p>{{ errorMessage }}</p><button type="button" :disabled="selecting" @click="loadRoot">重新读取</button></div>
                    <div v-else-if="!clips.length" class="dashcam-message" role="status"><p>此分类暂无 MP4 录像</p><p class="dashcam-info-note">已读取 {{ activeCategory }} 及其子文件夹。</p></div>
                    <div v-else class="clip-dates">
                        <section v-for="(group, groupIndex) in dates" :key="group.date" class="clip-date">
                            <div class="clip-date-header">
                                <h3>{{ group.date || '文件名无日期' }}</h3>
                                <button v-if="groupIndex === 0 && selectedClip" type="button" class="clip-details-toggle" :aria-label="`文件与事件信息：${selectedClip.date} ${selectedClip.time}`" :title="`文件与事件信息：${selectedClip.date} ${selectedClip.time} · ${selectedClip.folder}`" :aria-expanded="detailsOpen" aria-controls="clip-details" @click="toggleDetails"><span class="i-mdi-information-outline" aria-hidden="true"></span></button>
                            </div>
                            <ul>
                                <li v-for="clip in group.entries" :key="clip.id">
                                    <button type="button" class="clip-row" :class="{ 'is-selected': selectedClip?.id === clip.id }" :aria-pressed="selectedClip?.id === clip.id" :aria-label="`${clip.date} ${clip.time}，${clip.videos.length}路录像，${clip.folder}，时长 ${formatVideoTime(durations[clip.id])}`" :title="`${clip.folder}${durationErrors[clip.id] ? `；时长读取失败：${durationErrors[clip.id]}` : ''}`" @click="chooseClip(clip, true)">
                                        <time>{{ clip.time }}</time><span class="clip-length">{{ formatVideoTime(durations[clip.id]) }}</span><span class="clip-indicator" aria-hidden="true"></span>
                                    </button>
                                </li>
                            </ul>
                        </section>
                    </div>
                    <div class="library-tools">
                        <button type="button" :disabled="selecting || loading || exporting" @click="loadRoot">刷新列表</button>
                        <button type="button" :disabled="selecting || exporting" @click="chooseFolder(true)">更换文件夹</button>
                    </div>
                </section>
            </div>
        </main>
    </div>
</template>

<style scoped>
.dashcam-page { min-height: 100dvh; color: #15171b; background: #fff; color-scheme: light; font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif; font-variant-numeric: tabular-nums; }
.dashcam-header { position: sticky; top: 0; z-index: 10; background: #fff; padding: max(.5rem, env(safe-area-inset-top)) max(.9375rem, env(safe-area-inset-right)) .2rem max(.9375rem, env(safe-area-inset-left)); }
.dashcam-nav { display: flex; justify-content: space-between; align-items: center; min-height: 3.25rem; max-width: 75rem; margin-inline: auto; gap: .3rem; }
.sr-only { position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; border: 0; }
.dashcam-back { display: inline-flex; align-items: center; justify-self: start; min-height: 2.75rem; color: #2489fb; font-size: .875rem; }
.dashcam-back span { font-size: 1.375rem; }
.dashcam-actions { display: flex; align-items: center; justify-self: end; gap: .5rem; }
.dashcam-actions button { display: grid; place-items: center; width: 2rem; min-height: 2rem; border-radius: .375rem; color: #2489fb; background: #edf4fc; font-size: 1.375rem; }
.dashcam-actions svg { width: 1.375rem; height: 1.375rem; }
.dashcam-actions button[aria-pressed=false] { color: #8b9099; background: #f3f3f6; }
.dashcam-export { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: .625rem; padding: .875rem; margin-bottom: .75rem; border-radius: .75rem; background: #f4f3f9; font-size: .75rem; }
.dashcam-export select { min-width: 0; min-height: 2.5rem; padding: .25rem; background: #fff; border-radius: .375rem; }
.dashcam-export button { min-height: 2.5rem; padding: .375rem .625rem; border-radius: .375rem; color: #fff; background: #2489fb; }
.dashcam-export p { grid-column: 1 / -1; color: #767c88; line-height: 1.6; }
.library-tools { display: flex; justify-content: flex-end; gap: 1rem; margin-top: .5rem; font-size: .6875rem; color: #858a95; }
.library-tools button { min-height: 2.5rem; }
.dashcam-content { max-width: 75rem; margin-inline: auto; padding: .2rem max(.9375rem, env(safe-area-inset-right)) max(1.5rem, env(safe-area-inset-bottom)) max(.9375rem, env(safe-area-inset-left)); }
.dashcam-categories { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); padding: .125rem; gap: .125rem; border-radius: .375rem; background: #eeeef1; margin-bottom: .5rem; }
.dashcam-categories button { min-height: 1.625rem; border-radius: .25rem; font-size: .8125rem; line-height: 1.25; color: #666b74; }
.dashcam-categories button.is-active { color: #22252a; background: #fff; box-shadow: 0 1px 3px rgb(54 59 70 / 8%); font-weight: 500; }
.dashcam-workspace { display: grid; grid-template-columns: minmax(0, 1fr); gap: .75rem; align-items: start; }
.dashcam-preview, .dashcam-library { min-width: 0; }
.clip-date-header { display: flex; justify-content: space-between; align-items: center; gap: .5rem; min-height: 1.5rem; margin: 0 .125rem .375rem; }
.clip-date h3 { margin: 0; font-size: .8125rem; font-weight: 500; color: #8b9099; }
.clip-details-toggle { display: grid; place-items: center; flex-shrink: 0; width: 1.5rem; min-height: 1.5rem; border-radius: .25rem; color: #8b9099; font-size: 1rem; }
.clip-details-toggle[aria-expanded=true] { color: #2489fb; background: #edf4fc; }
.clip-date + .clip-date { margin-top: 1.25rem; }
.clip-date ul { display: grid; gap: .25rem; }
.clip-row { display: grid; grid-template-columns: minmax(0, 1fr) auto .5rem; align-items: center; gap: .5rem; width: 100%; min-height: 2rem; padding: .25rem .75rem; border-radius: .375rem; background: #f4f3f9; text-align: left; box-shadow: inset 0 0 0 1px transparent; }
.clip-row time { min-width: 0; font-size: .8125rem; font-weight: 500; overflow-wrap: anywhere; }
.clip-length { color: #999da6; font-size: .75rem; white-space: nowrap; }
.clip-indicator { width: .375rem; height: .375rem; border-radius: 50%; }
.clip-row.is-selected { box-shadow: inset 0 0 0 1px #94c8ef; background: #f3f3f9; }
.clip-row.is-selected .clip-indicator { background: #39bd81; }
.dashcam-empty { display: flex; flex-direction: column; align-items: center; gap: 1rem; text-align: center; padding: 4rem 1rem; }
.dashcam-empty > span { font-size: 3rem; color: #2489fb; }
.dashcam-empty h2 { font-size: 1.125rem; font-weight: 600; }
.dashcam-empty p { font-size: .8125rem; color: #858b96; line-height: 1.6; }
.dashcam-choose { min-height: 2.75rem; border-radius: .5rem; padding: .65rem 1.1rem; color: #fff; background: #2489fb; font-size: .875rem; }
.dashcam-message { padding: 2rem .75rem; color: #767c88; font-size: .8125rem; line-height: 1.7; overflow-wrap: anywhere; text-align: center; }
.dashcam-message button { color: #2489fb; min-height: 2.75rem; margin-top: .5rem; }
.dashcam-loading { display: grid; gap: .25rem; font-size: .75rem; color: #9397a0; }
.clip-skeleton { height: 2rem; background: #f4f3f9; border-radius: .375rem; animation: clip-pulse 1.1s ease-in-out infinite alternate; }
.dashcam-details { margin: .5rem 0 1rem; padding: 1rem; border-radius: .75rem; background: #f6f6f9; }
.dashcam-details h2 { margin-block: 1.2rem .5rem; font-size: .8125rem; font-weight: 600; }
.dashcam-info-note { margin-block: .5rem .75rem; color: #858a95; font-size: .6875rem; line-height: 1.7; overflow-wrap: anywhere; }
.detail-cameras { display: flex; gap: .3rem; flex-wrap: wrap; margin-bottom: .5rem; }
.detail-cameras button { padding: .5rem .75rem; min-height: 2.5rem; border-radius: .4rem; font-size: .75rem; color: #727987; }
.detail-cameras button[aria-pressed=true] { background: #e6effb; color: #2489fb; }
.dashcam-filename { margin-bottom: .75rem; font-size: .6875rem; overflow-wrap: anywhere; }
.dashcam-info-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 1rem .6rem; }
.dashcam-info-grid dt { margin-bottom: .2rem; color: #8c909a; font-size: .625rem; }
.dashcam-info-grid dd { font-size: .75rem; line-height: 1.6; overflow-wrap: anywhere; }
.dashcam-error { color: #b43c32; font-size: .75rem; line-height: 1.7; overflow-wrap: anywhere; margin-block: .75rem; }
.clip-files { margin-top: 1.25rem; font-size: .6875rem; }
.clip-files summary { cursor: pointer; min-height: 2rem; color: #767c88; }
.clip-files li { display: flex; justify-content: space-between; gap: .75rem; padding-block: .4rem; }
.clip-files li span { min-width: 0; overflow-wrap: anywhere; }
.clip-files small { color: #8b9099; white-space: nowrap; }
.dashcam-page button { cursor: pointer; transition: opacity 160ms, background-color 160ms; }
.dashcam-page button:hover:not(:disabled) { opacity: .8; }
.dashcam-page button:active:not(:disabled) { opacity: .6; }
.dashcam-page button:focus-visible, summary:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; }
.dashcam-page button:disabled { cursor: default; opacity: .4; }
@keyframes clip-pulse { to { opacity: .4; } }
@media (min-width: 800px) {
    .dashcam-content, .dashcam-header { padding-left: max(1.5rem, env(safe-area-inset-left)); padding-right: max(1.5rem, env(safe-area-inset-right)); }
    .dashcam-categories { margin-bottom: 1rem; }
    .dashcam-workspace { grid-template-columns: minmax(0, 1.45fr) minmax(15rem, 1fr); gap: 1.5rem; }
    .dashcam-preview { position: sticky; top: calc(max(.5rem, env(safe-area-inset-top)) + 3.7rem); }
    .dashcam-details { max-height: 50dvh; overflow: auto; }
}
@media (max-width: 359px) { .dashcam-header, .dashcam-content { padding-left: max(.75rem, env(safe-area-inset-left)); padding-right: max(.75rem, env(safe-area-inset-right)); } .dashcam-nav h1 { font-size: .875rem; } .dashcam-actions { gap: .375rem; } }
@media (prefers-reduced-motion: reduce) { .dashcam-page button { transition: none; } .clip-skeleton { animation: none; } }
</style>
