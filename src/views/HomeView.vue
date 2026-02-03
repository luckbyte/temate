<script setup lang="ts">
import { ref, onMounted, onUnmounted, computed } from 'vue';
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
    car_version
} from '../api/home';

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
            maxMonthDist.value = Math.max(...monthRes.map(item => item.get('sum_distance_km')));
            halfYearDist.value = monthRes.slice(0, 6).reduce((acc, item) => acc + item.get('sum_distance_km'), 0);
            avgMonthDist.value = Math.round(halfYearDist.value / monthRes.length);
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

    timer = setInterval(() => {
        currentTime.value = Date.now();
    }, 1000); // 每秒更新
});

onUnmounted(() => {
  if (timer) clearInterval(timer);
});

</script>

<template>
    <div class="min-h-screen bg-[#F5F6FA] px-4 pt-11 pb-5 font-sans">
        <!-- Header -->
        <div class="flex justify-between items-center mb-4">
            <div class="text-2xl text-gray-700 mr-8">
                <!-- If star is user icon? -->
                 <div class="text-2xl text-gray-700 cursor-pointer" @click="$router.push('/dashcam')">
                    <img src="../assets/home/usb.svg" class="w-6 h-6" />
                 </div>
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
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm">
                <img src="../assets/home/journey_record.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">行程记录</span>
            </div>
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm">
                <img src="../assets/home/recharge.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">充电记录</span>
            </div>
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm">
                <img src="../assets/home/park.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">停车记录</span>
            </div>
            <div class="flex-1 bg-white rounded-xl py-2 flex flex-col items-center gap-1 shadow-sm">
                <img src="../assets/home/journey_report.svg" class="w-6 h-6" />
                <span class="text-xs text-gray-800 font-medium">行程报告</span>
            </div>
        </div>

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
        <div class="bg-white rounded-2xl p-4 mb-4 shadow-sm">
            <div class="flex justify-between items-center mb-4">
                <div class="flex items-center gap-2">
                    <img src="../assets/home/tyre.svg" class="w-5 h-5" />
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
        </div>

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
