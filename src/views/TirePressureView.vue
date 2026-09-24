<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef, type ShallowRef } from 'vue';
import { useRouter } from 'vue-router';
import { tire_pressure_records } from '../api/tirePressure';

const backIcon = new URL('../assets/trip/record/back.svg', import.meta.url).href;
const historyIcon = new URL('../assets/trip/tire/history.svg', import.meta.url).href;
const tireIcon = new URL('../assets/home/tyre.svg', import.meta.url).href;
const warningIcon = new URL('../assets/trip/tire/warning.svg', import.meta.url).href;

type WheelKey = 'front_left' | 'front_right' | 'rear_left' | 'rear_right';
interface TireSample {
    id: string;
    date: string;
    time: string;
    datetime: string | undefined;
    pressures: Record<WheelKey, number | null>;
}
const wheels: { key: WheelKey; label: string }[] = [
    { key: 'front_left', label: '左前' },
    { key: 'front_right', label: '右前' },
    { key: 'rear_left', label: '左后' },
    { key: 'rear_right', label: '右后' },
];
const tips = [
    '定期检查胎压，至少每月一次。',
    '按照车门标牌建议保持胎压，有助于安全、操控性和续航表现。',
    '在轮胎冷却状态下检查胎压，以获得准确读数。',
    '胎压不均会影响车辆操控性，并导致轮胎不均匀磨损。',
    '胎压过低会增加能耗并减少续航里程。',
];
const router = useRouter();
const samples: ShallowRef<TireSample[]> = shallowRef([]);
const loading = ref(true);
const errorMessage = ref('');
const dateFormatter = new Intl.DateTimeFormat('sv-SE', { year: 'numeric', month: '2-digit', day: '2-digit' });
const timeFormatter = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false });
let requestId = 0;

const numberValue = (value: unknown): number | null =>
    value == null || !Number.isFinite(Number(value)) ? null : Number(value);
const formatPressure = (value: number | null) => value === null ? '—' : value.toFixed(1);
const latest = computed((): TireSample | undefined => samples.value[0]);
const currentWheels = computed(() => wheels.map(wheel => {
    const value = latest.value?.pressures[wheel.key] ?? null;
    return { ...wheel, value: formatPressure(value), psi: value === null ? '—' : (value * 14.5037738).toFixed(0), available: value !== null };
}));
const history = computed(() => samples.value.map((sample, index) => {
    const previous = samples.value[index + 1];
    const readings = wheels.map(wheel => {
        const value = sample.pressures[wheel.key];
        const previousValue = previous?.pressures[wheel.key] ?? null;
        const delta = value === null || previousValue === null ? null :
            Math.round((Number(value.toFixed(1)) - Number(previousValue.toFixed(1))) * 10) / 10;
        const direction = delta === null || delta === 0 ? 'steady' : delta > 0 ? 'up' : 'down';
        return {
            ...wheel, value: formatPressure(value), delta, direction,
            change: delta === null ? '—' : delta === 0 ? '持平' : `${delta > 0 ? '↑' : '↓'} ${Math.abs(delta).toFixed(1)}`,
            changeLabel: delta === null ? '无对比数据' : delta === 0 ? '胎压持平' : `${delta > 0 ? '上升' : '下降'} ${Math.abs(delta).toFixed(1)} bar`,
        };
    });
    const changed = readings.filter(reading => reading.delta !== null && reading.delta !== 0);
    const hasRise = changed.some(reading => reading.direction === 'up');
    const hasDrop = changed.some(reading => reading.direction === 'down');
    return {
        ...sample,
        readings: changed.length ? changed : readings,
        direction: hasDrop && !hasRise ? 'down' : hasRise ? 'up' : 'steady',
        note: !previous ? '无更早采样可对比' : hasRise && hasDrop ? '较上次采样有升有降' :
            readings.some(reading => reading.delta === null) ? '部分数据缺失，无法完整对比' : changed.length ? '' : '较上次采样无变化',
    };
}));

const fetchPressure = async () => {
    const request = ++requestId;
    loading.value = true;
    errorMessage.value = '';
    try {
        const records = await tire_pressure_records();
        if (request !== requestId) return;
        samples.value = records.map(record => {
            const timestamp = numberValue(record.get('date_ts'));
            const date = timestamp === null ? null : new Date(timestamp);
            const validDate = date && Number.isFinite(date.getTime()) ? date : null;
            return {
                id: String(record.get('drive_id')),
                date: validDate ? dateFormatter.format(validDate) : '—',
                time: validDate ? timeFormatter.format(validDate) : '—',
                datetime: validDate?.toISOString(),
                pressures: {
                    front_left: numberValue(record.get('front_left')),
                    front_right: numberValue(record.get('front_right')),
                    rear_left: numberValue(record.get('rear_left')),
                    rear_right: numberValue(record.get('rear_right')),
                },
            };
        });
    } catch (error) {
        if (request !== requestId) return;
        console.error('Failed to fetch tire pressure:', error);
        errorMessage.value = '胎压数据加载失败，请重试';
    } finally {
        if (request === requestId) loading.value = false;
    }
};

onMounted(fetchPressure);
onUnmounted(() => { requestId++; });
</script>

<template>
    <div class="tire-page min-h-screen bg-[#F1F0F3] text-[#030305]">
        <header class="tire-header sticky top-0 z-10 bg-[#F1F0F3] px-5 pb-2">
            <nav class="grid grid-cols-[1fr_auto_1fr] items-center gap-2 min-h-14" aria-label="胎压状态导航">
                <button type="button" class="flex items-center justify-self-start whitespace-nowrap min-h-11 text-sm text-[#2489FB]" aria-label="返回上一页" @click="router.back()">
                    <img :src="backIcon" class="w-4 h-4" alt="" aria-hidden="true">
                    <span>Temate</span>
                </button>
                <h1 class="text-base font-normal whitespace-nowrap">胎压状态</h1>
            </nav>
        </header>

        <main class="tire-content px-5" :aria-busy="loading">
            <div v-if="loading" class="tire-layout" role="status">
                <p class="sr-only">正在加载胎压数据…</p>
                <div class="tire-card" aria-hidden="true">
                    <div class="tire-skeleton h-5 w-36 mb-5"></div>
                    <div v-for="index in 3" :key="index" class="mb-5">
                        <div class="tire-skeleton h-8 w-20 mb-3"></div>
                        <div class="tire-skeleton h-24 ml-12"></div>
                    </div>
                </div>
                <div class="tire-card" aria-hidden="true">
                    <div class="tire-skeleton h-5 w-28 mb-5"></div>
                    <div v-for="index in 4" :key="index" class="tire-skeleton h-6 mb-4"></div>
                </div>
            </div>
            <div v-else-if="errorMessage" class="tire-card text-center" role="alert">
                <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                <button type="button" class="tire-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchPressure">重新加载</button>
            </div>
            <div v-else class="tire-layout">
                <section class="tire-card" aria-labelledby="tire-history-title">
                    <h2 id="tire-history-title" class="tire-section-title"><img :src="historyIcon" alt="" aria-hidden="true">胎压变化历史</h2>
                    <p class="tire-caption">最近30天 · 最近3次行程 · 单位 bar</p>
                    <p class="tire-caption">每次行程取第5个完整采样，变化量与上一次行程采样对比。</p>
                    <p v-if="!history.length" class="tire-empty" role="status">暂无胎压记录</p>
                    <ol v-else class="tire-timeline">
                        <li v-for="record in history" :key="record.id" class="tire-record" :class="`is-${record.direction}`">
                            <time class="tire-stamp" :datetime="record.datetime"><span>{{ record.date }}</span><span>{{ record.time }}</span></time>
                            <div class="tire-event">
                                <p v-if="record.note" class="tire-event-note">{{ record.note }}</p>
                                <dl class="tire-readings">
                                    <div v-for="reading in record.readings" :key="reading.key" class="tire-reading">
                                        <dt>{{ reading.label }}</dt>
                                        <dd class="tire-reading-value">{{ reading.value }} <small>bar</small></dd>
                                        <dd class="tire-delta" :class="`is-${reading.direction}`" :aria-label="reading.changeLabel">{{ reading.change }}</dd>
                                    </div>
                                </dl>
                            </div>
                        </li>
                    </ol>
                </section>

                <div class="tire-sidebar">
                    <section class="tire-card" aria-labelledby="tire-status-title">
                        <header class="flex items-center justify-between gap-3">
                            <h2 id="tire-status-title" class="tire-section-title"><img :src="tireIcon" alt="" aria-hidden="true">胎压状态</h2>
                            <span class="tire-badge">{{ latest ? '行程采样' : '暂无采样' }}</span>
                        </header>
                        <p v-if="latest" class="tire-caption">采样时间：{{ latest.date }} {{ latest.time }}</p>
                        <dl class="tire-current">
                            <div v-for="wheel in currentWheels" :key="wheel.key" class="tire-current-row">
                                <dt>{{ wheel.label }}</dt>
                                <dd class="tire-current-value">{{ wheel.value }} <small>bar</small></dd>
                                <dd class="tire-psi">({{ wheel.psi }} psi)</dd>
                                <dd class="tire-badge tire-sample-badge" :class="{ 'is-missing': !wheel.available }">{{ wheel.available ? '已采样' : '缺数据' }}</dd>
                            </div>
                        </dl>
                        <p class="tire-caption">非实时数据，请以车内胎压提示和车门标牌为准。</p>
                    </section>
                    <section class="tire-card" aria-labelledby="tire-tips-title">
                        <h2 id="tire-tips-title" class="tire-section-title"><img :src="warningIcon" alt="" aria-hidden="true">胎压监测</h2>
                        <ul class="tire-tips"><li v-for="tip in tips" :key="tip">{{ tip }}</li></ul>
                        <p class="tire-caption">胎压会随温度和行驶状态变化，仅凭采样差值无法判断是否扎胎。</p>
                    </section>
                </div>
            </div>
        </main>
    </div>
</template>

<style scoped>
.tire-page { min-height: 100dvh; font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif; font-variant-numeric: tabular-nums; color-scheme: light; }
.tire-header { padding-top: max(24px, env(safe-area-inset-top)); }
.tire-content { max-width: 1200px; margin-inline: auto; padding-bottom: max(32px, env(safe-area-inset-bottom)); }
.tire-layout, .tire-sidebar { display: grid; gap: 12px; align-items: start; }
.tire-card { min-width: 0; padding: 16px; border-radius: 13px; background: #fff; }
.tire-section-title { display: flex; align-items: center; gap: 5px; font-size: 15px; font-weight: 400; line-height: 22px; }
.tire-section-title img { width: 18px; height: 18px; object-fit: contain; flex-shrink: 0; }
.tire-caption { margin-top: 8px; color: #8c9098; font-size: 11px; line-height: 17px; }
.tire-caption + .tire-caption { margin-top: 2px; }
.tire-timeline { margin-top: 15px; }
.tire-record { position: relative; display: grid; grid-template-columns: 48px minmax(0, 1fr); gap: 4px 12px; padding-bottom: 18px; --timeline-color: #b5bbc4; }
.tire-record.is-up { --timeline-color: #2489fb; }
.tire-record.is-down { --timeline-color: #ff9500; }
.tire-record::before { content: ''; position: absolute; top: 49px; bottom: -2px; left: 23px; width: 1px; background: var(--timeline-color); opacity: 0.5; }
.tire-record::after { content: ''; position: absolute; top: 41px; left: 18px; width: 11px; height: 11px; border: 2px solid var(--timeline-color); border-radius: 50%; background: white; }
.tire-record:last-child { padding-bottom: 0; }
.tire-record:last-child::before { bottom: 0; }
.tire-stamp { grid-column: 1 / -1; display: flex; flex-direction: column; color: #8c9098; font-size: 12px; line-height: 17px; }
.tire-event { grid-column: 2; padding: 10px 12px; border: 1px solid #e4e7ec; border-radius: 9px; background: #f8f9fb; }
.is-up > .tire-event { border-color: #a1ceff; background: #f4f9ff; }
.is-down > .tire-event { border-color: #ffd8a0; background: #fffaf3; }
.tire-event-note { margin-bottom: 7px; color: #8c9098; font-size: 10px; line-height: 15px; }
.tire-readings { display: grid; gap: 10px; }
.tire-reading { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; align-items: center; gap: 8px; font-size: 13px; line-height: 20px; }
.tire-reading dt, .tire-reading-value small { color: #8c9098; font-size: 12px; }
.tire-reading-value { white-space: nowrap; }
.tire-delta { min-width: 36px; padding: 1px 5px; border-radius: 4px; background: #e9edf2; color: #777e89; font-size: 11px; text-align: center; white-space: nowrap; }
.tire-delta.is-up { background: #ddedff; color: #2489fb; }
.tire-delta.is-down { background: #ffedd5; color: #e78200; }
.tire-current { display: grid; gap: 13px; margin-block: 17px; }
.tire-current-row { display: grid; grid-template-columns: minmax(0, 1fr) auto auto auto; align-items: center; gap: 9px; font-size: 14px; line-height: 22px; }
.tire-current-value { color: #2489fb; white-space: nowrap; }
.tire-current-value small { font-size: inherit; }
.tire-psi { color: #8c9098; font-size: 11px; white-space: nowrap; }
.tire-badge { flex-shrink: 0; padding: 2px 6px; border-radius: 4px; background: #ddedff; color: #2489fb; font-size: 11px; line-height: 17px; white-space: nowrap; }
.tire-sample-badge { background: #2489fb; color: white; }
.tire-sample-badge.is-missing { color: #777e89; background: #eef0f3; }
.tire-tips { display: grid; gap: 5px; margin-top: 16px; padding-left: 18px; list-style: disc; font-size: 14px; line-height: 23px; }
.tire-tips li::marker { color: #ff9500; }
.tire-empty { padding-block: 32px; color: #8c9098; font-size: 13px; text-align: center; }
.tire-page button { cursor: pointer; transition: opacity 160ms ease, background-color 160ms ease; }
.tire-page button:hover { opacity: 0.8; }
.tire-page button:active { opacity: 0.6; }
.tire-page button:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; }
.tire-retry { background: #eff6ff; }
.tire-skeleton { border-radius: 5px; background: #eff0f3; animation: tire-pulse 1.2s ease-in-out infinite alternate; }
@keyframes tire-pulse { to { opacity: 0.4; } }
@media (max-width: 359px) {
    .tire-header, .tire-content { padding-inline: 12px; }
    .tire-card { padding: 13px; }
    .tire-record { grid-template-columns: 34px minmax(0, 1fr); column-gap: 8px; }
    .tire-record::before { left: 16px; }
    .tire-record::after { left: 11px; }
    .tire-event { padding-inline: 9px; }
    .tire-reading, .tire-current-row { column-gap: 6px; }
    .tire-current-row { font-size: 13px; }
}
@media (min-width: 800px) {
    .tire-layout { grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr); gap: 16px; }
    .tire-sidebar { gap: 16px; }
    .tire-card { padding: 20px; }
    .tire-section-title { font-size: 16px; }
    .tire-reading, .tire-current-row { font-size: 15px; }
}
@media (prefers-reduced-motion: reduce) {
    .tire-skeleton { animation: none; }
    .tire-page button { transition: none; }
}
</style>
