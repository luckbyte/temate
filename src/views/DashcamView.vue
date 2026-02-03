<script lang="ts" setup>
import { ref, computed } from 'vue';
import { useRouter } from 'vue-router';

const router = useRouter();

// Mock Data
const activeTab = ref(1); // Default to '保存' as in screenshot
const tabs = [
    { name: '最近', value: 0 },
    { name: '保存', value: 1 },
    { name: '哨兵', value: 2 }
];

interface Clip {
    id: string;
    time: string;
    duration: string;
    selected?: boolean;
}

interface DateGroup {
    date: string;
    clips: Clip[];
}

const clipGroups = ref<DateGroup[]>([
    {
        date: '2025-03-27',
        clips: [
            { id: '1', time: '08:09:32', duration: '00:06', selected: false },
            { id: '2', time: '08:08:31', duration: '00:59', selected: false },
            { id: '3', time: '08:07:30', duration: '00:59', selected: false },
            { id: '4', time: '08:06:29', duration: '00:59', selected: true },
            { id: '5', time: '08:05:28', duration: '00:59', selected: false },
            { id: '6', time: '08:04:27', duration: '00:59', selected: false },
        ]
    },
    {
        date: '2025-02-10',
        clips: [
            { id: '7', time: '18:20:11', duration: '00:59', selected: false },
            { id: '8', time: '18:19:10', duration: '00:59', selected: false },
        ]
    }
]);

// Player State
const isPlaying = ref(false);
const currentTime = ref(11); // seconds
const duration = ref(59); // seconds
const playbackRate = ref(1);
const showSpeedMenu = ref(false);

const telemetry = ref({
    timestamp: '2026/01/07 13:18:40',
    speed: 57,
    gear: 'D',
    driveMode: 'FSD',
    steeringAngle: -3,
    accel: {
        ax: -0.02,
        ay: 0.51,
        az: 0.23
    }
});
const showDetails = ref(true);

const currentClip = computed(() => {
    for (const group of clipGroups.value) {
        const clip = group.clips.find(c => c.selected);
        if (clip) return clip;
    }
    return null;
});

const formatTime = (seconds: number) => {
    const m = Math.floor(seconds / 60).toString().padStart(2, '0');
    const s = Math.floor(seconds % 60).toString().padStart(2, '0');
    return `${m}:${s}`;
};

const togglePlay = () => {
    isPlaying.value = !isPlaying.value;
};

const selectClip = (clip: Clip) => {
    clipGroups.value.forEach(g => g.clips.forEach(c => c.selected = false));
    clip.selected = true;
    currentTime.value = 0;
    isPlaying.value = true;
};

const changeSpeed = (speed: number) => {
    playbackRate.value = speed;
    showSpeedMenu.value = false;
};

const goBack = () => {
    router.back();
};

const downloadClip = () => {
    console.log('Downloading clip:', currentClip.value);
    // Implementation for download using rust/tauri command would go here
};

</script>

<template>
    <div class="min-h-screen bg-gray-50 flex flex-col">
        <!-- Header -->
        <div class="bg-white px-4 pt-12 pb-2 flex items-center justify-between sticky top-0 z-50">
            <div class="flex items-center gap-2 text-blue-500" @click="goBack">
                <div class="i-mdi-chevron-left text-2xl"></div>
                <span class="text-base font-medium">特特管家</span>
            </div>
            <div class="flex items-center gap-4 text-blue-500">
                <div class="i-mdi-refresh text-xl"></div>
                <div class="i-mdi-download-outline text-xl" @click="downloadClip"></div>
            </div>
        </div>

        <!-- Tabs -->
        <div class="bg-white border-b border-gray-100">
            <div class="flex justify-center">
                <div class="flex bg-gray-100 p-1 rounded-lg my-2 w-[80%]">
                    <div 
                        v-for="tab in tabs" 
                        :key="tab.value"
                        class="flex-1 text-center py-1 text-sm rounded-md transition-all cursor-pointer"
                        :class="activeTab === tab.value ? 'bg-white text-black shadow-sm font-medium' : 'text-gray-500'"
                        @click="activeTab = tab.value"
                    >
                        {{ tab.name }}
                    </div>
                </div>
            </div>
        </div>

        <!-- Video Player Grid -->
        <div class="aspect-[4/3] bg-black grid grid-cols-2 grid-rows-2 gap-0.5 p-0.5">
            <!-- Mock Video Placeholders -->
            <div class="bg-gray-800 relative flex items-center justify-center overflow-hidden group">
                <!-- <video src="..." class="w-full h-full object-cover"></video> -->
                <span class="text-white/30 text-xs absolute top-2 left-2">Front</span>
                <img src="https://placehold.co/400x300/333/666?text=Front+View" class="w-full h-full object-cover opacity-80" />
            </div>
            <div class="bg-gray-800 relative flex items-center justify-center overflow-hidden">
                <span class="text-white/30 text-xs absolute top-2 right-2">Back</span>
                <img src="https://placehold.co/400x300/333/666?text=Back+View" class="w-full h-full object-cover opacity-80" />
            </div>
            <div class="bg-gray-800 relative flex items-center justify-center overflow-hidden">
                <span class="text-white/30 text-xs absolute bottom-2 left-2">Left</span>
                <img src="https://placehold.co/400x300/333/666?text=Left+Repeater" class="w-full h-full object-cover opacity-80" />
            </div>
            <div class="bg-gray-800 relative flex items-center justify-center overflow-hidden">
                <span class="text-white/30 text-xs absolute bottom-2 right-2">Right</span>
                <img src="https://placehold.co/400x300/333/666?text=Right+Repeater" class="w-full h-full object-cover opacity-80" />
            </div>
        </div>

        <!-- Telemetry Data Panel -->
        <div class="bg-black text-white px-4 py-3 border-t border-gray-800">
            <!-- Header: Time -->
            <div class="text-xs text-gray-400 mb-1 font-mono">{{ telemetry.timestamp }}</div>
            
            <!-- Main Stats Row -->
            <div class="flex items-center justify-between mb-2">
                <div class="flex items-center gap-4">
                    <div class="text-4xl font-bold font-mono">{{ telemetry.speed }} <span class="text-base font-normal text-gray-400">km/h</span></div>
                    <!-- Steering Wheel -->
                    <div class="relative w-8 h-8 flex items-center justify-center">
                         <div class="i-mdi-steering text-2xl text-white" :style="{ transform: `rotate(${telemetry.steeringAngle}deg)` }"></div>
                    </div>
                    <!-- Heading/Compass -->
                    <div class="w-8 h-8 rounded-full border border-gray-600 flex items-center justify-center bg-gray-900">
                        <div class="i-mdi-navigation text-blue-500 text-sm" style="transform: rotate(45deg)"></div>
                    </div>
                </div>
                
                <div class="flex items-center gap-2">
                    <div class="bg-blue-600 text-white text-[10px] px-1.5 py-0.5 rounded font-bold">{{ telemetry.driveMode }}</div>
                    <div class="bg-green-600 text-white text-[10px] w-5 h-5 flex items-center justify-center rounded-full font-bold">{{ telemetry.gear }}</div>
                </div>
            </div>

            <!-- Toggle Details -->
            <div class="flex items-center gap-1 text-xs text-gray-400 cursor-pointer mb-2" @click="showDetails = !showDetails">
                <span>{{ showDetails ? '收起详细数据' : '展开详细数据' }}</span>
                <div :class="showDetails ? 'i-mdi-chevron-up' : 'i-mdi-chevron-down'"></div>
            </div>

            <!-- Detailed Metrics -->
            <div v-if="showDetails" class="grid grid-cols-1 gap-1 text-xs text-gray-300 font-mono pl-1">
                <div>车速: {{ telemetry.speed }} km/h</div>
                <div>挡位: {{ telemetry.gear }}</div>
                <div>驾驶模式: {{ telemetry.driveMode }}</div>
                <div>方向盘: {{ telemetry.steeringAngle }}°</div>
                <div>横向加速度 Ax: {{ telemetry.accel.ax }} m/s²</div>
                <div>前后加速度 Ay: {{ telemetry.accel.ay }} m/s²</div>
                <div>垂直加速度 Az: {{ telemetry.accel.az }} m/s²</div>
            </div>
        </div>

        <!-- Playback Controls -->
        <div class="bg-white p-4 shadow-sm relative z-20">
            <div class="flex items-center gap-4">
                <!-- Play/Pause -->
                <button 
                    class="w-8 h-8 flex items-center justify-center bg-blue-500 rounded text-white shadow-md active:scale-95 transition-transform"
                    @click="togglePlay"
                >
                    <div :class="isPlaying ? 'i-mdi-pause' : 'i-mdi-play'" class="text-xl"></div>
                </button>

                <!-- Slider -->
                <div class="flex-1 flex items-center gap-3">
                    <input 
                        type="range" 
                        min="0" 
                        :max="duration" 
                        v-model="currentTime"
                        class="w-full h-1 bg-gray-200 rounded-lg appearance-none cursor-pointer accent-blue-500"
                    />
                    <span class="text-xs text-gray-600 font-medium w-10">{{ formatTime(currentTime) }}</span>
                </div>

                <!-- Speed Control -->
                <div class="relative">
                    <button 
                        class="bg-blue-500 text-white text-xs px-2 py-1 rounded shadow-md font-medium min-w-[36px]"
                        @click="showSpeedMenu = !showSpeedMenu"
                    >
                        {{ playbackRate }}x
                    </button>
                    <!-- Speed Menu -->
                    <div v-if="showSpeedMenu" class="absolute bottom-full right-0 mb-2 bg-white rounded-lg shadow-xl border border-gray-100 overflow-hidden min-w-[60px] flex flex-col">
                        <div 
                            v-for="speed in [0.5, 1, 2, 4, 8, 16, 32]" 
                            :key="speed"
                            class="px-3 py-2 text-xs text-center hover:bg-gray-50 cursor-pointer text-gray-700 border-b border-gray-50 last:border-0"
                            :class="playbackRate === speed ? 'text-blue-500 font-bold' : ''"
                            @click="changeSpeed(speed)"
                        >
                            {{ speed }}x
                        </div>
                    </div>
                </div>
            </div>
        </div>

        <!-- Clip List -->
        <div class="flex-1 overflow-y-auto bg-white mt-2">
            <div v-for="group in clipGroups" :key="group.date">
                <!-- Date Header -->
                <div class="px-4 py-2 text-xs text-gray-500 bg-gray-50 sticky top-0 font-medium">
                    {{ group.date }}
                </div>
                <!-- Clips -->
                <div class="divide-y divide-gray-50">
                    <div 
                        v-for="clip in group.clips" 
                        :key="clip.id"
                        class="px-4 py-3 flex items-center justify-between cursor-pointer active:bg-gray-50 transition-colors"
                        :class="clip.selected ? 'bg-blue-50/50' : ''"
                        @click="selectClip(clip)"
                    >
                        <div class="text-sm font-semibold text-gray-800 font-mono">
                            {{ clip.time }}
                        </div>
                        <div class="flex items-center gap-3">
                            <span class="text-xs text-gray-400 font-mono">{{ clip.duration }}</span>
                            <div v-if="clip.selected" class="w-2 h-2 rounded-full bg-green-500 shadow-sm shadow-green-200"></div>
                            <div v-else class="w-2 h-2"></div>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </div>
</template>

<style scoped>
/* Custom Slider Style if needed, but accent-color works well in modern browsers */
input[type="range"] {
    @apply transition-all;
}
input[type="range"]::-webkit-slider-thumb {
    @apply w-3 h-3 bg-blue-500 rounded-full shadow-sm appearance-none cursor-pointer hover:scale-110 transition-transform;
}
</style>
