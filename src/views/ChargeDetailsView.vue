<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch, type ShallowRef } from 'vue';
import { useRoute } from 'vue-router';
import { charge_details, type ChargeDetails } from '../api/chargeRecord';
import ChargeDataChart from '../components/ChargeDataChart.vue';

const backIcon = new URL('../assets/trip/record/back.svg', import.meta.url).href;
const energyIcon = new URL('../assets/trip/record/energy.svg', import.meta.url).href;
const speedIcon = new URL('../assets/trip/charge/speed_max_blue.svg', import.meta.url).href;
const powerIcon = new URL('../assets/trip/record/speed_max.svg', import.meta.url).href;
const rangeIcon = new URL('../assets/trip/charge/range_change.svg', import.meta.url).href;
const batteryIcon = new URL('../assets/trip/record/battery_purple.svg', import.meta.url).href;
const durationIcon = new URL('../assets/trip/charge/duration_indigo.svg', import.meta.url).href;
const arrowIcon = new URL('../assets/trip/record/arrow.svg', import.meta.url).href;

interface ChargeMetric {
    label: string;
    icon: string;
    value: string;
    endValue: string;
}

const route = useRoute();
const details: ShallowRef<ChargeDetails | null> = shallowRef(null);
const loading = ref(true);
const errorMessage = ref('');
let requestId = 0;

const numberValue = (value: unknown): number | null =>
    value == null || !Number.isFinite(Number(value)) ? null : Number(value);
const formatNumber = (value: unknown, digits = 0, suffix = '') => {
    const number = numberValue(value);
    return number === null ? '—' : `${Number(number.toFixed(digits))}${suffix}`;
};
const dateFormatter = new Intl.DateTimeFormat('sv-SE', { year: 'numeric', month: '2-digit', day: '2-digit' });
const timeFormatter = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false });
const timeRange = computed(() => {
    const start = numberValue(details.value?.summary.get('start_date_ts'));
    const end = numberValue(details.value?.summary.get('end_date_ts'));
    const startDate = start === null ? '' : dateFormatter.format(start);
    const endDate = end === null ? '' : dateFormatter.format(end);
    return `${start === null ? '—' : `${startDate} ${timeFormatter.format(start)}`} – ${end === null ? '—' : `${endDate === startDate ? '' : `${endDate} `}${timeFormatter.format(end)}`}`;
});
const curvePoints = computed(() => (details.value?.curve ?? []).map(point => ({
    time: Number(point.get('timestamp')),
    power: numberValue(point.get('charger_power')),
    battery: numberValue(point.get('battery_level')),
    range: numberValue(point.get('range_km')),
})).filter(point => Number.isFinite(point.time)));
const maximumChargeSpeed = computed(() => {
    const points = curvePoints.value;
    let maximum: number | null = null;
    for (let index = 1; index < points.length; index++) {
        const before = points[index - 1];
        const after = points[index];
        if (before.range === null || after.range === null || after.time <= before.time) continue;
        const added = after.range - before.range;
        if (added < 0) continue;
        const speed = added * 3_600_000 / (after.time - before.time);
        maximum = maximum === null ? speed : Math.max(maximum, speed);
    }
    return maximum;
});
const duration = computed(() => {
    const value = numberValue(details.value?.summary.get('duration_min'));
    if (value === null) return '—';
    const minutes = Math.round(value);
    const hours = Math.floor(minutes / 60);
    return hours ? `${hours}h${minutes % 60}m` : `${minutes}m`;
});
const metrics = computed((): ChargeMetric[] => {
    const data = details.value?.summary;
    return [
        { label: '实际充电量', icon: energyIcon, value: formatNumber(data?.get('charge_energy_used'), 2, ' kWh'), endValue: '' },
        { label: '最大充电速度', icon: speedIcon, value: formatNumber(maximumChargeSpeed.value, 1, ' km/h'), endValue: '' },
        { label: '最大功率', icon: powerIcon, value: formatNumber(data?.get('max_charger_power'), 1, ' kW'), endValue: '' },
        { label: '续航变化', icon: rangeIcon, value: formatNumber(data?.get('start_range_km'), 0), endValue: formatNumber(data?.get('end_range_km'), 0, ' km') },
        { label: '电量变化', icon: batteryIcon, value: formatNumber(data?.get('start_battery_level'), 0, '%'), endValue: formatNumber(data?.get('end_battery_level'), 0, '%') },
        { label: '充电时长', icon: durationIcon, value: duration.value, endValue: '' },
    ];
});
const progressPoints = computed(() => {
    const points = curvePoints.value;
    const count = Math.min(7, points.length);
    return Array.from({ length: count }, (_, index) => points[count === 1 ? 0 : Math.round(index * (points.length - 1) / (count - 1))]);
});

const fetchDetails = async () => {
    const request = ++requestId;
    loading.value = true;
    errorMessage.value = '';
    details.value = null;
    try {
        const result = await charge_details(String(route.params.id));
        if (request === requestId) details.value = result;
    } catch (error) {
        if (request !== requestId) return;
        console.error('Failed to fetch charge details:', error);
        errorMessage.value = error instanceof Error && error.message === '无效的充电记录编号'
            ? error.message
            : '充电详情加载失败，请重试';
    } finally {
        if (request === requestId) loading.value = false;
    }
};

watch(() => route.params.id, fetchDetails, { immediate: true });
onUnmounted(() => { requestId++; });
</script>

<template>
    <div class="charge-details-page min-h-screen bg-[#F1F0F3] text-[#030305]">
        <header class="charge-details-header sticky top-0 z-10 bg-[#F1F0F3] px-5 pb-2">
            <nav class="flex items-center min-h-11" aria-label="充电详情导航">
                <RouterLink class="charge-back flex items-center min-h-11 text-sm text-[#2489FB]" :to="{ name: 'charge-record' }">
                    <img :src="backIcon" class="w-4 h-4" alt="" aria-hidden="true">
                    <span>充电记录</span>
                </RouterLink>
            </nav>
            <h1 class="sr-only">充电详情</h1>
        </header>

        <main class="charge-details-content px-5" :aria-busy="loading">
            <div v-if="loading" class="charge-details-sections" role="status">
                <p class="sr-only">正在加载充电详情…</p>
                <section class="detail-card bg-white" aria-hidden="true">
                    <div class="detail-skeleton h-4 w-2/3"></div>
                    <div class="grid grid-cols-2 gap-8 mt-4">
                        <div v-for="index in 2" :key="index">
                            <div class="detail-skeleton h-3 w-16"></div>
                            <div class="detail-skeleton h-5 w-24 mt-2"></div>
                        </div>
                    </div>
                    <div class="detail-skeleton h-[120px] mt-4"></div>
                </section>
                <section class="detail-card bg-white" aria-hidden="true">
                    <div class="detail-skeleton h-5 w-28 mb-3"></div>
                    <div class="grid grid-cols-3 gap-2">
                        <div v-for="index in 6" :key="index" class="detail-skeleton h-[65px]"></div>
                    </div>
                </section>
                <section class="detail-card bg-white" aria-hidden="true"><div class="detail-skeleton h-[100px]"></div></section>
            </div>
            <div v-else-if="errorMessage" class="detail-card bg-white text-center" role="alert">
                <p class="text-sm text-[#71757C]">{{ errorMessage }}</p>
                <button type="button" class="detail-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchDetails">重新加载</button>
            </div>
            <p v-else-if="!details" class="detail-card bg-white py-8 text-center text-sm text-[#71757C]" role="status">未找到这条充电记录</p>
            <div v-else class="charge-details-sections">
                <section class="detail-card charge-overview bg-white" aria-label="充电概览">
                    <p class="charge-detail-time">{{ timeRange }}</p>
                    <dl class="charge-totals">
                        <div>
                            <dt>充入电量</dt>
                            <dd>{{ formatNumber(details.summary.get('charge_energy_added'), 1, ' kWh') }}</dd>
                        </div>
                        <div>
                            <dt>充入里程</dt>
                            <dd>{{ formatNumber(details.summary.get('range_added_km'), 1, ' km') }}</dd>
                        </div>
                    </dl>
                    <ChargeDataChart :points="curvePoints" />
                </section>

                <section class="detail-card bg-white" aria-labelledby="charge-process-title">
                    <h2 id="charge-process-title" class="detail-section-title">充电过程数据</h2>
                    <dl class="charge-process-grid">
                        <div v-for="metric in metrics" :key="metric.label" class="charge-process-metric">
                            <dt>
                                <img :src="metric.icon" class="process-icon" alt="" aria-hidden="true">
                                <span>{{ metric.label }}</span>
                            </dt>
                            <dd class="process-value">
                                <span>{{ metric.value }}</span>
                                <template v-if="metric.endValue">
                                    <img :src="arrowIcon" class="process-arrow" alt="至">
                                    <span>{{ metric.endValue }}</span>
                                </template>
                            </dd>
                        </div>
                    </dl>
                    <p class="charge-speed-note">充电速度按相邻续航采样计算。</p>
                </section>

                <section class="detail-card bg-white" aria-labelledby="charge-progress-title">
                    <h2 id="charge-progress-title" class="detail-section-title">充电进程</h2>
                    <ol v-if="progressPoints.length" class="charge-progress">
                        <li v-for="(point, index) in progressPoints" :key="`${point.time}-${index}`" class="charge-progress-step">
                            <time :datetime="new Date(point.time).toISOString()">{{ timeFormatter.format(point.time) }}</time>
                            <span class="progress-marker" aria-hidden="true"></span>
                            <span class="progress-stem" aria-hidden="true"></span>
                            <span class="progress-power">{{ formatNumber(point.power, 1, ' kW') }}</span>
                            <span class="progress-battery">{{ formatNumber(point.battery, 0, '%') }}</span>
                        </li>
                    </ol>
                    <p v-else class="progress-empty" role="status">暂无充电进程采样</p>
                </section>
            </div>
        </main>
    </div>
</template>

<style scoped>
.charge-details-page {
    min-height: 100dvh;
    font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif;
    font-variant-numeric: tabular-nums;
    color-scheme: light;
}

.charge-details-header { padding-top: max(24px, env(safe-area-inset-top)); }
.charge-details-content { padding-bottom: max(32px, env(safe-area-inset-bottom)); }
.charge-details-sections { display: grid; gap: 8px; }
.detail-card { min-width: 0; padding: 15px; border-radius: 11px; }
.charge-detail-time { color: #71757c; font-size: 12px; line-height: 18px; overflow-wrap: anywhere; }
.charge-totals { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 20px; margin-block: 13px 16px; }
.charge-totals > div { position: relative; min-width: 0; }
.charge-totals > div + div::before { content: ''; position: absolute; left: -18px; top: 7px; height: 20px; width: 1px; background: #dedee1; }
.charge-totals dt { color: #71757c; font-size: 12px; line-height: 18px; }
.charge-totals dd { margin-top: 3px; font-size: 16px; line-height: 23px; overflow-wrap: anywhere; }
.detail-section-title { margin-bottom: 10px; font-size: 15px; font-weight: 400; line-height: 22px; }
.charge-process-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 7px; }
.charge-process-metric { min-width: 0; padding: 8px 9px; border-radius: 9px; box-shadow: 0 1px 4px rgb(35 43 59 / 9%); }
.charge-process-metric dt { color: #71757c; font-size: 11px; line-height: 17px; }
.process-icon { display: block; width: 15px; height: 15px; margin-bottom: 5px; object-fit: contain; }
.process-value { display: flex; flex-wrap: wrap; align-items: center; gap: 0 3px; margin-top: 1px; font-size: 12px; line-height: 18px; overflow-wrap: anywhere; }
.process-arrow { width: 12px; height: 12px; flex-shrink: 0; }
.charge-speed-note { margin-top: 8px; color: #92969e; font-size: 9px; line-height: 14px; }
.charge-progress { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); gap: 4px; padding-top: 6px; }
.charge-progress-step { display: flex; min-width: 0; flex-direction: column; align-items: center; color: #71757c; font-size: 10px; line-height: 14px; text-align: center; }
.charge-progress-step time { white-space: nowrap; }
.progress-marker { width: 15px; height: 15px; margin-top: 5px; border: 4px solid #d5e8ff; border-radius: 50%; background: #2489fb; box-sizing: border-box; }
.progress-stem { width: 1px; height: 24px; background: #d5e8ff; }
.progress-power { margin-top: 3px; overflow-wrap: anywhere; }
.progress-battery { color: #18c355; overflow-wrap: anywhere; }
.progress-empty { padding: 22px 0; color: #92969e; font-size: 12px; text-align: center; }
.charge-back, .detail-retry { transition: opacity 160ms ease; }
.charge-back:hover, .detail-retry:hover { opacity: 0.8; }
.charge-back:active, .detail-retry:active { opacity: 0.6; }
.charge-back:focus-visible, .detail-retry:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; border-radius: 4px; }
.detail-retry { cursor: pointer; background: #eff6ff; }
.detail-skeleton { border-radius: 5px; background: #eff0f3; animation: detail-pulse 1.2s ease-in-out infinite alternate; }
@keyframes detail-pulse { to { opacity: 0.4; } }
@media (max-width: 359px) {
    .charge-details-header, .charge-details-content { padding-inline: 12px; }
    .detail-card { padding: 12px; }
    .charge-process-metric { padding-inline: 7px; }
    .charge-process-metric dt { font-size: 10px; }
    .process-value { font-size: 11px; gap: 0 2px; }
    .charge-progress { gap: 2px; }
    .charge-progress-step { font-size: 9px; }
}
@media (min-width: 600px) {
    .detail-card { padding: 18px 20px; }
    .charge-detail-time, .charge-totals dt { font-size: 14px; line-height: 20px; }
    .charge-totals dd { font-size: 20px; line-height: 26px; }
    .detail-section-title { font-size: 16px; }
    .charge-process-metric { padding: 12px; }
    .charge-process-metric dt { font-size: 12px; line-height: 18px; }
    .process-value { font-size: 14px; line-height: 20px; }
    .charge-progress-step { font-size: 12px; line-height: 18px; }
}
@media (min-width: 600px) and (max-height: 800px) {
    .charge-details-header { padding-top: max(12px, env(safe-area-inset-top)); }
    .charge-details-content { padding-bottom: max(12px, env(safe-area-inset-bottom)); }
    .detail-card { padding-block: 10px; }
    .charge-totals { margin-block: 8px 10px; }
    .detail-section-title { margin-bottom: 8px; }
    .charge-process-metric { padding-block: 8px; }
    .process-icon { margin-bottom: 3px; }
    .progress-stem { height: 18px; }
}
@media (prefers-reduced-motion: reduce) {
    .detail-skeleton { animation: none; }
    .charge-back, .detail-retry { transition: none; }
}
</style>
