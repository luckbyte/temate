<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { useRouter } from 'vue-router';
import { trip_records } from '../api/tripRecord';
import backIcon from '../assets/trip/record/back.svg';
import startIcon from '../assets/trip/record/start.svg';
import endIcon from '../assets/trip/record/end.svg';
import beaconIcon from '../assets/trip/record/beacon.svg';
import batteryIcon from '../assets/trip/record/battery.svg';
import rangeIcon from '../assets/trip/record/range.svg';
import consumptionIcon from '../assets/trip/record/consumption.svg';
import arrowIcon from '../assets/trip/record/arrow.svg';

interface TripRecord {
    id: number;
    timeRange: string;
    distance: string;
    avgSpeed: string;
    duration: string;
    startAddr: string;
    endAddr: string;
    batteryStart: string;
    batteryEnd: string;
    rangeStart: string;
    rangeEnd: string;
    consumption: string;
}

const router = useRouter();
const trips = ref<TripRecord[]>([]);
const loading = ref(true);
const errorMessage = ref('');
const finished = ref(false);
const pageSize = 20;
const dateFormatter = new Intl.DateTimeFormat('sv-SE', { year: 'numeric', month: '2-digit', day: '2-digit' });
const timeFormatter = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false });
let requestId = 0;
let fetching = false;

const formatNumber = (value: number | string | null | undefined, digits = 0, suffix = '') =>
    value == null ? '—' : `${Number(value).toFixed(digits)}${suffix}`;

const fetchTrips = async () => {
    if (fetching || finished.value) return;
    fetching = true;
    const request = ++requestId;
    loading.value = true;
    errorMessage.value = '';

    try {
        const records = await trip_records(trips.value.length, pageSize);
        if (request !== requestId) return;
        trips.value = trips.value.concat(records.map(record => {
            const start = new Date(Number(record.get('start_date_ts')));
            const endTimestamp = record.get('end_date_ts');
            const end = endTimestamp == null ? null : new Date(Number(endTimestamp));
            const startDate = dateFormatter.format(start);
            const endDate = end ? dateFormatter.format(end) : null;
            const endTime = end ? `${endDate === startDate ? '' : `${endDate} `}${timeFormatter.format(end)}` : '—';

            return {
                id: Number(record.get('drive_id')),
                timeRange: `${startDate} ${timeFormatter.format(start)} 至 ${endTime}`,
                distance: formatNumber(record.get('distance_km'), 1, ' km'),
                avgSpeed: formatNumber(record.get('speed_avg_km'), 0, 'km/h'),
                duration: formatNumber(record.get('duration_min'), 0, '分钟'),
                startAddr: record.get('start_address') || '暂无起点地址',
                endAddr: record.get('end_address') || '暂无终点地址',
                batteryStart: formatNumber(record.get('% Start'), 0, '%'),
                batteryEnd: formatNumber(record.get('% End'), 0, '%'),
                rangeStart: formatNumber(record.get('start_range_km')),
                rangeEnd: formatNumber(record.get('end_range_km'), 0, ' km'),
                consumption: formatNumber(record.get('efficiency'), 1, ' Wh/km'),
            };
        }));
        finished.value = records.length < pageSize;
    } catch (error) {
        if (request !== requestId) return;
        console.error('Failed to fetch trip records:', error);
        errorMessage.value = '行程记录加载失败，请重试';
    } finally {
        fetching = false;
        if (request === requestId) loading.value = false;
    }
};

onMounted(fetchTrips);
onUnmounted(() => { requestId++; });
</script>

<template>
    <div class="record-page min-h-screen bg-[#F1F0F3] text-[#030305]">
        <header class="record-header sticky top-0 z-10 bg-[#F1F0F3] px-5 pb-2">
            <nav class="grid grid-cols-[1fr_auto_1fr] items-center gap-2 min-h-14" aria-label="行程记录导航">
                <button type="button" class="record-back flex items-center justify-self-start whitespace-nowrap min-h-11 text-sm text-[#2489FB]" aria-label="返回首页" @click="router.options.history.state.back === '/' ? router.back() : router.replace({ name: 'home' })">
                    <img :src="backIcon" class="w-4 h-4" alt="" aria-hidden="true">
                    <span>Temate</span>
                </button>
                <h1 class="text-base font-normal whitespace-nowrap leading-[22px]">行程记录</h1>
            </nav>
        </header>

        <main class="record-content px-5" aria-label="行程记录列表" :aria-busy="loading">
            <div v-if="loading && !trips.length" role="status">
                <p class="sr-only">正在加载行程记录…</p>
                <div class="flex flex-col gap-2" aria-hidden="true">
                    <div v-for="index in 3" :key="index" class="record-card bg-white">
                        <div class="flex items-center justify-between gap-2">
                            <div class="record-skeleton h-4 w-1/2"></div>
                            <div class="record-skeleton h-[27px] w-16 rounded-full"></div>
                        </div>
                        <div class="record-skeleton h-3 w-24 mt-1"></div>
                        <div class="record-route my-2">
                            <div>
                                <div class="record-skeleton h-3 w-8"></div>
                                <div class="record-skeleton h-8 w-full mt-2"></div>
                            </div>
                            <div></div>
                            <div>
                                <div class="record-skeleton h-3 w-8"></div>
                                <div class="record-skeleton h-8 w-full mt-2"></div>
                            </div>
                        </div>
                        <div class="grid grid-cols-3 gap-4">
                            <div v-for="metric in 3" :key="metric">
                                <div class="record-skeleton h-3 w-8"></div>
                                <div class="record-skeleton h-4 w-full mt-2"></div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
            <div v-else-if="errorMessage && !trips.length" class="rounded-xl bg-white p-5 text-center" role="alert">
                <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                <button type="button" class="record-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchTrips">重新加载</button>
            </div>
            <p v-else-if="trips.length === 0" class="rounded-xl bg-white px-5 py-8 text-center text-sm text-[#8C9098]" role="status">暂无行程记录</p>
            <van-list v-else v-model:loading="loading" :finished="finished" :disabled="!!errorMessage" @load="fetchTrips">
                <ol class="flex flex-col gap-2">
                    <li v-for="trip in trips" :key="trip.id">
                        <RouterLink class="record-card record-link block bg-white" :to="{ name: 'trip-statistics', params: { id: trip.id } }" :aria-label="`查看 ${trip.timeRange} 的行程数据统计`">
                            <header class="flex items-start justify-between gap-2 pb-2">
                                <div class="min-w-0">
                                    <h2 :id="`trip-${trip.id}-title`" class="record-time flex items-center min-h-[27px] text-xs font-normal leading-[18px]">{{ trip.timeRange }}</h2>
                                    <p class="text-[11px] leading-4 text-[#8C9098]">{{ trip.avgSpeed }} · {{ trip.duration }}</p>
                                </div>
                                <p class="shrink-0 rounded-full bg-[#2489FB] px-[11px] py-[3px] text-sm leading-[21px] text-white">{{ trip.distance }}</p>
                            </header>

                            <div class="record-route">
                                <div class="min-w-0">
                                    <p class="record-label">
                                        <img :src="startIcon" class="w-[11px] h-[11px] shrink-0" alt="" aria-hidden="true">
                                        <span>起点</span>
                                    </p>
                                    <p class="record-address">{{ trip.startAddr }}</p>
                                </div>
                                <img :src="beaconIcon" class="w-[14px] h-[14px] self-center" alt="" aria-hidden="true">
                                <div class="min-w-0">
                                    <p class="record-label">
                                        <img :src="endIcon" class="w-[11px] h-[11px] shrink-0" alt="" aria-hidden="true">
                                        <span>终点</span>
                                    </p>
                                    <p class="record-address">{{ trip.endAddr }}</p>
                                </div>
                            </div>

                            <dl class="record-metrics grid gap-x-2 pt-2.5">
                                <div class="min-w-0">
                                    <dt class="record-label">
                                        <img :src="batteryIcon" class="w-[13px] h-[7px] shrink-0" alt="" aria-hidden="true">
                                        <span>电量</span>
                                    </dt>
                                    <dd class="record-value flex flex-wrap items-center gap-x-1">
                                        <span>{{ trip.batteryStart }}</span>
                                        <img :src="arrowIcon" class="w-[13px] h-[13px] shrink-0" alt="至">
                                        <span>{{ trip.batteryEnd }}</span>
                                    </dd>
                                </div>
                                <div class="min-w-0">
                                    <dt class="record-label">
                                        <img :src="rangeIcon" class="w-3 h-3 shrink-0" alt="" aria-hidden="true">
                                        <span>续航</span>
                                    </dt>
                                    <dd class="record-value flex flex-wrap items-center gap-x-1">
                                        <span>{{ trip.rangeStart }}</span>
                                        <img :src="arrowIcon" class="w-[13px] h-[13px] shrink-0" alt="至">
                                        <span>{{ trip.rangeEnd }}</span>
                                    </dd>
                                </div>
                                <div class="min-w-0">
                                    <dt class="record-label">
                                        <img :src="consumptionIcon" class="w-3 h-3 shrink-0" alt="" aria-hidden="true">
                                        <span>能耗</span>
                                    </dt>
                                    <dd class="record-value">{{ trip.consumption }}</dd>
                                </div>
                            </dl>
                        </RouterLink>
                    </li>
                </ol>
                <div v-if="errorMessage" class="rounded-xl bg-white p-5 text-center mt-2" role="alert">
                    <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                    <button type="button" class="record-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchTrips">重新加载</button>
                </div>
                <template #finished><p role="status">没有更多记录了</p></template>
                <template #loading><p role="status">正在加载更多…</p></template>
            </van-list>
        </main>
    </div>
</template>

<style scoped>
.record-page {
    min-height: 100dvh;
    font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif;
    font-variant-numeric: tabular-nums;
    color-scheme: light;
}

.record-header {
    padding-top: max(24px, env(safe-area-inset-top));
}

.record-content {
    padding-bottom: max(32px, env(safe-area-inset-bottom));
}

.record-card {
    padding: 10px 15px;
    border-radius: 11px;
}

.record-link {
    color: inherit;
    text-decoration: none;
    transition: background-color 160ms ease, opacity 160ms ease;
}

.record-link:hover {
    background-color: #fbfcff;
}

.record-link:active {
    opacity: 0.7;
}

.record-link:focus-visible {
    outline: 2px solid #2489fb;
    outline-offset: 3px;
}

.record-route {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 14px minmax(0, 1fr);
    gap: 10px;
    padding-block: 10px;
    border-block: 1px solid #f4f4f6;
}

.record-label {
    display: flex;
    align-items: center;
    gap: 3px;
    color: #8c9098;
    font-size: 11px;
    line-height: 16px;
}

.record-address {
    margin-top: 3px;
    font-size: 12px;
    line-height: 16px;
    overflow-wrap: anywhere;
}

.record-metrics {
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr) auto;
}

.record-value {
    margin-top: 3px;
    font-size: 12px;
    line-height: 18px;
    overflow-wrap: anywhere;
}

.record-page button {
    cursor: pointer;
    transition: opacity 160ms ease;
}

.record-page button:hover {
    opacity: 0.8;
}

.record-page button:active {
    opacity: 0.6;
}

.record-page button:focus-visible {
    outline: 2px solid #2489fb;
    outline-offset: 3px;
    border-radius: 4px;
}

.record-retry {
    background-color: #eff6ff;
}

.record-skeleton {
    border-radius: 4px;
    background-color: #eff0f3;
    animation: record-pulse 1.2s ease-in-out infinite alternate;
}

@keyframes record-pulse {
    to { opacity: 0.4; }
}

@media (max-width: 359px) {
    .record-header,
    .record-content {
        padding-inline: 12px;
    }

    .record-card {
        padding-inline: 12px;
    }

    .record-route {
        column-gap: 8px;
    }
}

@media (min-width: 600px) {
    .record-card {
        padding: 14px 20px;
    }

    .record-metrics {
        grid-template-columns: repeat(3, minmax(0, 1fr));
    }

    .record-time,
    .record-address,
    .record-value {
        font-size: 14px;
        line-height: 20px;
    }

    .record-label {
        font-size: 12px;
        line-height: 18px;
    }
}

@media (prefers-reduced-motion: reduce) {
    .record-page button,
    .record-link { transition: none; }
    .record-skeleton { animation: none; }
}
</style>
