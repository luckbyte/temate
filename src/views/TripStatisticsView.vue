<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch, type ShallowRef } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { trip_statistics, type TripStatistics } from '../api/tripRecord';
import TripDataChart from '../components/TripDataChart.vue';

const backIcon = new URL('../assets/trip/record/back.svg', import.meta.url).href;
const evaluationIcon = new URL('../assets/trip/record/evaluation.svg', import.meta.url).href;
const durationIcon = new URL('../assets/trip/record/duration.svg', import.meta.url).href;
const distanceIcon = new URL('../assets/trip/record/distance.svg', import.meta.url).href;
const averageSpeedIcon = new URL('../assets/trip/record/speed_average.svg', import.meta.url).href;
const maxSpeedIcon = new URL('../assets/trip/record/speed_max.svg', import.meta.url).href;
const batteryIcon = new URL('../assets/trip/record/battery_purple.svg', import.meta.url).href;
const energyIcon = new URL('../assets/trip/record/energy.svg', import.meta.url).href;
const efficiencyIcon = new URL('../assets/trip/record/efficiency.svg', import.meta.url).href;
const temperatureIcon = new URL('../assets/trip/record/temperature.svg', import.meta.url).href;
const powerIcon = new URL('../assets/trip/record/power.svg', import.meta.url).href;
const regenerationIcon = new URL('../assets/trip/record/regeneration.svg', import.meta.url).href;
const accelerationIcon = new URL('../assets/trip/record/acceleration.svg', import.meta.url).href;
const scoreIcon = new URL('../assets/trip/record/score.svg', import.meta.url).href;
const elevationIcon = new URL('../assets/trip/record/elevation.svg', import.meta.url).href;
const ratedRangeIcon = new URL('../assets/trip/record/rated_range.svg', import.meta.url).href;
const usedRangeIcon = new URL('../assets/trip/record/range_used.svg', import.meta.url).href;
const achievementIcon = new URL('../assets/trip/record/range_achievement.svg', import.meta.url).href;
const startIcon = new URL('../assets/trip/record/start_green.svg', import.meta.url).href;
const endIcon = new URL('../assets/trip/record/end_blue.svg', import.meta.url).href;
const arrowIcon = new URL('../assets/trip/record/arrow.svg', import.meta.url).href;
const upIcon = new URL('../assets/trip/record/arrow_up.svg', import.meta.url).href;
const downIcon = new URL('../assets/trip/record/arrow_down.svg', import.meta.url).href;

interface Metric {
    label: string;
    icon: string;
    tone: string;
    value: string;
    endValue?: string;
    leadingIcon?: string;
    betweenIcon?: string;
}

const route = useRoute();
const router = useRouter();
const statistics: ShallowRef<TripStatistics | null> = shallowRef(null);
const loading = ref(true);
const errorMessage = ref('');
let requestId = 0;

const formatValue = (value: unknown, digits = 0, unit = '') =>
    value == null ? '—' : `${Number(value).toFixed(digits)}${unit}`;

const usedRange = computed(() => {
    const start = statistics.value?.summary.get('start_range_km');
    const end = statistics.value?.summary.get('end_range_km');
    return start == null || end == null ? null : Number(start) - Number(end);
});
const achievement = computed(() => {
    const distance = statistics.value?.summary.get('distance_km');
    const range: number | null = usedRange.value;
    return distance != null && range != null && range > 0
        ? Number(distance) / range * 100
        : null;
});
const summaryText = computed(() => {
    const data = statistics.value?.summary;
    if (!data) return '';
    return `电量从${formatValue(data.get('% Start'), 0, '%')}到${formatValue(data.get('% End'), 0, '%')}，行驶${formatValue(data.get('distance_km'), 1, ' km')}，平均速度${formatValue(data.get('speed_avg_km'), 1, ' km/h')}，能耗${formatValue(data.get('efficiency'), 1, ' Wh/km')}，消耗电量${formatValue(data.get('consumption_kWh'), 2, ' kWh')}，续航达成率${formatValue(achievement.value, 1, '%')}。`;
});
const metrics = computed((): Metric[] => {
    const data = statistics.value?.summary;
    return [
        { label: '行驶时间', icon: durationIcon, tone: 'blue', value: formatValue(data?.get('duration_min'), 0, '分钟') },
        { label: '行驶距离', icon: distanceIcon, tone: 'green', value: formatValue(data?.get('distance_km'), 1, ' km') },
        { label: '平均速度', icon: averageSpeedIcon, tone: 'orange', value: formatValue(data?.get('speed_avg_km'), 0, ' km/h') },
        { label: '最高速度', icon: maxSpeedIcon, tone: 'red', value: formatValue(data?.get('speed_max_km'), 0, ' km/h') },
        { label: '电池电量', icon: batteryIcon, tone: 'pink', value: formatValue(data?.get('% Start'), 0, '%'), endValue: formatValue(data?.get('% End'), 0, '%'), betweenIcon: arrowIcon },
        { label: '消耗电量', icon: energyIcon, tone: 'yellow', value: formatValue(data?.get('consumption_kWh'), 2, ' kWh') },
        { label: '能耗', icon: efficiencyIcon, tone: 'blue', value: formatValue(data?.get('efficiency'), 1, ' Wh/km') },
        { label: '室外温度', icon: temperatureIcon, tone: 'blue', value: formatValue(data?.get('outside_temp_c'), 1, '°C') },
        { label: '最大功率', icon: powerIcon, tone: 'purple', value: formatValue(data?.get('power_max'), 0, ' kW') },
        { label: '动能回收', icon: regenerationIcon, tone: 'green', value: formatValue(statistics.value?.recovery.get('recovered_kwh'), 2, ' kWh') },
        { label: '急加速/急减速', icon: accelerationIcon, tone: 'pink', value: '—' },
        { label: '驾驶评分', icon: scoreIcon, tone: 'yellow', value: '—' },
        { label: '海拔变化', icon: elevationIcon, tone: 'orange', value: formatValue(statistics.value?.elevation.get('UP')), endValue: formatValue(statistics.value?.elevation.get('DOWN'), 0, ' m'), leadingIcon: upIcon, betweenIcon: downIcon },
        { label: '表显续航变化', icon: ratedRangeIcon, tone: 'purple', value: formatValue(data?.get('start_range_km')), endValue: formatValue(data?.get('end_range_km'), 0, ' km'), betweenIcon: arrowIcon },
        { label: '消耗里程', icon: usedRangeIcon, tone: 'red', value: formatValue(usedRange.value, 1, ' km') },
        { label: '续航达成率', icon: achievementIcon, tone: 'yellow', value: formatValue(achievement.value, 1, '%') },
        { label: '起点', icon: startIcon, tone: 'green', value: String(data?.get('start_address') || '暂无起点地址') },
        { label: '终点', icon: endIcon, tone: 'blue', value: String(data?.get('end_address') || '暂无终点地址') },
    ];
});
const curvePoints = computed(() => statistics.value?.curve.map(point => ({
    time: Number(point.get('time')),
    speed: point.get('speed_kmh') == null ? null : Number(point.get('speed_kmh')),
    power: point.get('power') == null ? null : Number(point.get('power')),
    battery: point.get('battery_level') == null ? null : Number(point.get('battery_level')),
})) ?? []);

const fetchStatistics = async () => {
    const id = ++requestId;
    loading.value = true;
    errorMessage.value = '';
    statistics.value = null;
    try {
        const data = await trip_statistics(String(route.params.id));
        if (id === requestId) statistics.value = data;
    } catch (error) {
        if (id !== requestId) return;
        console.error('Failed to fetch trip statistics:', error);
        errorMessage.value = error instanceof Error && error.message === '无效的行程编号'
            ? error.message
            : '行程数据加载失败，请重试';
    } finally {
        if (id === requestId) loading.value = false;
    }
};

watch(() => route.params.id, fetchStatistics, { immediate: true });
onUnmounted(() => { requestId++; });
</script>

<template>
    <div class="statistics-page bg-white text-[#030305]">
        <header class="statistics-header sticky top-0 z-10 bg-white px-5 pb-2.5">
            <nav class="grid grid-cols-[1fr_auto_1fr] items-center gap-2 min-h-14" aria-label="行程数据统计导航">
                <button type="button" class="statistics-back flex items-center justify-self-start whitespace-nowrap min-h-11 text-sm text-[#2489FB]" aria-label="返回行程记录" @click="router.options.history.state.back === '/trip-record' ? router.back() : router.replace({ name: 'trip-record' })">
                    <img :src="backIcon" class="w-4 h-4" alt="" aria-hidden="true">
                    <span>行程记录</span>
                </button>
                <h1 class="text-base font-normal whitespace-nowrap leading-[22px]">行程数据统计</h1>
            </nav>
        </header>

        <main class="statistics-content px-5" :aria-busy="loading">
            <div v-if="loading" role="status">
                <p class="sr-only">正在加载行程数据…</p>
                <div class="statistics-skeleton h-22 mb-3" aria-hidden="true"></div>
                <div class="statistics-grid grid grid-cols-3 gap-2" aria-hidden="true">
                    <div v-for="index in 18" :key="index" class="statistics-skeleton h-[66px]"></div>
                </div>
                <div class="statistics-skeleton h-40 mt-4" aria-hidden="true"></div>
            </div>
            <div v-else-if="errorMessage" class="statistics-message" role="alert">
                <p>{{ errorMessage }}</p>
                <button type="button" class="statistics-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchStatistics">重新加载</button>
            </div>
            <p v-else-if="!statistics" class="statistics-message" role="status">未找到这条行程记录</p>
            <template v-else>
                <section class="statistics-summary rounded-xl px-3 py-2.5 mb-3" aria-labelledby="trip-summary-title">
                    <h2 id="trip-summary-title" class="flex items-center gap-1 text-xs font-normal leading-4">
                        <img :src="evaluationIcon" class="w-3 h-3" alt="" aria-hidden="true">
                        驾驶数据摘要
                    </h2>
                    <p class="mt-1.5 text-[11px] leading-4 text-[#8C9098]">{{ summaryText }}</p>
                </section>

                <dl class="statistics-grid grid grid-cols-3 gap-2" aria-label="单次行程统计">
                    <div v-for="metric in metrics" :key="metric.label" class="statistics-metric min-w-0" :data-tone="metric.tone">
                        <dt class="statistics-label">
                            <img :src="metric.icon" class="statistics-icon" alt="" aria-hidden="true">
                            {{ metric.label }}
                        </dt>
                        <dd class="statistics-value">
                            <img v-if="metric.leadingIcon" :src="metric.leadingIcon" class="statistics-arrow" alt="上升">
                            <span>{{ metric.value }}</span>
                            <template v-if="'endValue' in metric">
                                <img :src="metric.betweenIcon" class="statistics-arrow" :alt="metric.leadingIcon ? '下降' : '至'">
                                <span>{{ metric.endValue }}</span>
                            </template>
                        </dd>
                    </div>
                </dl>
                <p class="mt-2 text-[10px] leading-4 text-[#8C9098]">急加速/急减速、驾驶评分暂无统计来源。</p>

                <section class="mt-3" aria-labelledby="trip-curve-title">
                    <h2 id="trip-curve-title" class="text-sm font-normal mb-2">数据曲线</h2>
                    <TripDataChart :points="curvePoints" />
                </section>
            </template>
        </main>
    </div>
</template>

<style scoped>
.statistics-page {
    min-height: 100dvh;
    font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif;
    font-variant-numeric: tabular-nums;
    color-scheme: light;
}

.statistics-header {
    padding-top: max(24px, env(safe-area-inset-top));
}

.statistics-content {
    padding-bottom: max(32px, env(safe-area-inset-bottom));
}

.statistics-summary {
    border: 1px solid #f0dfff;
    background-color: #f5f1f8;
}

.statistics-metric {
    min-height: 66px;
    padding: 8px 10px;
    border: 1px solid;
    border-radius: 10px;
    background-color: #f1f0f3;
}

.statistics-metric[data-tone='blue'] { border-color: #d7e7ff; }
.statistics-metric[data-tone='green'] { border-color: #ccebd7; }
.statistics-metric[data-tone='orange'] { border-color: #f9dfca; }
.statistics-metric[data-tone='red'] { border-color: #f8d4d1; }
.statistics-metric[data-tone='pink'] { border-color: #f4d5f8; }
.statistics-metric[data-tone='purple'] { border-color: #e4d9fa; }
.statistics-metric[data-tone='yellow'] { border-color: #f8e7bd; }

.statistics-icon {
    width: 14px;
    height: 14px;
    object-fit: contain;
    margin-bottom: 4px;
}

.statistics-label {
    color: #8c9098;
    font-size: 11px;
    line-height: 14px;
}

.statistics-value {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 3px;
    font-size: 12px;
    line-height: 17px;
    overflow-wrap: anywhere;
}

.statistics-value > span {
    min-width: 0;
}

.statistics-arrow {
    flex-shrink: 0;
    width: 11px;
    height: 11px;
}

.statistics-message {
    padding: 28px 16px;
    border-radius: 11px;
    background-color: #f1f0f3;
    text-align: center;
    color: #666972;
    font-size: 14px;
}

.statistics-back,
.statistics-retry {
    cursor: pointer;
    transition: opacity 160ms ease;
}

.statistics-back:hover,
.statistics-retry:hover { opacity: 0.8; }

.statistics-back:active,
.statistics-retry:active { opacity: 0.6; }

.statistics-back:focus-visible,
.statistics-retry:focus-visible {
    outline: 2px solid #2489fb;
    outline-offset: 3px;
    border-radius: 4px;
}

.statistics-retry {
    background-color: #eff6ff;
}

.statistics-skeleton {
    border-radius: 10px;
    background-color: #f1f0f3;
    animation: statistics-pulse 1.2s ease-in-out infinite alternate;
}

@keyframes statistics-pulse {
    to { opacity: 0.4; }
}

@media (max-width: 359px) {
    .statistics-header,
    .statistics-content { padding-inline: 12px; }
    .statistics-metric { padding-inline: 7px; }
    .statistics-value { font-size: 11px; }
}

@media (min-width: 600px) {
    .statistics-metric { padding: 12px 16px; }
    .statistics-label { font-size: 12px; line-height: 18px; }
    .statistics-value { font-size: 14px; line-height: 20px; }
}

@media (prefers-reduced-motion: reduce) {
    .statistics-skeleton { animation: none; }
    .statistics-back,
    .statistics-retry { transition: none; }
}
</style>
