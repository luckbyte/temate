<script setup lang="ts">
import { ref, onMounted } from 'vue';
import { useRouter, useRoute } from 'vue-router';
import { load_grafana_config, save_grafana_config } from '../api/config';
import { showToast, showSuccessToast, showFailToast } from 'vant';

const router = useRouter();
const route = useRoute();

// Form State
const grafanaUrl = ref('');
const token = ref('');
const tripNotification = ref(true);
const chargeNotification = ref(true);

// Load Config
const initData = async () => {
    try {
        const config = await load_grafana_config();
        if (config) {
            grafanaUrl.value = config.grafanaUrl || '';
            token.value = config.apiKey || '';
        }
    } catch (e) {
        console.error('Failed to load config', e);
        // showFailToast('配置加载失败'); // Quiet fail for first load might be better if empty
    }
};

// Save Config
const handleSave = async () => {
    if (!grafanaUrl.value || !token.value) {
        showToast('请填写完整配置');
        return;
    }

    try {
        await save_grafana_config(grafanaUrl.value, token.value);
        showSuccessToast('验证并保存成功');
    } catch (e) {
        console.error('Failed to save config', e);
        showFailToast('保存失败');
    }
};

const goBack = () => {
    // If we are forced here during init, disable back button or do nothing
    if (route.query.from === 'init') {
        return;
    }
    router.back();
};

onMounted(() => {
    initData();
});
</script>

<template>
    <div class="min-h-screen bg-[#F5F6FA] font-sans">
        <!-- Header -->
        <div class="bg-white px-4 pt-12 pb-4 flex items-center sticky top-0 z-10">
            <!-- Hide back button if from init -->
            <div 
                class="flex items-center text-[#448AFF]" 
                @click="goBack"
            >
                <div class="i-mdi-chevron-left text-3xl"></div>
                <span class="text-base font-medium -ml-1">Temate</span>
            </div>
        </div>

        <div class="p-4 space-y-4">
            <!-- Disclaimer Link -->
            <div class="bg-white rounded-xl p-4 flex items-center justify-between shadow-sm active:bg-gray-50">
                <div class="flex items-center gap-2 text-[#448AFF]">
                    <div class="i-mdi-file-document-outline text-xl"></div>
                    <span class="text-base font-medium">APP免责声明</span>
                </div>
                <div class="i-mdi-chevron-right text-gray-300 text-xl"></div>
            </div>

            <!-- Server Config Card -->
            <div class="bg-white rounded-xl p-5 shadow-sm">
                <div class="flex items-center gap-2 mb-6">
                    <div class="i-mdi-hexagon-outline text-[#448AFF] text-xl"></div>
                    <span class="text-base font-bold text-gray-800">服务器配置</span>
                </div>

                <div class="space-y-5">
                    <!-- URL Input -->
                    <div class="space-y-2">
                        <div class="flex justify-between items-center">
                            <label class="text-sm text-gray-400">服务端URL</label>
                            <div class="i-mdi-information text-[#448AFF] text-sm"></div>
                        </div>
                        <input 
                            v-model="grafanaUrl"
                            type="text" 
                            class="w-full bg-[#F5F7FA] border-none rounded-lg px-4 py-3 text-sm text-gray-800 focus:outline-none focus:ring-1 focus:ring-[#448AFF]"
                            placeholder="http://..."
                        />
                    </div>

                    <!-- Token Input -->
                    <div class="space-y-2">
                        <div class="flex justify-between items-center">
                            <label class="text-sm text-gray-400">Token</label>
                            <div class="i-mdi-information text-[#448AFF] text-sm"></div>
                        </div>
                        <textarea 
                            v-model="token"
                            rows="3"
                            class="w-full bg-[#F5F7FA] border-none rounded-lg px-4 py-3 text-sm text-gray-800 focus:outline-none focus:ring-1 focus:ring-[#448AFF] resize-none leading-relaxed break-all"
                            placeholder="请输入Token"
                        ></textarea>
                    </div>

                    <!-- Save Button -->
                    <button 
                        @click="handleSave"
                        class="w-full bg-[#1989fa] text-white rounded-lg py-3 text-sm font-medium flex items-center justify-center gap-2 active:opacity-90 transition-opacity"
                    >
                        <div class="i-mdi-shield-check-outline text-lg"></div>
                        验证并保存设置
                    </button>
                </div>
            </div>

            <!-- Car Info Card -->
            <div class="bg-white rounded-xl p-5 shadow-sm">
                <div class="flex justify-between items-start mb-4">
                    <span class="text-lg font-bold text-gray-800">大白</span>
                    <div class="i-mdi-car text-[#448AFF] text-xl"></div>
                </div>

                <!-- Car Details -->
                <div class="grid grid-cols-2 gap-y-2 text-xs text-gray-500 mb-6">
                    <div class="flex gap-1">
                        <span>型号:</span>
                        <span class="text-gray-800">Model Y LR AWD</span>
                    </div>
                    <div class="flex gap-1 justify-end">
                        <span>颜色:</span>
                        <span class="text-gray-800">PearlWhite</span>
                    </div>
                    <div class="flex gap-1">
                        <span>VIN:</span>
                        <span class="text-gray-400">LRWGKLHKHLH689</span>
                    </div>
                    <div class="flex gap-1 justify-end">
                        <span>轮毂:</span>
                        <span class="text-gray-400">Apollo19</span>
                    </div>
                </div>

                <!-- Divider -->
                <div class="h-px bg-gray-100 mb-4"></div>

                <!-- Notification Settings -->
                <div class="space-y-4">
                    <div class="text-sm font-medium text-gray-800 mb-2">通知设置</div>
                    
                    <div class="flex justify-between items-center px-2">
                        <span class="text-sm text-gray-600">行程通知</span>
                        <van-switch v-model="tripNotification" size="22px" active-color="#10b981" />
                    </div>

                    <div class="flex justify-between items-center px-2">
                        <span class="text-sm text-gray-600">充电通知</span>
                        <van-switch v-model="chargeNotification" size="22px" active-color="#10b981" />
                    </div>
                </div>
            </div>
        </div>
    </div>
</template>

<style scoped>
/* Optional: if any specific overrides are needed */
</style>
