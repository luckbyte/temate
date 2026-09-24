<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef } from 'vue';
import { useRouter } from 'vue-router';
import { charge_records } from '../api/chargeRecord';

const backIcon = new URL('../assets/trip/record/back.svg', import.meta.url).href;
const energyIcon = new URL('../assets/trip/charge/energy_list.svg', import.meta.url).href;
const durationIcon = new URL('../assets/trip/charge/duration_list.svg', import.meta.url).href;
const batteryIcon = new URL('../assets/trip/record/battery.svg', import.meta.url).href;
const arrowIcon = new URL('../assets/trip/record/arrow.svg', import.meta.url).href;

interface ChargeRecord {
    id: number;
    location: string;
    type: string;
    isFast: boolean;
    timeRange: string;
    added: string;
    duration: string;
    batteryStart: string;
    batteryEnd: string;
}

const router = useRouter();
const charges = shallowRef<ChargeRecord[]>([]);
const loading = ref(true);
const errorMessage = ref('');
const finished = ref(false);
const pageSize = 20;
const dateFormatter = new Intl.DateTimeFormat('sv-SE', { year: 'numeric', month: '2-digit', day: '2-digit' });
const timeFormatter = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false });
let requestId = 0;
let fetching = false;

const formatNumber = (value: unknown, digits = 0, suffix = '') =>
    value == null || !Number.isFinite(Number(value)) ? '—' : `${Number(value).toFixed(digits)}${suffix}`;

const fetchCharges = async () => {
    if (fetching || finished.value) return;
    fetching = true;
    const request = ++requestId;
    loading.value = true;
    errorMessage.value = '';
    try {
        const records = await charge_records(charges.value.length, pageSize);
        if (request !== requestId) return;
        charges.value = charges.value.concat(records.map(record => {
            const startTimestamp = record.get('start_date_ts');
            const endTimestamp = record.get('end_date_ts');
            const start = startTimestamp == null ? null : new Date(Number(startTimestamp));
            const end = endTimestamp == null ? null : new Date(Number(endTimestamp));
            const startDate = start ? dateFormatter.format(start) : '';
            const endDate = end ? dateFormatter.format(end) : '';
            return {
                id: Number(record.get('id')),
                location: String(record.get('address') || '暂无充电地址'),
                type: record.get('charge_type') === 'DC' ? '快充' : record.get('charge_type') === 'AC' ? '慢充' : '类型未知',
                isFast: record.get('charge_type') === 'DC',
                timeRange: `${start ? `${startDate} ${timeFormatter.format(start)}` : '—'} 至 ${end ? `${endDate === startDate ? '' : `${endDate} `}${timeFormatter.format(end)}` : '—'}`,
                added: formatNumber(record.get('charge_energy_added'), 1, ' kWh'),
                duration: formatNumber(record.get('duration_min'), 0, ' 分钟'),
                batteryStart: formatNumber(record.get('start_battery_level'), 0, '%'),
                batteryEnd: formatNumber(record.get('end_battery_level'), 0, '%'),
            };
        }));
        finished.value = records.length < pageSize;
    } catch (error) {
        if (request !== requestId) return;
        console.error('Failed to fetch charge records:', error);
        errorMessage.value = '充电记录加载失败，请重试';
    } finally {
        fetching = false;
        if (request === requestId) loading.value = false;
    }
};

onMounted(fetchCharges);
onUnmounted(() => { requestId++; });
</script>

<template>
    <div class="charge-page min-h-screen bg-[#F1F0F3] text-[#030305]">
        <header class="charge-header sticky top-0 z-10 bg-[#F1F0F3] px-5 pb-2">
            <nav class="grid grid-cols-[1fr_auto_1fr] items-center gap-2 min-h-14" aria-label="充电记录导航">
                <button type="button" class="charge-back flex items-center justify-self-start whitespace-nowrap min-h-11 text-sm text-[#2489FB]" aria-label="返回上一页" @click="router.back()">
                    <img :src="backIcon" class="w-4 h-4" alt="" aria-hidden="true">
                    <span>Temate</span>
                </button>
                <h1 class="text-base font-normal whitespace-nowrap leading-[22px]">充电记录</h1>
            </nav>
        </header>

        <main class="charge-content px-5" aria-label="充电记录列表" :aria-busy="loading">
            <div v-if="loading && !charges.length" role="status">
                <p class="sr-only">正在加载充电记录…</p>
                <div class="charge-list" aria-hidden="true">
                    <div v-for="index in 4" :key="index" class="charge-card bg-white">
                        <div class="flex items-start justify-between gap-4">
                            <div class="charge-skeleton h-8 w-3/4"></div>
                            <div class="charge-skeleton h-6 w-12 rounded-full"></div>
                        </div>
                        <div class="charge-skeleton h-3 w-2/3 mt-2 mb-4"></div>
                        <div class="grid grid-cols-3 gap-4">
                            <div v-for="metric in 3" :key="metric">
                                <div class="charge-skeleton h-3 w-10"></div>
                                <div class="charge-skeleton h-4 w-full mt-2"></div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
            <div v-else-if="errorMessage && !charges.length" class="charge-card bg-white text-center" role="alert">
                <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                <button type="button" class="charge-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchCharges">重新加载</button>
            </div>
            <p v-else-if="!charges.length" class="charge-card bg-white py-8 text-center text-sm text-[#8C9098]" role="status">暂无充电记录</p>
            <van-list v-else v-model:loading="loading" :finished="finished" :disabled="!!errorMessage" @load="fetchCharges">
                <ol class="charge-list">
                    <li v-for="charge in charges" :key="charge.id">
                        <RouterLink class="charge-card charge-link block bg-white" :to="{ name: 'charge-details', params: { id: charge.id } }" :aria-label="`查看 ${charge.timeRange} 的充电详情`">
                            <header class="flex items-start justify-between gap-3">
                                <h2 class="charge-address min-w-0 text-xs font-normal leading-[18px]">{{ charge.location }}</h2>
                                <span class="charge-type shrink-0 rounded-full px-3 py-[3px] text-xs leading-[21px] text-white" :class="{ 'is-fast': charge.isFast }">{{ charge.type }}</span>
                            </header>
                            <p class="charge-time text-[11px] leading-4 text-[#8C9098]">{{ charge.timeRange }}</p>
                            <dl class="charge-metrics grid grid-cols-3 gap-2">
                                <div class="min-w-0">
                                    <dt class="charge-label"><img :src="energyIcon" alt="" aria-hidden="true"><span>充电量</span></dt>
                                    <dd class="charge-value">{{ charge.added }}</dd>
                                </div>
                                <div class="min-w-0">
                                    <dt class="charge-label"><img :src="durationIcon" alt="" aria-hidden="true"><span>时长</span></dt>
                                    <dd class="charge-value">{{ charge.duration }}</dd>
                                </div>
                                <div class="min-w-0">
                                    <dt class="charge-label"><img :src="batteryIcon" alt="" aria-hidden="true"><span>电池</span></dt>
                                    <dd class="charge-value flex flex-wrap items-center gap-x-1">
                                        <span>{{ charge.batteryStart }}</span>
                                        <img :src="arrowIcon" class="w-3 h-3 shrink-0" alt="至">
                                        <span>{{ charge.batteryEnd }}</span>
                                    </dd>
                                </div>
                            </dl>
                        </RouterLink>
                    </li>
                </ol>
                <div v-if="errorMessage" class="charge-card bg-white text-center mt-2" role="alert">
                    <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                    <button type="button" class="charge-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchCharges">重新加载</button>
                </div>
                <template #finished><p role="status">没有更多记录了</p></template>
                <template #loading><p role="status">正在加载更多…</p></template>
            </van-list>
        </main>
    </div>
</template>

<style scoped>
.charge-page {
    min-height: 100dvh;
    font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif;
    font-variant-numeric: tabular-nums;
    color-scheme: light;
}

.charge-header { padding-top: max(24px, env(safe-area-inset-top)); }
.charge-content { padding-bottom: max(32px, env(safe-area-inset-bottom)); }
.charge-list { display: grid; gap: 8px; }
.charge-card { padding: 12px 15px; border-radius: 11px; }
.charge-address { overflow-wrap: anywhere; }
.charge-type { background-color: #2489fb; }
.charge-type.is-fast { background-color: #22b86b; }
.charge-time { margin-top: 5px; padding-bottom: 10px; overflow-wrap: anywhere; }
.charge-metrics { grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr) auto; padding-top: 9px; border-top: 1px solid #f4f4f6; }
.charge-label { display: flex; align-items: center; gap: 3px; color: #8c9098; font-size: 11px; line-height: 16px; }
.charge-label img { width: 12px; height: 12px; object-fit: contain; flex-shrink: 0; }
.charge-value { margin-top: 3px; font-size: 12px; line-height: 18px; overflow-wrap: anywhere; }
.charge-link { color: inherit; text-decoration: none; transition: background-color 160ms ease, opacity 160ms ease; }
.charge-link:hover { background-color: #fbfcff; }
.charge-link:active { opacity: 0.7; }
.charge-page button { cursor: pointer; transition: opacity 160ms ease; }
.charge-page button:hover { opacity: 0.8; }
.charge-page button:active { opacity: 0.6; }
.charge-link:focus-visible,
.charge-page button:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; }
.charge-retry { background-color: #eff6ff; }
.charge-skeleton { border-radius: 4px; background-color: #eff0f3; animation: charge-pulse 1.2s ease-in-out infinite alternate; }
@keyframes charge-pulse { to { opacity: 0.4; } }
@media (max-width: 359px) {
    .charge-header, .charge-content { padding-inline: 12px; }
    .charge-card { padding-inline: 12px; }
}
@media (min-width: 600px) {
    .charge-card { padding: 16px 20px; }
    .charge-address, .charge-value { font-size: 14px; line-height: 20px; }
    .charge-label, .charge-time { font-size: 12px; line-height: 18px; }
}
@media (prefers-reduced-motion: reduce) {
    .charge-skeleton { animation: none; }
    .charge-link, .charge-page button { transition: none; }
}
</style>
