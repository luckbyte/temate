<script setup lang="ts">
import { computed, onMounted, ref, useTemplateRef } from 'vue';
import type { Ref, ShallowRef } from 'vue';
import { useRouter } from 'vue-router';
import { data_statistics, calendar_details } from '../api/tripReport';
import statisticIcon from '../assets/trip/report/statistic.svg';
import datePickerBlueIcon from '../assets/trip/report/date_piker_blue.svg';
import datePickerPurpleIcon from '../assets/trip/report/date_piker_purple.svg';
import driveDotIcon from '../assets/trip/report/circle_blue.svg';
import chargeDotIcon from '../assets/trip/report/circle_green.svg';
import flashIcon from '../assets/trip/report/flash.svg';

interface CalendarDay {
    date: number;
    mileage: number;
    hasDrive: boolean;
    hasCharge: boolean;
}

const router = useRouter();
const now = new Date();
const currentDate = ref(`${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}`);
const selectedYear = ref(now.getFullYear());
const selectedMonth = ref(now.getMonth() + 1);
const dateDialog: Readonly<ShallowRef<HTMLDialogElement | null>> = useTemplateRef<HTMLDialogElement>('dateDialog');
const years = Array.from({ length: Math.max(2033, now.getFullYear()) - 2022 }, (_, i) => 2023 + i);
const months = Array.from({ length: 12 }, (_, i) => i + 1);
const weekDays = ['一', '二', '三', '四', '五', '六', '日'];

const emptyStats = {
    trips: 0,
    mileage: 0,
    driveTime: 0,
    consumption: 0,
    chargeCount: 0,
    chargeAdded: 0,
    totalConsumed: 0,
    driveConsumed: 0,
    parkConsumed: 0,
};
const stats = ref({ ...emptyStats });
const dailyDetails: Ref<CalendarDay[]> = ref([]);
const loading = ref(true);
const errorMessage = ref('');
let requestId = 0;

const metrics = computed(() => [
    { label: '行驶（次）', value: stats.value.trips, color: 'text-[#2489FB]' },
    { label: '里程（km）', value: stats.value.mileage, color: '' },
    { label: '驾驶时间（h）', value: stats.value.driveTime, color: '' },
    { label: '能耗（Wh/km）', value: stats.value.consumption, color: '' },
    { label: '充电（次）', value: stats.value.chargeCount, color: '' },
    { label: '充入（度）', value: stats.value.chargeAdded, color: '' },
    { label: '总消耗（度）', value: stats.value.totalConsumed.toFixed(2), color: 'text-[#22C960]' },
    { label: '行驶消耗（度）', value: stats.value.driveConsumed.toFixed(2), color: '' },
    { label: '停车消耗（度）', value: stats.value.parkConsumed.toFixed(2), color: '' },
]);
const driveDaysCount = computed(() => dailyDetails.value.filter(day => day.hasDrive).length);
const chargeDaysCount = computed(() => dailyDetails.value.filter(day => day.hasCharge).length);
const calendarDays = computed(() => {
    const [year, month] = currentDate.value.split('-').map(Number);
    const daysInMonth = new Date(year, month, 0).getDate();
    const startOffset = (new Date(year, month - 1, 1).getDay() + 6) % 7;
    const days: (CalendarDay | null)[] = Array.from({ length: startOffset }, () => null);

    for (let date = 1; date <= daysInMonth; date++) {
        days.push(dailyDetails.value.find((day: CalendarDay): boolean => day.date === date) ?? {
            date,
            mileage: 0,
            hasDrive: false,
            hasCharge: false,
        });
    }
    return days;
});

const openDatePicker = () => {
    [selectedYear.value, selectedMonth.value] = currentDate.value.split('-').map(Number);
    const dialog: HTMLDialogElement | null = dateDialog.value;
    dialog?.showModal();
};

const updateDate = () => {
    const date = `${selectedYear.value}-${String(selectedMonth.value).padStart(2, '0')}`;
    const dialog: HTMLDialogElement | null = dateDialog.value;
    dialog?.close();
    if (date !== currentDate.value) {
        currentDate.value = date;
        fetchData();
    }
};

const fetchData = async () => {
    const id = ++requestId;
    loading.value = true;
    errorMessage.value = '';
    stats.value = { ...emptyStats };
    dailyDetails.value = [];

    try {
        const queryDate = `${currentDate.value}-01`;
        const [statsData, calendarData] = await Promise.all([
            data_statistics(queryDate),
            calendar_details(queryDate),
        ]);
        if (id !== requestId) return;

        const data = statsData[0];
        if (data) {
            stats.value = {
                trips: Number(data.get('trips')) || 0,
                mileage: Math.round(Number(data.get('mileage')) || 0),
                driveTime: Number(Number(data.get('driving_time_hours')).toFixed(1)) || 0,
                consumption: Math.round(Number(data.get('energy_consumption')) || 0),
                chargeCount: Number(data.get('charges')) || 0,
                chargeAdded: Number(Number(data.get('charged')).toFixed(1)) || 0,
                totalConsumed: Number(Number(data.get('total_consumption')).toFixed(2)) || 0,
                driveConsumed: Number(Number(data.get('drive_consumption')).toFixed(2)) || 0,
                parkConsumed: Number(Number(data.get('park_consumption')).toFixed(2)) || 0,
            };
        }
        dailyDetails.value = calendarData.map(day => ({
            date: Number(day.get('day')),
            mileage: Number(day.get('mileage')) || 0,
            hasDrive: Number(day.get('trips')) > 0,
            hasCharge: Number(day.get('charge_count')) > 0,
        }));
    } catch (error) {
        if (id !== requestId) return;
        console.error('Failed to fetch trip report data:', error);
        errorMessage.value = '行程报告加载失败，请重试';
    } finally {
        if (id === requestId) loading.value = false;
    }
};

onMounted(fetchData);
</script>

<template>
    <div class="report-page min-h-screen bg-[#F1F0F3] text-[#030305]">
        <header class="report-header sticky top-0 z-10 bg-[#F1F0F3]">
            <nav class="grid grid-cols-[1fr_auto_1fr] items-center gap-2 px-5 min-h-14" aria-label="行程报告导航">
                <button type="button" class="back-button flex items-center justify-self-start text-[#2489FB] text-sm min-h-11 whitespace-nowrap" aria-label="返回上一页" @click="router.back()">
                    <span class="i-mdi-chevron-left text-5 -ml-1" aria-hidden="true"></span>
                    <span>Temate</span>
                </button>
                <h1 class="text-base font-normal whitespace-nowrap">行程报告</h1>
                <button type="button" class="date-button justify-self-end min-h-11" aria-label="选择年月" aria-haspopup="dialog" @click="openDatePicker">
                    <span class="flex items-center gap-2 bg-white rounded-md px-2 py-1.5 text-xs whitespace-nowrap">
                        <span>{{ currentDate }}</span>
                        <img :src="datePickerBlueIcon" class="w-[13px] h-[13px] shrink-0" alt="" aria-hidden="true">
                    </span>
                </button>
            </nav>
        </header>

        <main class="report-content px-5 pb-8" :aria-busy="loading">
            <div v-if="errorMessage" class="rounded-xl bg-white p-5 text-center" role="alert">
                <p class="text-sm text-[#666972]">{{ errorMessage }}</p>
                <button type="button" class="report-retry mt-3 min-h-11 px-5 rounded-lg text-sm text-[#2489FB]" @click="fetchData">重新加载</button>
            </div>

            <template v-else>
                <section class="report-card statistics-card bg-white" aria-labelledby="statistics-title">
                    <div class="flex items-center gap-2 mb-2">
                        <img :src="statisticIcon" class="w-[22px] h-[22px] -ml-1" alt="" aria-hidden="true">
                        <h2 id="statistics-title" class="text-base font-normal">数据统计</h2>
                    </div>
                    <dl class="metrics-grid grid gap-x-2 gap-y-2.5">
                        <div v-for="metric in metrics" :key="metric.label" class="min-w-0">
                            <dt class="metric-label text-[11px] leading-4 text-[#8C9098] mb-1.5 whitespace-nowrap">{{ metric.label }}</dt>
                            <dd class="metric-value text-[13px] leading-5" :class="metric.color">
                                <span v-if="loading" class="skeleton block w-10 h-5 rounded" aria-hidden="true"></span>
                                <span v-else>{{ metric.value }}</span>
                            </dd>
                        </div>
                    </dl>
                </section>

                <section class="report-card calendar-card bg-white" aria-labelledby="calendar-title">
                    <div class="flex items-start justify-between gap-2 mb-[9px]">
                        <div class="flex items-center gap-2">
                            <img :src="datePickerPurpleIcon" class="w-[18px] h-[18px] shrink-0" alt="" aria-hidden="true">
                            <h2 id="calendar-title" class="text-base font-normal whitespace-nowrap">{{ Number(currentDate.split('-')[1]) }}月行程日历</h2>
                        </div>
                        <div class="grid grid-cols-[auto_1fr] items-center gap-x-1 text-right text-[11px] leading-4 text-[#8C9098]" aria-label="行程图例">
                            <img :src="driveDotIcon" class="w-1 h-1" alt="" aria-hidden="true">
                            <span>{{ loading ? '—' : driveDaysCount }}天有驾驶</span>
                            <img :src="chargeDotIcon" class="w-1 h-1" alt="" aria-hidden="true">
                            <span>{{ loading ? '—' : chargeDaysCount }}天有充电</span>
                        </div>
                    </div>

                    <div class="calendar-week grid grid-cols-7" aria-hidden="true">
                        <div v-for="day in weekDays" :key="day" class="text-center text-xs text-[#8C9098] bg-[#F0F1F6] rounded-md leading-[27px]">{{ day }}</div>
                    </div>
                    <ol class="calendar-grid grid grid-cols-7" :aria-label="`${currentDate} 行程日历`">
                        <li v-for="(day, index) in calendarDays" :key="`${currentDate}-${index}`" class="min-w-0" :aria-hidden="!day || undefined">
                            <div
                                v-if="day"
                                class="calendar-day relative flex flex-col items-center rounded-md"
                                :class="{ 'has-drive': day.hasDrive, 'has-charge': day.hasCharge }"
                                :aria-label="`${currentDate}-${String(day.date).padStart(2, '0')}，${loading ? '加载中' : `${day.hasDrive ? `行驶 ${day.mileage.toFixed(1)} 公里` : '无驾驶'}${day.hasCharge ? '，有充电' : ''}`}`"
                            >
                                <img v-if="day.hasCharge" :src="flashIcon" class="charge-icon absolute w-[13px] h-[13px]" alt="充电">
                                <span class="calendar-date text-xs">{{ day.date }}</span>
                                <span v-if="day.hasDrive" class="calendar-mileage w-full text-center whitespace-nowrap">{{ day.mileage.toFixed(1) }}km</span>
                            </div>
                        </li>
                    </ol>
                    <p v-if="loading" class="mt-3 text-xs text-center text-[#777B85]" role="status">正在加载行程数据…</p>
                    <p v-else-if="driveDaysCount === 0 && chargeDaysCount === 0" class="mt-3 text-xs text-center text-[#777B85]" role="status">本月暂无驾驶和充电记录</p>
                </section>
            </template>
        </main>

        <dialog ref="dateDialog" class="date-dialog bg-[#F1F0F3] text-[#24262B]" aria-labelledby="date-dialog-title">
            <header class="shrink-0 px-5 py-2">
                <div class="grid grid-cols-[1fr_auto_1fr] items-center min-h-14">
                    <button type="button" class="justify-self-start text-[#2489FB] text-sm min-h-11 min-w-11 text-left" @click="dateDialog?.close()">取消</button>
                    <h2 id="date-dialog-title" class="text-base font-normal">选择年月</h2>
                    <button type="submit" form="report-date-form" class="justify-self-end text-[#2489FB] text-sm min-h-11 min-w-11 text-right">完成</button>
                </div>
            </header>
            <form id="report-date-form" class="date-dialog-content px-5 pb-5" @submit.prevent="updateDate">
                <p class="text-center text-[11px] text-[#8C9098]">当前选择</p>
                <p class="text-center text-base mt-2 mb-3" aria-live="polite">{{ selectedYear }}年{{ selectedMonth }}月</p>
                <div class="bg-white rounded-xl p-4">
                    <fieldset class="min-w-0">
                        <legend class="text-sm mb-2">年份</legend>
                        <div class="grid grid-cols-4 gap-2">
                            <button v-for="year in years" :key="year" type="button" class="date-option min-h-8 rounded text-sm" :aria-pressed="selectedYear === year" @click="selectedYear = year">{{ year }}</button>
                        </div>
                    </fieldset>
                    <div class="my-4 h-px bg-[#F0F1F6]" aria-hidden="true"></div>
                    <fieldset class="min-w-0">
                        <legend class="text-sm mb-2">月份</legend>
                        <div class="grid grid-cols-4 gap-2">
                            <button v-for="month in months" :key="month" type="button" class="date-option min-h-8 rounded text-sm" :aria-pressed="selectedMonth === month" @click="selectedMonth = month">{{ month }}月</button>
                        </div>
                    </fieldset>
                </div>
            </form>
        </dialog>
    </div>
</template>

<style scoped>
.report-page {
    min-height: 100dvh;
    font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif;
    font-variant-numeric: tabular-nums;
    color-scheme: light;
}

.report-header {
    padding-top: max(24px, env(safe-area-inset-top));
}

.report-content {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-bottom: max(32px, env(safe-area-inset-bottom));
}

.report-card {
    padding: 14px 16px;
    border-radius: 11px;
}

.statistics-card {
    padding-block: 11px;
}

.metrics-grid {
    grid-template-columns: 1.1fr 1fr auto;
    row-gap: 7.5px;
}

.metric-label {
    line-height: 14px;
    margin-bottom: 6px;
}

.metric-value {
    line-height: 16px;
}

.calendar-week,
.calendar-grid {
    column-gap: 9px;
}

.calendar-week {
    margin-bottom: 18px;
}

.calendar-grid {
    row-gap: 14px;
}

.calendar-day {
    min-height: 41px;
}

.calendar-date {
    line-height: 29px;
}

.has-drive {
    background: rgb(36 137 251 / 8%);
}

.has-charge {
    background: rgb(34 201 96 / 8%);
}

.calendar-mileage {
    margin-top: auto;
    border-radius: 5px;
    color: #0079ff;
    background: rgb(36 137 251 / 8%);
    font-size: 8px;
    line-height: 13px;
}

.has-charge .calendar-mileage {
    color: #03c54b;
    background: rgb(34 201 96 / 8%);
}

.charge-icon {
    top: -5px;
    left: -4px;
}

.report-page button {
    cursor: pointer;
    transition: opacity 160ms ease, background-color 160ms ease;
}

.report-page button:hover {
    opacity: 0.8;
}

.report-page button:active {
    opacity: 0.6;
}

.report-page button:focus-visible {
    outline: 2px solid #2489fb;
    outline-offset: 3px;
}

.metric-value {
    overflow-wrap: anywhere;
}

:global(body:has(.date-dialog[open])) {
    overflow: hidden;
}

.date-dialog {
    width: min(32rem, calc(100% - 2rem));
    max-width: none;
    max-height: calc(100dvh - 3rem);
    margin: auto;
    padding: 0;
    border: 0;
    border-radius: 20px;
    overflow: hidden;
    box-shadow: 0 20px 64px rgb(28 32 43 / 24%);
}

.date-dialog[open] {
    display: flex;
    flex-direction: column;
}

.date-dialog-content {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
}

.date-dialog::backdrop {
    background: rgb(28 32 43 / 40%);
}

.date-option {
    border: 1px solid #eeeff2;
    background-color: #fff;
}

.date-option[aria-pressed='true'] {
    color: #fff;
    border-color: #2489fb;
    background-color: #2489fb;
}

.report-retry {
    background-color: #eff6ff;
}

.skeleton {
    background: #eff0f3;
    animation: pulse 1.2s ease-in-out infinite alternate;
}

@keyframes pulse {
    to { opacity: 0.4; }
}

@media (max-width: 359px) {
    .report-content { padding-inline: 12px; }
    .report-card { padding-inline: 12px; }
    .back-button { font-size: 12px; }
    .metric-label { font-size: 10px; }
    .calendar-week,
    .calendar-grid { column-gap: 5px; }
}

@media (min-width: 600px) {
    .report-page {
        display: flex;
        flex-direction: column;
        height: 100dvh;
    }

    .report-page > .report-header,
    .statistics-card {
        flex-shrink: 0;
    }

    .report-content {
        flex: 1;
        min-height: 0;
        padding-bottom: max(12px, env(safe-area-inset-bottom));
    }

    .report-card {
        padding: clamp(10px, 1.8dvh, 20px) 20px;
    }

    .metrics-grid {
        grid-template-columns: repeat(3, minmax(0, 1fr));
        row-gap: clamp(6px, 1.2dvh, 16px);
    }

    .metric-label {
        margin-bottom: 4px;
        font-size: 12px;
        line-height: 16px;
    }

    .metric-value {
        font-size: 16px;
        line-height: 20px;
    }

    .calendar-card {
        display: flex;
        flex: 1;
        flex-direction: column;
        min-height: 0;
    }

    .calendar-card > :not(.calendar-grid) {
        flex-shrink: 0;
    }

    .calendar-week,
    .calendar-grid {
        column-gap: 16px;
    }

    .calendar-week {
        margin-bottom: clamp(6px, 1.4dvh, 18px);
    }

    .calendar-grid {
        flex: 1;
        min-height: 0;
        grid-auto-rows: minmax(0, 1fr);
        row-gap: clamp(4px, 1dvh, 16px);
    }

    .calendar-grid > li,
    .calendar-day {
        min-height: 0;
    }

    .calendar-day {
        height: 100%;
    }

    .calendar-date {
        flex-shrink: 0;
        font-size: 14px;
        line-height: clamp(18px, 3.4dvh, 40px);
    }

    .calendar-mileage {
        flex-shrink: 0;
        font-size: 11px;
        line-height: clamp(14px, 2.3dvh, 20px);
    }
}

@media (min-width: 600px) and (max-height: 650px) {
    .report-page > .report-header {
        padding-top: max(8px, env(safe-area-inset-top));
    }

    .report-card {
        padding-block: 10px;
    }

    .metrics-grid {
        row-gap: 6px;
    }

    .metric-label {
        margin-bottom: 2px;
        line-height: 14px;
    }

    .metric-value {
        font-size: 14px;
        line-height: 18px;
    }

    .calendar-week {
        margin-bottom: 6px;
    }

    .calendar-grid {
        row-gap: 4px;
    }

    .calendar-date {
        font-size: 12px;
        line-height: 16px;
    }
}

@media (prefers-reduced-motion: reduce) {
    .skeleton { animation: none; }
    .report-page button { transition: none; }
}
</style>
