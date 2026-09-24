<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { useRouter } from 'vue-router';
import { has_usb_drive, select_usb_folder } from '../api/usb';

const backIcon = new URL('../assets/trip/record/back.svg', import.meta.url).href;
const driveIcon = new URL('../assets/usb/drive.svg', import.meta.url).href;
const folderIcon = new URL('../assets/usb/folder.svg', import.meta.url).href;
const router = useRouter();
const initialCheck = ref(true);
const selecting = ref(false);
const errorMessage = ref('');
let requestId = 0;
let detecting = false;

const detectUsb = async () => {
    if (detecting || selecting.value) return;
    detecting = true;
    const request = ++requestId;
    errorMessage.value = '';
    try {
        const connected = await has_usb_drive();
        if (request !== requestId) return;
        if (connected) await router.replace({ name: 'dashcam' });
    } catch (error) {
        if (request !== requestId) return;
        console.error('Failed to detect USB drive:', error);
        errorMessage.value = '无法检测U盘，请重试';
    } finally {
        detecting = false;
        if (request === requestId) initialCheck.value = false;
    }
};

const chooseFolder = async () => {
    if (selecting.value) return;
    const request = ++requestId;
    selecting.value = true;
    errorMessage.value = '';
    try {
        const folder = await select_usb_folder();
        if (request !== requestId || folder === null) return;
        await router.replace({ name: 'dashcam', state: { usbFolder: folder } });
    } catch (error) {
        if (request !== requestId) return;
        console.error('Failed to select USB folder:', error);
        errorMessage.value = '无法打开文件夹选择器，请重试';
    } finally {
        if (request === requestId) selecting.value = false;
    }
};

onMounted(() => {
    detectUsb();
    window.addEventListener('focus', detectUsb);
});
onUnmounted(() => {
    requestId++;
    window.removeEventListener('focus', detectUsb);
});
</script>

<template>
    <div class="usb-page">
        <header class="usb-header">
            <nav aria-label="U盘连接导航">
                <RouterLink :to="{ name: 'home' }" replace class="usb-back" aria-label="返回首页">
                    <img :src="backIcon" alt="" aria-hidden="true">
                    <span>Temate</span>
                </RouterLink>
            </nav>
        </header>
        <main class="usb-content" :aria-busy="initialCheck || selecting">
            <div v-if="initialCheck" class="usb-checking" role="status">
                <div class="usb-skeleton" aria-hidden="true"></div>
                <p>正在检测U盘…</p>
            </div>
            <section v-else class="usb-guide" aria-labelledby="usb-title">
                <img :src="driveIcon" class="usb-drive" alt="" aria-hidden="true">
                <h1 id="usb-title">车机U盘连接</h1>
                <p class="usb-description">请连接U盘后使用</p>
                <button type="button" class="usb-choose" :disabled="selecting" @click="chooseFolder">
                    <img :src="folderIcon" alt="" aria-hidden="true">
                    <span>{{ selecting ? '正在选择…' : '选择U盘文件夹' }}</span>
                </button>
                <div v-if="errorMessage" class="usb-error" role="alert">
                    <p>{{ errorMessage }}</p>
                    <button type="button" class="usb-retry" :disabled="selecting" @click="detectUsb">重新检测</button>
                </div>
            </section>
        </main>
    </div>
</template>

<style scoped>
.usb-page { min-height: 100dvh; display: flex; flex-direction: column; background: #fff; color: #030305; color-scheme: light; font-family: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', sans-serif; }
.usb-header { padding: max(24px, env(safe-area-inset-top)) 20px 8px; }
.usb-back { display: inline-flex; align-items: center; min-height: 44px; margin-left: -4px; padding-right: 8px; color: #2489fb; font-size: 14px; text-decoration: none; }
.usb-back img { width: 16px; height: 16px; }
.usb-content { flex: 1; padding: clamp(64px, 20dvh, 190px) 24px max(32px, env(safe-area-inset-bottom)); }
.usb-guide, .usb-checking { display: flex; flex-direction: column; align-items: center; width: 100%; max-width: 420px; margin-inline: auto; text-align: center; }
.usb-drive { width: 68px; height: 68px; object-fit: contain; }
.usb-guide h1 { margin-top: 16px; font-size: 18px; font-weight: 400; line-height: 27px; }
.usb-description { margin-top: 14px; color: #333; font-size: 14px; line-height: 22px; }
.usb-choose { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 192px; min-height: 44px; max-width: 100%; margin-top: 18px; padding: 10px 18px; border-radius: 6px; background: #2489fb; color: #fff; font-size: 16px; line-height: 24px; cursor: pointer; }
.usb-choose img { width: 16px; height: 16px; flex-shrink: 0; }
.usb-choose:hover:not(:disabled) { background: #147ae8; }
.usb-choose:active:not(:disabled) { transform: translateY(1px); }
.usb-choose:disabled { opacity: 0.65; cursor: wait; }
.usb-back, .usb-choose, .usb-retry { transition: opacity 160ms ease, background-color 160ms ease, transform 160ms ease; }
.usb-back:hover { opacity: 0.75; }
.usb-back:active { opacity: 0.6; }
.usb-back:focus-visible, .usb-choose:focus-visible, .usb-retry:focus-visible { outline: 2px solid #2489fb; outline-offset: 4px; }
.usb-error { margin-top: 16px; color: #b43c32; font-size: 13px; line-height: 20px; }
.usb-retry { min-height: 44px; padding-inline: 12px; color: #2489fb; cursor: pointer; }
.usb-retry:hover { background: #f1f7ff; }
.usb-checking { gap: 22px; color: #8c9098; font-size: 14px; }
.usb-skeleton { width: 48px; height: 68px; border-radius: 10px 10px 24px 24px; background: #edf5ff; animation: usb-pulse 1.2s ease-in-out infinite alternate; }
@keyframes usb-pulse { to { opacity: 0.4; } }
@media (min-width: 800px) {
    .usb-drive { width: 80px; height: 80px; }
    .usb-guide h1 { font-size: 22px; line-height: 32px; }
    .usb-description { font-size: 16px; line-height: 24px; }
    .usb-choose { min-width: 224px; min-height: 48px; }
}
@media (prefers-reduced-motion: reduce) {
    .usb-back, .usb-choose, .usb-retry { transition: none; }
    .usb-skeleton { animation: none; }
}
</style>
