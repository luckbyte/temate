<script setup lang="ts">
import { computed, onUnmounted, ref, watch, type Ref } from 'vue';
import { read_usb_file } from '../api/usb';
import type { DashcamClip, DashcamVideo } from '../utils/dashcamLibrary';
import { createDashcamTelemetryReader, type TeslaTelemetry } from '../utils/dashcamMetadata';

const props = defineProps<{ clip: DashcamClip | null; time: number; details?: boolean; playing?: boolean; seekVersion?: number }>();
const sample: Ref<TeslaTelemetry | null> = ref(null);
const status = ref<'loading' | 'available' | 'not-found' | 'unsupported' | 'error'>('loading');
const errorMessage = ref('');
const expanded = ref(true);
type TelemetryReader = Awaited<ReturnType<typeof createDashcamTelemetryReader>>;
type TelemetryResult = Awaited<ReturnType<TelemetryReader['readAt']>>;
let reader: TelemetryReader | null = null;
let buffered: { position: number; result: TelemetryResult }[] = [];
let lastReadBucket = -1;
let timeline = 0;
let generation = 0;
let pending = false;
let processing = false;
let failed = false;
let disposed = false;
const telemetry = computed((): TeslaTelemetry | null => {
    const data: TeslaTelemetry | null = sample.value;
    if (!data) return null;
    return data.sampleTimeSeconds <= props.time && props.time - data.sampleTimeSeconds <= 0.25 ? data : null;
});
const gear = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    return data ? ['P', 'D', 'R', 'N'][data.gear] ?? '?' : 'P';
});
const assistance = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    return data ? ['', 'FSD', 'AP'][data.autopilotState] ?? '' : '';
});
const assistanceLabel = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    return data ? ['手动驾驶', '自动 FSD 驾驶', '自动 AP 驾驶'][data.autopilotState] ?? `未知 (${data.autopilotState})` : '';
});
// Percent, degrees and vehicle-axis labels follow the reference UI; the schema leaves these conventions unspecified.
const pedal = computed(() => telemetry.value?.acceleratorPedalPosition ?? 0);
const steering = computed(() => telemetry.value?.steeringWheelAngle ?? 0);
const stationary = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    return data !== null && data.speedMps === 0 && pedal.value === 0;
});
const brakeLabel = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    return data ? data.brakeApplied ? '已踩下' : stationary.value ? '静止（按车速和油门推断）' : '未踩下' : '无数据';
});
const formatSpeed = (digits: number) => Number(((telemetry.value?.speedMps ?? 0) * 3.6).toFixed(digits)).toFixed(digits);
const turnSignal = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    if (!data) return '0';
    if (data.blinkerLeft && data.blinkerRight) return '左右';
    if (data.blinkerLeft) return '左';
    if (data.blinkerRight) return '右';
    return '关闭';
});
const acceleration = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    if (!data) return null;
    const magnitude = Math.hypot(data.accelerationX, data.accelerationY);
    const scale = 18 / Math.max(5, magnitude);
    return {
        x: 20 + data.accelerationX * scale,
        y: 20 - data.accelerationY * scale,
        angle: Math.atan2(-data.accelerationY, data.accelerationX) * 180 / Math.PI,
        moving: magnitude > 0.01,
    };
});
const clock = computed(() => {
    const clip = props.clip;
    if (!clip || !clip.date || !/^\d{2}:\d{2}:\d{2}$/.test(clip.time)) return '0';
    const start = Date.parse(`${clip.date}T${clip.time}Z`);
    if (!Number.isFinite(start)) return '0';
    return new Date(start + Math.floor(props.time) * 1000).toISOString().slice(0, 19).replace('T', ' ').replace(/-/g, '/');
});
const message = computed(() => {
    if (telemetry.value) return '';
    if (status.value === 'error' || status.value === 'unsupported') return errorMessage.value;
    return '';
});
const metrics = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    return [
        { label: '挡位', value: data ? ['P', 'D', 'R', 'N'][data.gear] ?? `未知 (${data.gear})` : 'P' },
        { label: '车速', value: `${formatSpeed(1)} km/h` },
        ...(!data || pedal.value > 0 ? [{ label: '油门', value: `${pedal.value.toFixed(1)}%` }] : []),
        ...(data?.brakeApplied ? [{ label: '制动', value: '已踩下' }] : []),
        { label: '方向盘角度', value: `${steering.value.toFixed(1)}°` },
        ...(data && data.autopilotState !== 0 ? [{ label: '驾驶模式', value: assistanceLabel.value }] : []),
        ...(data && turnSignal.value !== '关闭' ? [{ label: '转向灯', value: turnSignal.value }] : []),
        { label: '横向加速度 Ax', value: `${(data?.accelerationX ?? 0).toFixed(2)} m/s²` },
        { label: '前后加速度 Ay', value: `${(data?.accelerationY ?? 0).toFixed(2)} m/s²` },
        { label: '垂直加速度 Az', value: `${(data?.accelerationZ ?? 0).toFixed(2)} m/s²` },
    ];
});
const sampleMetrics = computed(() => {
    const data: TeslaTelemetry | null = telemetry.value;
    return [
        { label: '加速踏板原始值', value: data ? data.acceleratorPedalPosition.toFixed(2) : '0' },
        { label: '制动', value: data ? data.brakeApplied ? '已踩下' : '未踩下' : '0' },
        { label: '左转向灯', value: data ? data.blinkerLeft ? '开启' : '关闭' : '0' },
        { label: '右转向灯', value: data ? data.blinkerRight ? '开启' : '关闭' : '0' },
        { label: '航向', value: data ? `${data.heading.toFixed(1)}°` : '0' },
        { label: '纬度', value: data ? data.latitude.toFixed(6) : '0' },
        { label: '经度', value: data ? data.longitude.toFixed(6) : '0' },
        { label: '采样位置', value: data ? `${data.sampleTimeSeconds.toFixed(3)} 秒` : '0' },
        { label: '帧序号', value: data?.frameSequence ?? '0' },
        { label: '格式版本', value: data ? String(data.version) : '0' },
    ];
});
const publish = (result: TelemetryResult) => {
    sample.value = result.telemetry;
    status.value = result.status;
    errorMessage.value = result.error ?? '';
};
const consumeBuffered = () => {
    let next: typeof buffered[number] | undefined;
    while (buffered.length && buffered[0].position <= props.time) next = buffered.shift();
    if (next && props.time - next.position <= 0.25) publish(next.result);
};
const update = async () => {
    pending = true;
    if (processing || disposed) return;
    processing = true;
    try {
        while (pending && !disposed) {
            pending = false;
            const current = generation;
            const playback = timeline;
            const clip: DashcamClip | null = props.clip;
            if (!clip || failed) continue;
            try {
                if (!reader) {
                    const entry = (clip.videos.find((video: DashcamVideo): boolean => video.camera === 'front') ?? clip.videos[0]).entry;
                    if (entry.size === null) throw new Error('无法获取视频大小，请刷新列表或重新选择文件夹。');
                    const loaded = await createDashcamTelemetryReader(async (offset, length) => {
                        if (current !== generation || disposed) throw new Error('读取已取消');
                        const bytes = await read_usb_file(entry.path, offset, length);
                        if (current !== generation || disposed) throw new Error('读取已取消');
                        return bytes;
                    }, entry.size);
                    if (current !== generation || disposed) continue;
                    reader = loaded;
                }
                if (playback !== timeline) continue;
                consumeBuffered();
                const bucket = Math.floor(props.time * 10);
                const ahead = lastReadBucket >= bucket;
                const targetBucket = ahead ? lastReadBucket + 1 : bucket;
                const position = ahead ? targetBucket / 10 : props.time;
                if (ahead && (!props.playing || buffered.length >= 6 || position > props.time + 0.5 || position >= reader.metadata.durationSeconds)) continue;
                const result = await reader.readAt(position);
                if (current !== generation || playback !== timeline || disposed) continue;
                lastReadBucket = targetBucket;
                if (position > props.time) buffered.push({ position, result });
                else if (props.time - position <= 0.25) publish(result);
                if (props.playing && result.status !== 'error' && result.status !== 'unsupported') pending = true;
            } catch (error) {
                if (current !== generation || playback !== timeline || disposed) continue;
                sample.value = null;
                status.value = 'error';
                errorMessage.value = error instanceof Error ? error.message : String(error);
                failed = true;
            }
        }
    } finally {
        processing = false;
    }
};
watch(() => props.clip?.id, () => {
    generation++;
    reader = null;
    buffered = [];
    lastReadBucket = -1;
    sample.value = null;
    status.value = 'loading';
    errorMessage.value = '';
    failed = false;
    void update();
}, { immediate: true });
watch(() => [props.time, props.seekVersion] as const, ([time, seek], [previous, previousSeek]) => {
    const jumped = seek !== previousSeek || time < previous || time - previous > 0.25;
    if (jumped) {
        timeline++;
        buffered = [];
        lastReadBucket = -1;
    }
    // Buffered results keep their original sample times and never appear ahead of playback.
    consumeBuffered();
    if (Math.floor(time * 10) !== Math.floor(previous * 10) || jumped) void update();
});
watch(() => props.playing, playing => { if (playing) void update(); });
onUnmounted(() => { disposed = true; generation++; reader = null; buffered = []; sample.value = null; });
</script>

<template>
    <section v-if="clip" class="telemetry-card" aria-label="当前位置的车辆数据">
        <div class="telemetry-top">
            <time title="文件名时间加播放进度，未推断时区">{{ clock }}</time>
            <div class="driving-state">
                <span class="turn-signal turn-signal-left" :class="{ 'is-on': telemetry?.blinkerLeft }" role="img" :aria-label="`左转向灯：${telemetry ? telemetry.blinkerLeft ? '开启' : '关闭' : '无数据'}`">
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M10 6.2C10 5.3 9.3 5 8.7 5.6L3 11.3C2.6 11.7 2.6 12.3 3 12.7L8.7 18.4C9.3 19 10 18.7 10 17.8V15H19.5C20.3 15 21 14.3 21 13.5V10.5C21 9.7 20.3 9 19.5 9H10Z" /></svg>
                </span>
                <span class="turn-signal turn-signal-right" :class="{ 'is-on': telemetry?.blinkerRight }" role="img" :aria-label="`右转向灯：${telemetry ? telemetry.blinkerRight ? '开启' : '关闭' : '无数据'}`">
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M14 6.2C14 5.3 14.7 5 15.3 5.6L21 11.3C21.4 11.7 21.4 12.3 21 12.7L15.3 18.4C14.7 19 14 18.7 14 17.8V15H4.5C3.7 15 3 14.3 3 13.5V10.5C3 9.7 3.7 9 4.5 9H14Z" /></svg>
                </span>
                <span v-if="assistance" class="assistance-state is-on" :title="assistanceLabel" :aria-label="`辅助驾驶：${assistanceLabel}`">{{ assistance }}</span>
                <span class="gear-state" :class="{ 'is-drive': gear === 'D' }" :aria-label="`挡位：${gear}`">{{ gear }}</span>
            </div>
        </div>
        <div class="telemetry-main">
            <p class="vehicle-speed" aria-label="车速"><strong>{{ formatSpeed(0) }}</strong><span>km/h</span></p>
            <div class="vehicle-inputs" :class="{ 'is-unavailable': !telemetry }">
                <span class="brake-state i-mdi-car-brake-alert" :class="{ 'is-on': telemetry?.brakeApplied || stationary }" :title="`制动：${brakeLabel}`" role="img" :aria-label="`制动：${brakeLabel}`"></span>
                <span class="input-disc pedal-state" :class="{ 'is-on': pedal > 0 }" :title="`油门：${pedal.toFixed(1)}%`" role="img" :aria-label="`油门：${pedal.toFixed(1)}%`">{{ pedal.toFixed(0) }}%</span>
                <span class="steering-state" :style="{ transform: `rotate(${steering}deg)` }" :title="`方向盘角度：${steering.toFixed(1)}°`" role="img" :aria-label="`方向盘角度：${steering.toFixed(1)}°`">
                    <svg viewBox="0 0 48 48" aria-hidden="true"><path fill="currentColor" fill-rule="evenodd" d="M24 2a22 22 0 1 0 0 44 22 22 0 0 0 0-44ZM8 16C10.9 9.9 17 6 24 6s13.1 3.9 16 10H8Zm20 8a4 4 0 1 0-8 0 4 4 0 0 0 8 0ZM8.4 26.8c-1.6 1-.3 6.2 3.1 9.9 2.2 2.5 4.8 3.4 6.2 2s-.5-5.5-3.3-8.7c-2.5-2.9-4.5-4.2-6-3.2Zm31.2 0c1.6 1 .3 6.2-3.1 9.9-2.2 2.5-4.8 3.4-6.2 2s.5-5.5 3.3-8.7c2.5-2.9 4.5-4.2 6-3.2Z" /></svg>
                </span>
                <svg class="acceleration-gauge" viewBox="0 0 40 40" role="img" :aria-label="telemetry ? `加速度 X ${telemetry.accelerationX.toFixed(2)}，Y ${telemetry.accelerationY.toFixed(2)} 米每二次方秒` : '加速度无数据'">
                    <title>加速度 X/Y 投影，外圈为 5 m/s²，超出量程显示在边缘</title>
                    <circle class="gauge-guide" cx="20" cy="20" r="18" />
                    <path class="gauge-guide" d="M 2 20 H 38 M 20 2 V 38" />
                    <g v-if="acceleration" class="gauge-vector">
                        <line v-if="acceleration.moving" x1="20" y1="20" :x2="acceleration.x" :y2="acceleration.y" />
                        <path v-if="acceleration.moving" d="M -3 -2.5 L 0 0 L -3 2.5" :transform="`translate(${acceleration.x} ${acceleration.y}) rotate(${acceleration.angle})`" />
                        <circle v-else cx="20" cy="20" r="1.5" />
                    </g>
                    <text v-else class="gauge-empty" x="20" y="23">0</text>
                </svg>
            </div>
        </div>
        <div class="telemetry-bottom">
            <p class="telemetry-message" :title="message" role="status">{{ message }}</p>
            <button type="button" :aria-expanded="expanded" aria-controls="telemetry-details" @click="expanded = !expanded">{{ expanded ? '收起详细数据' : '展开详细数据' }}<span :class="expanded ? 'i-mdi-chevron-down' : 'i-mdi-chevron-right'" aria-hidden="true"></span></button>
        </div>
        <div v-if="expanded" id="telemetry-details">
            <dl class="telemetry-metrics primary-metrics"><div v-for="metric in metrics" :key="metric.label"><dt>{{ metric.label }}：</dt><dd>{{ metric.value }}</dd></div></dl>
            <details v-if="details" :key="clip.id" class="sample-details">
                <summary>更多采样信息</summary>
                <dl class="telemetry-metrics"><div v-for="metric in sampleMetrics" :key="metric.label"><dt>{{ metric.label }}：</dt><dd>{{ metric.value }}</dd></div></dl>
                <p class="telemetry-note">缺失数值以 0 占位，挡位默认 P，制动图标默认灰色。时间为文件名时间加播放进度，未推断时区。油门百分比、方向盘角度和加速度轴标签沿用参考页面约定；X/Y 图表外圈为 5 m/s²。</p>
            </details>
        </div>
    </section>
</template>

<style scoped>
.telemetry-card { margin-top: .7rem; padding: .85rem .85rem .6rem; color: #f8f8fa; background: #4c4b4e; border: 1px solid #5c5b5e; border-radius: .875rem; box-shadow: 0 .45rem 1rem rgb(44 44 48 / 10%); font-variant-numeric: tabular-nums; }
.telemetry-top { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .35rem .6rem; }
.telemetry-top time { color: #e0e0e3; font-size: .6875rem; letter-spacing: .01em; white-space: nowrap; }
.driving-state { display: flex; align-items: center; gap: .3rem; margin-left: auto; }
.turn-signal { display: inline-flex; flex-shrink: 0; width: .875rem; height: .875rem; color: #89888d; }
.turn-signal svg { width: 100%; height: 100%; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
.turn-signal.is-on { color: #61d584; }
.assistance-state, .gear-state { display: grid; place-items: center; min-height: 1.125rem; min-width: 1.25rem; padding-inline: .35rem; border-radius: 1rem; background: #6e6d71; font-size: .625rem; line-height: 1.4; }
.assistance-state.is-on { background: #168ee6; }
.gear-state.is-drive { background: #36a95b; }
.telemetry-main { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: .5rem .75rem; min-height: 4rem; padding-block: .75rem; }
.vehicle-speed { display: flex; align-items: baseline; gap: .25rem; margin: 0; font-size: clamp(1.35rem, 5.7vw, 1.75rem); font-weight: 500; line-height: 1; letter-spacing: -.035em; white-space: nowrap; }
.vehicle-speed strong { min-width: 3ch; font-size: inherit; font-weight: inherit; }
.vehicle-speed > span { letter-spacing: -.045em; }
.vehicle-inputs { --input-size: 1.875rem; display: flex; align-items: center; gap: .7rem; min-width: 0; margin-left: auto; }
.brake-state, .pedal-state, .steering-state, .acceleration-gauge { flex-shrink: 0; width: var(--input-size); height: var(--input-size); }
.input-disc { display: grid; place-items: center; border-radius: 50%; background: #828185; color: #fff; }
/* Compensate for the brake glyph's smaller inner circle. */
.brake-state { color: #9c9ba1; transform: scale(1.2); }
.brake-state.is-on { color: #ed5b56; }
.pedal-state { font-size: .625rem; font-weight: 600; }
.pedal-state.is-on { background: #168ee6; }
.steering-state { display: inline-flex; color: #fff; transform-origin: center; }
.steering-state svg { width: 100%; height: 100%; }
.vehicle-inputs.is-unavailable .input-disc, .vehicle-inputs.is-unavailable .steering-state { color: #bab9bf; }
.acceleration-gauge { overflow: visible; }
.gauge-guide { fill: none; stroke: #8b8b90; stroke-width: .85; }
.gauge-vector { fill: none; stroke: #279eff; stroke-width: 1.75; stroke-linecap: round; stroke-linejoin: round; }
.gauge-vector circle { fill: #279eff; stroke: none; }
.gauge-empty { fill: #c0c0c5; font-size: 10px; text-anchor: middle; }
.telemetry-bottom { display: flex; align-items: center; justify-content: space-between; gap: .5rem; border-top: 1px solid #5c5b5e; }
.telemetry-bottom button { display: inline-flex; align-items: center; flex-shrink: 0; gap: .3rem; min-height: 2rem; color: #d8d8dc; font-size: .625rem; cursor: pointer; transition: color 160ms; }
.telemetry-bottom button:hover { color: #fff; }
.telemetry-bottom button:active { color: #a5cfff; }
.telemetry-bottom button:focus-visible, .sample-details summary:focus-visible { outline: 2px solid #8ac3ff; outline-offset: 2px; }
.telemetry-bottom button span { font-size: .9375rem; }
.telemetry-message { min-width: 0; margin: 0; color: #d0d0d5; font-size: .6875rem; line-height: 1.6; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.telemetry-metrics { display: grid; align-content: start; gap: .1rem; margin: 0; padding-bottom: .35rem; }
.telemetry-metrics > div { display: flex; flex-wrap: wrap; column-gap: .2rem; color: #dedee2; font-size: .75rem; line-height: 1.65; }
.telemetry-metrics dt, .telemetry-metrics dd { margin: 0; }
.telemetry-metrics dd { min-width: 0; overflow-wrap: anywhere; }
.sample-details summary { width: fit-content; min-height: 1.8rem; margin-left: auto; color: #bcbcc3; font-size: .625rem; line-height: 1.8rem; cursor: pointer; }
.sample-details[open] .telemetry-metrics { padding-top: .3rem; }
.telemetry-note { margin: .25rem 0 .65rem; color: #bcbcc3; font-size: .625rem; line-height: 1.7; }
@media (max-width: 359px) {
    .telemetry-card { padding-inline: .7rem; }
    .vehicle-inputs { --input-size: 1.625rem; gap: .45rem; }
    .telemetry-main { gap: .4rem; }
    .vehicle-speed { font-size: 1.3rem; }
}
@media (prefers-reduced-motion: reduce) { .telemetry-bottom button { transition: none; } }
</style>
