<script setup lang="ts">
import { ref, onMounted, onUnmounted, computed, type Ref } from 'vue';
import { 
    range_km, 
    today_km, 
    car_temperature, 
    battery_status, 
    tire_pressure_status, 
    car_location, 
    total_km, 
    monthly_km, 
    car_state,
    car_version,
    car_state_history
} from '../api/home';
import type { CarStateHistory } from '../api/home';

const stateHistory: Ref<CarStateHistory | null> = ref(null);
const historyLoading = ref(true);
const historyError = ref('');
const stateHelpDialog: Ref<HTMLDialogElement | null> = ref(null);
let disposed = false;

const historyStates = {
    online: { label: '在线', description: '车辆已唤醒，并与服务器保持连接。' },
    driving: { label: '行驶中', description: '车辆正在行驶，当前行程尚未结束。' },
    charging: { label: '充电中', description: '车辆已连接充电设备并正在充电。' },
    asleep: { label: '休眠', description: '车辆未处于活动状态，通常为低功耗休眠或暂时未连接。' },
    updating: { label: '更新中', description: '车辆正在安装软件更新。' },
    unknown: { label: '未知', description: '暂未取得状态数据，或返回了未识别的状态。' }
};
type HistoryState = keyof typeof historyStates;

const historySegments = computed(() => {
    const history = stateHistory.value;
    if (!history || !history.intervals.length) return [];
    const segments: { state: HistoryState; startMs: number; endMs: number }[] = [];
    const appendSegment = (state: HistoryState, startMs: number, endMs: number) => {
        const previous = segments[segments.length - 1];
        if (previous && previous.state === state && previous.endMs === startMs) previous.endMs = endMs;
        else segments.push({ state, startMs, endMs });
    };
    let cursor = history.windowStartMs;
    for (const interval of history.intervals) {
        const startMs = Math.max(interval.startMs, history.windowStartMs, cursor);
        const endMs = Math.min(interval.endMs, history.windowEndMs);
        if (endMs <= startMs) continue;
        if (startMs > cursor) appendSegment('unknown', cursor, startMs);
        const rawState = interval.state.toLowerCase();
        const state: HistoryState = rawState === 'offline' ? 'asleep'
            : Object.prototype.hasOwnProperty.call(historyStates, rawState) ? rawState as HistoryState : 'unknown';
        appendSegment(state, startMs, endMs);
        cursor = endMs;
    }
    if (cursor < history.windowEndMs) appendSegment('unknown', cursor, history.windowEndMs);
    return segments.map(segment => ({
        ...segment,
        width: (segment.endMs - segment.startMs) / (history.windowEndMs - history.windowStartMs) * 100
    }));
});

const latestHistoryState = computed(() => historySegments.value[historySegments.value.length - 1]?.state ?? 'unknown');
const historyLegend = computed(() => (['driving', 'charging', 'online', 'asleep', 'updating', 'unknown'] as const)
    .map(state => ({
        state,
        label: historyStates[state].label,
        duration: historySegments.value.reduce((total, segment) =>
            total + (segment.state === state ? segment.endMs - segment.startMs : 0), 0)
    }))
    .filter(item => item.duration > 0));

const formatStateDuration = (milliseconds: number) => {
    const minutes = Math.floor(milliseconds / 60000);
    if (!minutes) return '不足1分';
    const hours = Math.floor(minutes / 60);
    const remaining = minutes % 60;
    return hours ? `${hours}时${remaining ? `${remaining}分` : ''}` : `${minutes}分`;
};

const fetchStateHistory = async () => {
    historyLoading.value = true;
    historyError.value = '';
    try {
        const history = await car_state_history();
        if (!disposed) stateHistory.value = history;
    } catch (error) {
        if (!disposed) historyError.value = `车辆状态加载失败：${error instanceof Error ? error.message : String(error)}`;
    } finally {
        if (!disposed) historyLoading.value = false;
    }
};

// State variables
const currentState = ref('');
const stateStartTime = ref(localStorage.getItem('temate_start_time') || '');
const range = ref(0);
const todayDist = ref(0);
const insideTemp = ref(0);
const outsideTemp = ref(0);
const batteryLevel = ref(0);
const currentVersion = ref('');
const totalDist = ref(0);
const locationAddress = ref('');
const locationTime = ref('');
const tirePressure = ref({
    fl: 0,
    fr: 0,
    rl: 0,
    rr: 0
});
const monthlyData = ref<Map<string, any>[]>([]);
const maxMonthDist = ref(0);
const halfYearDist = ref(0);
const avgMonthDist = ref(0);

const currentTime = ref(Date.now());
let timer: number | null = null;

// Fetch data
const fetchData = async () => {
    try {
        const stateRes = await car_state();
        if (stateRes) {
            currentState.value = stateRes.get('state');
            stateStartTime.value = stateRes.get('start_date');
            localStorage.setItem('temate_start_time', stateStartTime.value);
        };

        const versionRes = await car_version();
        if (versionRes) currentVersion.value = versionRes.split(' ')[0];

        const rangeRes = await range_km();
        if (rangeRes) range.value = Math.floor(rangeRes);

        const todayRes = await today_km();
        if (todayRes) todayDist.value = Number(todayRes.toFixed(1));

        const tempRes = await car_temperature();
        if (tempRes) {
            outsideTemp.value = Math.round(tempRes.get('driver_temperature_c'));
            insideTemp.value = Math.round(tempRes.get('inside_temperature_c'));
        }

        const batteryRes = await battery_status();
        if (batteryRes) batteryLevel.value = Math.round(batteryRes.get('battery_level'));

        const totalRes = await total_km();
        if (totalRes) totalDist.value = Number(totalRes.toFixed(1));

        const tireRes = await tire_pressure_status();
        if (tireRes) {
            tirePressure.value = {
                fl: Number(parseFloat(tireRes.get('tpms_pressure_fl') || '0').toFixed(1)),
                fr: Number(parseFloat(tireRes.get('tpms_pressure_fr') || '0').toFixed(1)),
                rl: Number(parseFloat(tireRes.get('tpms_pressure_rl') || '0').toFixed(1)),
                rr: Number(parseFloat(tireRes.get('tpms_pressure_rr') || '0').toFixed(1)),
            };
        }

        const locRes = await car_location();
        if (locRes) {
            const date = new Date(locRes.get('date'));
            const month = String(date.getMonth() + 1).padStart(2, '0');
            const day = String(date.getDate()).padStart(2, '0');
            const hours = String(date.getHours()).padStart(2, '0');
            const minutes = String(date.getMinutes()).padStart(2, '0');
            locationTime.value = `${month}-${day} ${hours}:${minutes}`;
        }

        const monthRes = await monthly_km();
        if (monthRes) {
            monthlyData.value = monthRes;
            maxMonthDist.value = Math.max(0, ...monthRes.map(item => item.get('sum_distance_km')));
            halfYearDist.value = monthRes.reduce((acc, item) => acc + item.get('sum_distance_km'), 0);
            avgMonthDist.value = monthRes.length ? Math.round(halfYearDist.value / monthRes.length) : 0;
        }

    } catch (e) {
        console.error('Failed to fetch data', e);
    }
};

const timeDiff = computed(() => {
  const diff = currentTime.value - new Date(stateStartTime.value).getTime();
  const totalSeconds = Math.floor(diff / 1000);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  
  const parts: string[] = [];
  if (hours > 0) parts.push(`${hours} 小时`);
  if (minutes > 0) parts.push(`${minutes} 分`);
  if (seconds >= 0 || parts.length === 0) parts.push(`${seconds} 秒`);
  
  return parts.join(' ');
});

const stateClass = computed(() => {
    switch (currentState.value) {
        case 'offline':
            return 'text-red-500 bg-red-50';
        case 'online':
            return 'text-green-500 bg-green-50';
        case 'asleep':
            return 'text-yellow-600 bg-yellow-50';
        default:
            return 'text-gray-500 bg-gray-50';
    }
});

const stateText = computed(() => {
    switch (currentState.value) {
        case 'offline':
            return '离线';
        case 'online':
            return '在线';
        case 'asleep':
            return '休眠';
        default:
            return currentState.value;
    }
});

const getMonth = (timestamp: number): string => {
    return String(new Date(timestamp).getMonth() + 1).padStart(2, '0');
};

onMounted(() => {
    fetchData();
    void fetchStateHistory();

    timer = setInterval(() => {
        currentTime.value = Date.now();
    }, 1000); // 每秒更新
});

onUnmounted(() => {
  disposed = true;
  if (timer) clearInterval(timer);
});

</script>

<template>
    <div class="min-h-screen bg-[#F5F6FA] px-4 pt-11 pb-5 font-sans">
        <!-- Header -->
        <div class="flex justify-between items-center mb-4">
            <div class="text-2xl text-gray-700 mr-8">
                <RouterLink :to="{ name: 'usb-connect' }" class="home-usb-link flex min-h-11 min-w-11 items-center" aria-label="连接U盘并查看行车记录仪">
                    <img src="../assets/home/usb.svg" class="w-6 h-6" alt="" aria-hidden="true" />
                </RouterLink>
            </div>
            <div class="text-lg text-black">Temate</div>
            <div class="flex items-center gap-3">
                <!-- <img src="../assets/home/bell.svg" class="w-6 h-6" /> -->
                <img src="../assets/home/setting.svg" class="w-6 h-6 cursor-pointer" @click="$router.push('/setting')" />
            </div>
        </div>

        <!-- Disclaimer
        <div class="flex items-center gap-2 bg-white rounded-lg p-3 mb-4 text-xs text-gray-500 shadow-sm relative">
            <div class="i-mdi-alert-circle-outline text-lg"></div>
            <div class="flex-1">免责声明：APP数据仅供参考，具体数值请以车内展示数据为准</div>
            <img src="../assets/home/close.svg" class="w-4 h-4 text-gray-400 absolute right-2 top-2" />
        </div> -->

        <!-- Car Status Card -->
        <div class="bg-gradient-to-b from-[#EBEFFE] to-white rounded-2xl p-4 mb-4 shadow-sm relative overflow-hidden min-h-[180px] flex">
            <!-- Left Column: Park Time & Car Info -->
            <div class="flex-1 flex flex-col justify-between relative z-10">
                <div class="flex items-center gap-3">
                    <div class="flex items-center gap-1 bg-white/60 backdrop-blur-sm px-3 py-1 rounded-full text-[#5B75F8] min-w-[110px] justify-center">
                        <img src="../assets/home/p.svg" class="w-4 h-4" />
                        <span class="text-xs font-medium text-gray-800 tabular-nums">{{ timeDiff }}</span>
                    </div>
                    <div :class="stateClass" class="px-2 py-1 rounded-full text-[10px] font-medium transition-colors whitespace-nowrap">
                        {{ stateText }}
                    </div>
                </div>
                
                <div class="relative">
                    <!-- <img :src="carImage" alt="Car" class="w-full object-contain mt-8 scale-110 -ml-4" /> -->
                    <div class="absolute bottom-0 left-0 bg-gray-800/90 backdrop-blur-md text-white px-3 py-1.5 rounded-full text-xs flex items-center gap-1.5 shadow-lg">
                        <img src="../assets/home/today_dist.svg" class="w-3.5 h-3.5" />
                        <span class="font-medium">今日行程 {{ todayDist }}km</span>
                    </div>
                </div>
            </div>

            <!-- Right: Stats Column -->
            <div class="w-[150px] flex flex-col gap-3 pl-2 relative z-10">
                <!-- Top: Temps Only (Right Aligned) -->
                <div class="flex justify-end items-start">
                    <div class="text-left text-xs font-medium text-gray-600 space-y-1">
                        <div class="flex items-center justify-start gap-1">
                            <img src="../assets/home/temperature.svg" class="w-3.5 h-3.5 opacity-60" /> 
                            车内 {{ insideTemp }}°C
                        </div>
                        <div class="flex items-center justify-start gap-1">
                            <img src="../assets/home/temperature.svg" class="w-3.5 h-3.5 opacity-60" />
                            车外 {{ outsideTemp }}°C
                        </div>
                    </div>
                </div>

                <!-- Battery & Range Row -->
                <div class="flex gap-2">
                    <!-- Battery Card -->
                    <div class="flex-1 min-w-0 bg-white p-2 rounded-xl shadow-sm border border-gray-100 flex flex-col justify-center gap-1">
                        <div class="flex items-center justify-start gap-1">
                            <img src="../assets/home/battery.svg" class="w-3.5 h-3.5" />
                            <span class="text-[10px] text-gray-500 whitespace-nowrap">电量</span>
                        </div>
                        <div class="text-left text-sm font-bold text-gray-800 leading-none">{{ batteryLevel }}%</div>
                    </div>

                    <!-- Range Card -->
                    <div class="flex-1 min-w-0 bg-white p-2 rounded-xl shadow-sm border border-gray-100 flex flex-col justify-center gap-1">
                        <div class="flex items-center justify-start gap-1">
                            <img src="../assets/home/endurance.svg" class="w-3.5 h-3.5" />
                            <span class="text-[10px] text-gray-500 whitespace-nowrap">续航</span>
                        </div>
                        <div class="text-left text-sm font-bold text-gray-800 leading-none">{{ range }}km</div>
                    </div>
                </div>
            </div>
            
            <div class="absolute bottom-3 right-3 text-[10px] text-gray-300">{{ currentVersion }}</div>
        </div>

        <!-- Actions Grid -->
        <div class="flex justify-between gap-2 mb-3">
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm cursor-pointer" @click="$router.push('/trip-report')">
                <img src="../assets/home/journey_report.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">行程报告</span>
            </div>
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm cursor-pointer" @click="$router.push('/trip-record')">
                <img src="../assets/home/journey_record.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">行程记录</span>
            </div>
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm cursor-pointer" @click="$router.push('/charge-record')">
                <img src="../assets/home/recharge.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">充电记录</span>
            </div>
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm cursor-pointer" @click="$router.push('/park-record')">
                <img src="../assets/home/park.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">停车记录</span>
            </div>
        </div>

        <section class="state-history bg-white rounded-2xl p-4 mb-4 shadow-sm" aria-labelledby="state-history-title" :aria-busy="historyLoading">
            <header class="state-history-header">
                <h2 id="state-history-title">近24小时车辆状态</h2>
                <div class="state-history-actions">
                    <span v-if="!historyLoading && !historyError" class="state-history-current">
                        <i class="state-dot" :class="`state-${latestHistoryState}`" aria-hidden="true"></i>
                        {{ historyStates[latestHistoryState].label }}
                    </span>
                    <button type="button" class="state-help-button" aria-label="车辆状态说明" @click="stateHelpDialog?.showModal()">?</button>
                </div>
            </header>
            <div v-if="historyLoading" class="state-history-loading" role="status" aria-label="正在加载车辆状态">
                <div class="state-history-skeleton"></div>
                <div class="state-legend-skeleton"></div>
            </div>
            <div v-else-if="historyError" class="state-history-error" role="alert">
                <p>{{ historyError }}</p>
                <button type="button" @click="fetchStateHistory">重试</button>
            </div>
            <template v-else>
                <div class="state-timeline" role="img" :aria-label="historyLegend.length ? historyLegend.map(item => `${item.label} ${formatStateDuration(item.duration)}`).join('，') : '暂无近24小时车辆状态数据'">
                    <span v-for="segment in historySegments" :key="segment.startMs" class="state-segment" :class="`state-${segment.state}`"
                        :style="{ '--segment-width': `${segment.width}%` }" :title="`${historyStates[segment.state].label} ${formatStateDuration(segment.endMs - segment.startMs)}`"></span>
                </div>
                <div class="state-timeline-ticks" aria-hidden="true">
                    <span>24小时前</span><span>18小时前</span><span>12小时前</span><span>6小时前</span><span>现在</span>
                </div>
                <ul v-if="historyLegend.length" class="state-history-legend">
                    <li v-for="item in historyLegend" :key="item.state">
                        <i class="state-dot" :class="`state-${item.state}`" aria-hidden="true"></i>
                        <span>{{ item.label }}</span><span class="state-duration">{{ formatStateDuration(item.duration) }}</span>
                    </li>
                </ul>
                <p v-else class="state-history-empty" role="status">暂无近24小时车辆状态数据</p>
            </template>
        </section>

        <dialog ref="stateHelpDialog" class="state-help-dialog" aria-labelledby="state-help-title" @click.self="stateHelpDialog?.close()">
            <div class="state-help-content">
                <header class="state-help-header">
                    <h2 id="state-help-title">车辆状态说明</h2>
                    <button type="button" class="state-help-close" aria-label="关闭车辆状态说明" autofocus @click="stateHelpDialog?.close()">
                        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m6 6 12 12M6 18 18 6" /></svg>
                    </button>
                </header>
                <dl class="state-help-list">
                    <div v-for="(info, state) in historyStates" :key="state">
                        <dt><i class="state-dot" :class="`state-${state}`" aria-hidden="true"></i>{{ info.label }}</dt>
                        <dd>{{ info.description }}</dd>
                    </div>
                </dl>
            </div>
        </dialog>

        <!-- Location Card -->
        <div class="bg-white rounded-2xl p-4 mb-4 shadow-sm">
            <div class="flex justify-between items-center mb-4">
                <div class="flex items-center gap-2">
                    <img src="../assets/home/location.svg" class="w-5 h-5" />
                    <span class="text-base font-semibold text-gray-800">车辆位置</span>
                </div>
                <span class="text-xs text-gray-500">{{ locationTime }}</span>
            </div>
            <div class="text-sm text-gray-800 mb-4">{{ locationAddress }}</div>
            <div class="flex justify-between items-center">
                <div class="flex items-center gap-2 text-gray-600 text-sm">
                    <img src="../assets/home/total_dist.svg" class="w-5 h-5" />
                    总里程
                </div>
                <div class="text-lg font-semibold text-gray-800">{{ totalDist }} km</div>
            </div>
        </div>

        <!-- Tire Pressure Card -->
        <RouterLink :to="{ name: 'tire-pressure' }" class="tire-pressure-link block bg-white rounded-2xl p-4 mb-4 shadow-sm" aria-label="查看胎压状态详情">
            <div class="flex justify-between items-center mb-4">
                <div class="flex items-center gap-2">
                    <img src="../assets/home/tyre.svg" class="w-5 h-5" alt="" aria-hidden="true" />
                    <span class="text-base font-semibold text-gray-800">胎压状态</span>
                </div>
                <div class="bg-[#FFF3E0] text-[#F57C00] text-xs px-2 py-0.5 rounded">标准胎压2.9</div>
            </div>
            <div class="flex gap-3 mb-3">
                <div class="flex-1 bg-[#F5F7FA] p-3 rounded-lg flex flex-col items-center gap-1">
                    <span class="text-xs text-gray-500">左前</span>
                    <span class="text-base font-semibold text-[#2ECC71]">{{ tirePressure.fl }} <small class="text-gray-500 text-[10px]">bar</small></span>
                </div>
                <div class="flex-1 bg-[#F5F7FA] p-3 rounded-lg flex flex-col items-center gap-1">
                    <span class="text-xs text-gray-500">右前</span>
                    <span class="text-base font-semibold text-[#2ECC71]">{{ tirePressure.fr }} <small class="text-gray-500 text-[10px]">bar</small></span>
                </div>
                <div class="flex-1 bg-[#F5F7FA] p-3 rounded-lg flex flex-col items-center gap-1">
                    <span class="text-xs text-gray-500">左后</span>
                    <span class="text-base font-semibold text-[#2ECC71]">{{ tirePressure.rl }} <small class="text-gray-500 text-[10px]">bar</small></span>
                </div>
                <div class="flex-1 bg-[#F5F7FA] p-3 rounded-lg flex flex-col items-center gap-1">
                    <span class="text-xs text-gray-500">右后</span>
                    <span class="text-base font-semibold text-[#2ECC71]">{{ tirePressure.rr }} <small class="text-gray-500 text-[10px]">bar</small></span>
                </div>
            </div>
            <div class="text-right text-xs text-gray-500">点击查看胎压详情 ></div>
        </RouterLink>

        <!-- Monthly Mileage Card -->
        <div class="bg-white rounded-2xl p-4 mb-4 shadow-sm">
            <div class="flex justify-between items-center mb-4">
                <div class="flex items-center gap-2">
                    <img src="../assets/home/month_dist.svg" class="w-5 h-5" />
                    <span class="text-base font-semibold text-gray-800">月度里程</span>
                </div>
                <span class="text-xs text-gray-500">最近6个月</span>
            </div>
            
            <div class="mb-5">
                <div v-for="(item, index) in monthlyData" :key="index" class="flex items-center gap-3 mb-3 last:mb-0">
                    <span class="w-10 text-xs text-gray-500">{{ getMonth(item.get("date")) }}月</span>
                    <div class="flex-1 h-2 bg-gray-100 rounded-full overflow-hidden">
                        <van-progress :percentage="item.get('sum_distance_km') / maxMonthDist * 100" stroke-width="8" :show-pivot="false" />
                    </div>
                    <span class="w-14 text-right text-xs text-gray-800">{{ item.get("sum_distance_km") }} km</span>
                </div>
            </div>

            <div class="flex justify-between pt-4 border-t border-gray-100">
                <div class="flex flex-col gap-1">
                    <span class="text-xs text-gray-500">半年总里程</span>
                    <strong class="text-base text-gray-800">{{ halfYearDist }} km</strong>
                </div>
                <div class="flex flex-col gap-1">
                    <span class="text-xs text-gray-500">平均月里程</span>
                    <strong class="text-base text-gray-800">{{ avgMonthDist }} km</strong>
                </div>
            </div>
        </div>

        <div class="h-5"></div>
    </div>
</template>

<style scoped>
.state-history { color: #1f2937; font-variant-numeric: tabular-nums; }
.state-history-header, .state-history-actions, .state-history-current, .state-help-header { display: flex; align-items: center; }
.state-history-header, .state-help-header { justify-content: space-between; gap: .5rem; }
.state-history-header { margin-bottom: .875rem; }
.state-history-header h2 { margin: 0; font-size: 1rem; font-weight: 600; }
.state-history-actions { flex-shrink: 0; gap: .625rem; }
.state-history-current { gap: .375rem; color: #6b7280; font-size: .75rem; white-space: nowrap; }
.state-dot { display: inline-block; flex-shrink: 0; width: .5rem; height: .5rem; border-radius: 50%; }
.state-online { background: #2bcd50; }
.state-driving { background: #079bf2; }
.state-charging { background: #ff902e; }
.state-asleep { background: #6977ff; }
.state-updating { background: #d52be5; }
.state-unknown { background: #777b82; }
.state-help-button, .state-help-close { display: grid; flex-shrink: 0; place-items: center; border: 0; border-radius: 50%; background: #f0f1f4; color: #6b7280; cursor: pointer; transition: background-color 160ms ease, transform 160ms ease; }
.state-help-button { position: relative; top: -1px; width: 1.125rem; height: 1.125rem; padding: 0; font-size: .6875rem; font-weight: 600; line-height: 1; }
.state-help-button::before { position: absolute; inset: -.8125rem; content: ''; }
.state-help-button:hover, .state-help-close:hover { background: #e3e6ed; }
.state-help-button:active, .state-help-close:active { transform: scale(.95); }
.state-help-button:focus-visible, .state-help-close:focus-visible, .state-history-error button:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; }
.state-timeline { display: flex; height: .875rem; overflow: hidden; border-radius: 999px; background: #f0f1f4; }
.state-segment { --segment-width: 0%; flex: 0 0 var(--segment-width); height: 100%; }
.state-timeline-ticks { display: grid; grid-template-columns: repeat(4, 1fr) 0; margin-top: .625rem; color: #8b9099; font-size: .625rem; font-weight: 500; }
.state-timeline-ticks span { width: max-content; transform: translateX(-50%); }
.state-timeline-ticks span:first-child { transform: none; }
.state-timeline-ticks span:last-child { transform: translateX(-100%); }
.state-history-legend { display: flex; flex-wrap: wrap; gap: .5rem 1rem; margin: .75rem 0 0; padding: 0; list-style: none; }
.state-history-legend li { display: flex; align-items: center; gap: .375rem; font-size: .75rem; white-space: nowrap; }
.state-duration { color: #6b7280; }
.state-history-empty { margin: .75rem 0 0; color: #8b9099; font-size: .75rem; }
.state-history-error { display: flex; align-items: center; justify-content: space-between; gap: .75rem; font-size: .75rem; }
.state-history-error p { margin: 0; color: #b94343; overflow-wrap: anywhere; }
.state-history-error button { flex-shrink: 0; min-height: 2.75rem; padding: .375rem .75rem; border: 0; border-radius: .5rem; background: #eef3ff; color: #3568c0; cursor: pointer; }
.state-history-loading { display: grid; gap: 1.25rem; }
.state-history-skeleton, .state-legend-skeleton { border-radius: 999px; background: #eef0f4; animation: state-pulse 1.4s ease-in-out infinite alternate; }
.state-history-skeleton { height: .875rem; }
.state-legend-skeleton { width: 65%; height: .75rem; }
.state-help-dialog { position: fixed; inset: 0; width: min(28rem, calc(100vw - 2rem)); max-height: calc(100dvh - 3rem); margin: auto; padding: 0; overflow-y: auto; border: 1px solid #edf0f5; border-radius: 1.5rem; background: #fff; color: #1f2937; }
.state-help-dialog::backdrop { background: rgb(17 24 39 / 55%); }
.state-help-content { padding: 1.25rem; }
.state-help-header { padding-bottom: .875rem; border-bottom: 1px solid #e8ebf1; }
.state-help-header h2 { margin: 0; font-size: 1.125rem; font-weight: 600; }
.state-help-close { width: 2.75rem; height: 2.75rem; padding: .75rem; }
.state-help-close svg { width: 100%; height: 100%; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; }
.state-help-list { display: grid; gap: .875rem; margin: 1rem 0 .25rem; }
.state-help-list dt { display: flex; align-items: center; gap: .75rem; font-size: .9375rem; font-weight: 600; }
.state-help-list dd { margin: .125rem 0 0 1.25rem; color: #7d8490; font-size: .8125rem; line-height: 1.6; }
@keyframes state-pulse { to { opacity: .45; } }
@media (max-width: 359px) {
    .state-history-header h2 { font-size: .875rem; }
    .state-history-actions { gap: .5rem; }
    .state-history-legend { column-gap: .75rem; }
}
@media (prefers-reduced-motion: reduce) {
    .state-help-button, .state-help-close { transition: none; }
    .state-history-skeleton, .state-legend-skeleton { animation: none; }
}
.home-usb-link { margin: -10px; padding: 10px; border-radius: 8px; }
.home-usb-link:hover { background-color: #e9f1fc; }
.home-usb-link:active { opacity: 0.7; }
.home-usb-link:focus-visible { outline: 2px solid #2489fb; outline-offset: 2px; }
.tire-pressure-link { color: inherit; text-decoration: none; transition: background-color 160ms ease, opacity 160ms ease; }
.tire-pressure-link:hover { background-color: #fbfcff; }
.tire-pressure-link:active { opacity: 0.7; }
.tire-pressure-link:focus-visible { outline: 2px solid #2489fb; outline-offset: 3px; }
@media (prefers-reduced-motion: reduce) {
    .tire-pressure-link { transition: none; }
}
</style>
