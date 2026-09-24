<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef } from 'vue';
import { useRouter } from 'vue-router';
import { park_records } from '../api/parkRecord';

const backIcon = new URL('../assets/trip/record/back.svg', import.meta.url).href;
const locationIcon = new URL('../assets/trip/park/location.svg', import.meta.url).href;
const batteryIcon = new URL('../assets/trip/record/battery.svg', import.meta.url).href;
const rangeIcon = new URL('../assets/trip/record/consumption.svg', import.meta.url).href;
const energyIcon = new URL('../assets/trip/charge/energy_list.svg', import.meta.url).href;
const arrowIcon = new URL('../assets/trip/record/arrow.svg', import.meta.url).href;

interface ParkRecord {
    id: string;
    startTime: string;
    endTime: string;
    isOngoing: boolean;
    power: string;
    duration: string;
    sleepRatio: string;
    sleepIncomplete: boolean;
    location: string;
    batteryStart: string;
    batteryEnd: string;
    rangeStart: string;
    rangeEnd: string;
    consumption: string;
}

const router = useRouter();
const parks = shallowRef<ParkRecord[]>([]);
const loading = ref(true);
const errorMessage = ref('');
const finished = ref(false);
const pageSize = 20;
const dateFormatter = new Intl.DateTimeFormat('sv-SE', { year: 'numeric', month: '2-digit', day: '2-digit' });
const timeFormatter = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false });
let requestId = 0;
let fetching = false;

const numberValue = (value: unknown): number | null =>
    value == null || !Number.isFinite(Number(value)) ? null : Number(value);

const formatNumber = (value: unknown, digits = 0, suffix = '') => {
    const number = numberValue(value);
    return number === null ? '—' : `${number.toFixed(digits)}${suffix}`;
};

const fetchParks = async () => {
    if (fetching || finished.value) return;
    fetching = true;
    const request = ++requestId;
    loading.value = true;
    errorMessage.value = '';
    try {
        const records = await park_records(parks.value.length, pageSize);
        if (request !== requestId) return;
        parks.value = parks.value.concat(records.map(record => {
            const startTimestamp = numberValue(record.get('start_date_ts'));
            const endTimestamp = numberValue(record.get('end_date_ts'));
            const start = startTimestamp === null ? null : new Date(startTimestamp);
            const end = endTimestamp === null ? null : new Date(endTimestamp);
            const startDate = start && Number.isFinite(start.getTime()) ? dateFormatter.format(start) : '';
            const endDate = end && Number.isFinite(end.getTime()) ? dateFormatter.format(end) : '';
            const minutes = numberValue(record.get('duration_min'));
            let duration = '—';
            if (minutes !== null) {
                const totalMinutes = Math.round(minutes);
                const days = Math.floor(totalMinutes / 1440);
                const hours = Math.floor(totalMinutes % 1440 / 60);
                const remainingMinutes = totalMinutes % 60;
                duration = totalMinutes === 0 && minutes > 0 ? '不足1分钟' :
                    `${days ? `${days}天` : ''}${hours ? `${hours}小时` : ''}${remainingMinutes || totalMinutes === 0 ? `${remainingMinutes}分钟` : ''}`;
            }
            return {
                id: String(record.get('id')),
                startTime: start && startDate ? `${startDate} ${timeFormatter.format(start)}` : '—',
                endTime: end && endDate ? `${endDate === startDate ? '' : `${endDate} `}${timeFormatter.format(end)}` : '—',
                isOngoing: record.get('is_ongoing') === true,
                power: formatNumber(record.get('power_w'), 1, ' W'),
                duration,
                sleepRatio: formatNumber(record.get('sleep_ratio'), 1, '%'),
                sleepIncomplete: record.get('sleep_incomplete') === true,
                location: String(record.get('address') || '暂无停车地址'),
                batteryStart: formatNumber(record.get('start_battery_level'), 0, '%'),
                batteryEnd: formatNumber(record.get('end_battery_level'), 0, '%'),
                rangeStart: formatNumber(record.get('start_range_km'), 0),
                rangeEnd: formatNumber(record.get('end_range_km'), 0, ' km'),
                consumption: formatNumber(record.get('consumption_kwh'), 2, ' 度'),
            };
        }));
        finished.value = records.length < pageSize;
    } catch (error) {
        if (request !== requestId) return;
        console.error('Failed to fetch park records:', error);
        errorMessage.value = '停车记录加载失败，请重试';
    } finally {
        fetching = false;
        if (request === requestId) loading.value = false;
    }
};

onMounted(fetchParks);
onUnmounted(() => { requestId++; });
</script>

<template>
    <div class="park-page min-h-screen bg-[#F1F0F3] text-[#030305]">
        <header class="park-header sticky top-0 z-10 bg-[#F1F0F3] px-5 pb-2">
            <nav class="grid grid-cols-[1fr_auto_1fr] items-center gap-2 min-h-14" aria-label="停车记录导航">
                <button type="button" class="park-back flex items-center justify-self-start whitespace-nowrap min-h-11 text-sm text-[#2489FB]" aria-label="返回上一页" @click="router.back()">
                    <img :src="backIcon" class="w-4 h-4" alt="" aria-hidden="true">
                    <span>Temate</span>
                </button>
                <h1 class="text-base font-normal whitespace-nowrap leading-[22px]">停车记录</h1>
            </nav>
        </header>

        <main class="park-content px-5" aria-label="停车记录列表" :aria-busy="loading">
            <div v-if="loading && !parks.length" role="status">
                <p class="sr-only">正在加载停车记录…</p>
                <div class="park-list" aria-hidden="true">
                    <div v-for="index in 4" :key="index" class="park-card bg-white">
                        <div class="flex items-center justify-between gap-4">
                            <div class="park-skeleton h-4 w-2/3"></div>
                            <div class="park-skeleton h-6 w-20 rounded-full"></div>
                        </div>
                        <div class="park-skeleton h-3 w-1/2 mt-2"></div>
                        <div class="park-skeleton h-3 w-16 mt-4"></div>
                        <div class="park-skeleton h-4 w-3/4 mt-2"></div>
                        <div class="grid grid-cols-3 gap-4 mt-5">
                            <div v-for="metric in 3" :key="metric">
                                <div class="park-skeleton h-3 w-14"></div>
                                <div class="park-skeleton h-4 w-full mt-2"></div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
            <div v-else-if="errorMessage && !parks.length" class="park-card bg-white text-center" role="alert">
                <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                <button type="button" class="park-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchParks">重新加载</button>
            </div>
            <p v-else-if="!parks.length" class="park-card bg-white py-8 text-center text-sm text-[#8C9098]" role="status">暂无停车记录</p>
            <van-list v-else v-model:loading="loading" :finished="finished" :disabled="!!errorMessage" @load="fetchParks">
                <ol class="park-list">
                    <li v-for="park in parks" :key="park.id">
                        <article class="park-card bg-white">
                            <header class="park-card-header">
                                <h2 class="park-time"><span>{{ park.startTime }}</span><span>至 {{ park.endTime }}</span></h2>
                                <span class="park-power" :aria-label="`平均耗电功率 ${park.power}`" title="停车期间的平均耗电功率">功率{{ park.power }}</span>
                            </header>
                            <p class="park-meta"><span v-if="park.isOngoing" class="text-[#2489FB]">停车中 · </span>{{ park.duration }} · 休眠占比{{ park.sleepRatio }}</p>
                            <div class="park-location">
                                <p class="park-location-label"><img :src="locationIcon" alt="" aria-hidden="true"><span>停车位置</span></p>
                                <p class="park-address">{{ park.location }}</p>
                            </div>
                            <dl class="park-metrics">
                                <div class="min-w-0">
                                    <dt class="park-label"><img :src="batteryIcon" alt="" aria-hidden="true"><span>电池变化</span></dt>
                                    <dd class="park-value park-change">
                                        <span>{{ park.batteryStart }}</span><img :src="arrowIcon" alt="至"><span>{{ park.batteryEnd }}</span>
                                    </dd>
                                </div>
                                <div class="min-w-0">
                                    <dt class="park-label"><img :src="rangeIcon" alt="" aria-hidden="true"><span>表显续航</span></dt>
                                    <dd class="park-value park-change">
                                        <span>{{ park.rangeStart }}</span><img :src="arrowIcon" alt="至"><span>{{ park.rangeEnd }}</span>
                                    </dd>
                                </div>
                                <div class="min-w-0">
                                    <dt class="park-label"><img :src="energyIcon" alt="" aria-hidden="true"><span>消耗电量</span></dt>
                                    <dd class="park-value">{{ park.consumption }}</dd>
                                </div>
                            </dl>
                            <p v-if="park.sleepIncomplete" class="park-sample-note">状态记录不完整，休眠占比仅含已记录部分</p>
                            <p v-if="park.isOngoing" class="park-sample-note">数据截至上述结束时间的最近采样</p>
                        </article>
                    </li>
                </ol>
                <div v-if="errorMessage" class="park-card bg-white text-center mt-2" role="alert">
                    <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                    <button type="button" class="park-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchParks">重新加载</button>
                </div>
                <template #finished><p role="status">没有更多记录了</p></template>
                <template #loading><p role="status">正在加载更多…</p></template>
            </van-list>
        </main>
    </div>
</template>

<style scoped>
.park-page {
    min-height: 100dvh;
    font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif;
    font-variant-numeric: tabular-nums;
    color-scheme: light;
}
.park-header { padding-top: max(24px, env(safe-area-inset-top)); }
.park-content { padding-bottom: max(32px, env(safe-area-inset-bottom)); }
.park-list { display: grid; gap: 9px; }
.park-card { padding: 10px 15px 12px; border-radius: 11px; }
.park-card-header { display: flex; flex-wrap: wrap; align-items: flex-start; justify-content: space-between; gap: 8px; }
.park-time { display: flex; flex: 1 1 145px; flex-wrap: wrap; column-gap: 3px; min-width: 0; padding-top: 4px; font-size: 12px; font-weight: 400; line-height: 18px; }
.park-time span { white-space: nowrap; }
.park-power { flex-shrink: 0; padding: 4px 8px; border-radius: 20px; background-color: #2489fb; color: white; font-size: 12px; line-height: 19px; }
.park-meta { margin-top: 3px; padding-bottom: 6px; border-bottom: 1px solid #e5e5e5; color: #8c9098; font-size: 11px; line-height: 16px; }
.park-location { padding-block: 8px; }
.park-location-label { display: flex; align-items: center; gap: 3px; color: #8c9098; font-size: 11px; line-height: 16px; }
.park-location-label img { width: 12px; height: 12px; object-fit: contain; }
.park-address { margin-top: 3px; font-size: 12px; line-height: 18px; overflow-wrap: anywhere; }
.park-metrics { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.23fr) auto; gap: 8px; padding-top: 10px; border-top: 1px solid #e5e5e5; }
.park-label { display: flex; align-items: center; gap: 3px; color: #8c9098; font-size: 11px; line-height: 16px; }
.park-label img { width: 12px; height: 12px; object-fit: contain; flex-shrink: 0; }
.park-value { margin-top: 4px; font-size: 12px; line-height: 18px; overflow-wrap: anywhere; }
.park-change { display: flex; flex-wrap: wrap; align-items: center; gap: 3px; }
.park-change img { width: 13px; height: 13px; flex-shrink: 0; }
.park-sample-note { margin-top: 8px; color: #8c9098; font-size: 10px; line-height: 15px; }
.park-page button { cursor: pointer; transition: opacity 160ms ease, background-color 160ms ease; }
.park-page button:hover { opacity: 0.8; }
.park-page button:active { opacity: 0.6; }
.park-page button:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; }
.park-retry { background-color: #eff6ff; }
.park-skeleton { border-radius: 4px; background-color: #eff0f3; animation: park-pulse 1.2s ease-in-out infinite alternate; }
@keyframes park-pulse { to { opacity: 0.4; } }
@media (max-width: 359px) {
    .park-header, .park-content { padding-inline: 12px; }
    .park-card { padding-inline: 12px; }
    .park-metrics { gap: 6px; }
    .park-label { font-size: 10px; }
    .park-value { font-size: 11px; }
}
@media (min-width: 600px) {
    .park-card { padding: 16px 20px; }
    .park-time, .park-address, .park-value { font-size: 14px; line-height: 20px; }
    .park-power, .park-meta, .park-label, .park-location-label { font-size: 12px; line-height: 18px; }
    .park-location { padding-block: 14px; }
}
@media (prefers-reduced-motion: reduce) {
    .park-skeleton { animation: none; }
    .park-page button { transition: none; }
}
</style>
