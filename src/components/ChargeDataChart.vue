<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { ShallowRef } from 'vue';

type Metric = {
    key: 'power' | 'battery';
    label: string;
    unit: string;
    color: string;
};

type Sample = { x: number; y: number; index: number };
type ChartSeries = Metric & {
    samples: (Sample | null)[];
    path: string;
    isolated: Sample[];
    radius: number;
};

type ChartPoint = { time: number; power: number | null; battery: number | null };

const props = defineProps<{
    points: ChartPoint[];
}>();

const metrics: Metric[] = [
    { key: 'power', label: '充电功率', unit: 'kW', color: '#2489FB' },
    { key: 'battery', label: '百分比', unit: '%', color: '#FBA124' },
];

const plot: Readonly<ShallowRef<HTMLDivElement | null>> = useTemplateRef<HTMLDivElement>('plot');
const width = ref(350);
const selectedIndex = ref<number | null>(null);
const plotHeight = 94;
const inset = 8;
const gridFractions = [0, 1 / 3, 2 / 3, 1];
let resizeObserver: ResizeObserver | undefined;

const firstTime = computed(() => props.points[0]?.time ?? 0);
const lastTime = computed(() => props.points[props.points.length - 1]?.time ?? firstTime.value);
const plotWidth = computed(() => Math.max(0, width.value - inset * 2));

function xAt(time: number) {
    const duration = lastTime.value - firstTime.value;
    return duration > 0
        ? inset + ((time - firstTime.value) / duration) * plotWidth.value
        : width.value / 2;
}

function isValue(value: number | null): value is number {
    return value !== null && Number.isFinite(value);
}

function formatTime(time: number, withSeconds = false) {
    const date = new Date(time);
    const parts = [date.getHours(), date.getMinutes()];
    if (withSeconds) parts.push(date.getSeconds());
    return parts.map(value => String(value).padStart(2, '0')).join(':');
}

function formatValue(value: number | null) {
    return isValue(value) ? String(Number(value.toFixed(2))) : '—';
}

const series = computed<ChartSeries[]>(() => metrics.map((metric, metricIndex) => {
    let min = 0;
    let max = metric.key === 'battery' ? 100 : 0;
    if (metric.key === 'power') {
        for (const point of props.points) {
            if (!isValue(point.power)) continue;
            min = Math.min(min, point.power);
            max = Math.max(max, point.power);
        }
        if (min === max) max = 1;
    }

    const scale = Math.max(Math.abs(min), Math.abs(max), 1);
    const samples = props.points.map((point, index): Sample | null => {
        const value = point[metric.key];
        if (!isValue(value)) return null;
        const fraction = (value / scale - min / scale) / (max / scale - min / scale);
        return {
            x: xAt(point.time),
            y: plotHeight - inset - fraction * (plotHeight - inset * 2),
            index,
        };
    });
    const path: string[] = [];
    const isolated: Sample[] = [];
    samples.forEach((sample, index) => {
        if (!sample) return;
        path.push(`${samples[index - 1] ? 'L' : 'M'}${sample.x},${sample.y}`);
        if (!samples[index - 1] && !samples[index + 1]) isolated.push(sample);
    });

    return { ...metric, samples, path: path.join(' '), isolated, radius: 3.5 - metricIndex };
}));

const hasValues = computed(() => series.value.some(item => item.samples.some(sample => sample !== null)));
const timeTicks = computed(() => {
    if (!props.points.length) return [];
    const count = firstTime.value === lastTime.value ? 1 : Math.max(2, Math.min(
        width.value < 300 ? 4 : 7,
        Math.floor(plotWidth.value / 48) + 1,
    ));
    return Array.from({ length: count }, (_, index) => {
        const time = count === 1 ? firstTime.value
            : firstTime.value + (lastTime.value - firstTime.value) * index / (count - 1);
        return {
            time,
            x: xAt(time),
            anchor: count === 1 ? 'middle' : index === 0 ? 'start' : index === count - 1 ? 'end' : 'middle',
        };
    });
});
const selectedPoint = computed((): ChartPoint | null => selectedIndex.value === null
    ? null
    : props.points[selectedIndex.value] ?? null);
const selectedX = computed(() => {
    const point: ChartPoint | null = selectedPoint.value;
    return point ? xAt(point.time) : 0;
});
const selectedMarkers = computed(() => series.value.flatMap(item => {
    const sample = selectedIndex.value === null ? null : item.samples[selectedIndex.value];
    return sample ? [{ ...sample, key: item.key, color: item.color, radius: item.radius }] : [];
}));
const tooltipWidth = computed(() => Math.min(172, Math.max(0, width.value - 12)));
const tooltipLeft = computed(() => Math.max(6, Math.min(
    selectedX.value - tooltipWidth.value / 2,
    width.value - tooltipWidth.value - 6,
)));
const selectionText = computed(() => {
    const point: ChartPoint | null = selectedPoint.value;
    if (!point) return '使用左右方向键选择采样点';
    return `${formatTime(point.time, true)}，${metrics.map(metric =>
        `${metric.label} ${formatValue(point[metric.key])} ${metric.unit}`,
    ).join('，')}`;
});

function selectNearest(event: PointerEvent) {
    const element: HTMLDivElement | null = plot.value;
    if (!hasValues.value || !element || !event.isPrimary) return;
    const rect = element.getBoundingClientRect();
    width.value = rect.width;
    const fraction = Math.max(0, Math.min(1,
        (event.clientX - rect.left - inset) / Math.max(1, plotWidth.value),
    ));
    const time = firstTime.value + fraction * (lastTime.value - firstTime.value);
    let low = 0;
    let high = props.points.length - 1;
    while (low < high) {
        const middle = Math.floor((low + high) / 2);
        if (props.points[middle].time < time) low = middle + 1;
        else high = middle;
    }
    selectedIndex.value = low > 0 && time - props.points[low - 1].time <= props.points[low].time - time
        ? low - 1
        : low;
}

function onPointerDown(event: PointerEvent) {
    if (!hasValues.value || !event.isPrimary) return;
    selectNearest(event);
    const element: HTMLDivElement | null = plot.value;
    element?.focus({ preventScroll: true });
}

function onPointerLeave(event: PointerEvent) {
    if (event.pointerType === 'mouse' && document.activeElement !== plot.value) {
        selectedIndex.value = null;
    }
}

function onKeydown(event: KeyboardEvent) {
    if (!hasValues.value) return;
    const current = selectedIndex.value ?? (event.key === 'ArrowRight' ? -1 : 0);
    let next: number;
    switch (event.key) {
        case 'ArrowLeft': next = current - 1; break;
        case 'ArrowRight': next = current + 1; break;
        case 'Home': next = 0; break;
        case 'End': next = props.points.length - 1; break;
        case 'Escape':
            event.preventDefault();
            selectedIndex.value = null;
            return;
        default: return;
    }
    event.preventDefault();
    selectedIndex.value = Math.max(0, Math.min(props.points.length - 1, next));
}

watch(() => props.points, () => { selectedIndex.value = null; });

onMounted(() => {
    const element: HTMLDivElement | null = plot.value;
    if (!element) return;
    width.value = element.getBoundingClientRect().width;
    resizeObserver = new ResizeObserver(([entry]) => {
        if (entry) width.value = entry.contentRect.width;
    });
    resizeObserver.observe(element);
});

onBeforeUnmount(() => resizeObserver?.disconnect());
</script>

<template>
    <section class="charge-data-chart" aria-label="充电数据曲线">
        <ul class="chart-legend" aria-label="图例">
            <li v-for="metric in metrics" :key="metric.key">
                <span class="legend-dot" :style="{ backgroundColor: metric.color }" aria-hidden="true"></span>
                <span>{{ metric.label }}</span>
            </li>
        </ul>

        <div
            ref="plot"
            class="chart-plot"
            :role="hasValues ? 'slider' : 'group'"
            :tabindex="hasValues ? 0 : -1"
            aria-label="充电采样点，左右方向键切换，Home 跳至首点，End 跳至末点，Escape 取消选择"
            :aria-orientation="hasValues ? 'horizontal' : undefined"
            :aria-valuemin="hasValues ? 1 : undefined"
            :aria-valuemax="hasValues ? points.length : undefined"
            :aria-valuenow="hasValues ? (selectedIndex ?? 0) + 1 : undefined"
            :aria-valuetext="hasValues ? selectionText : undefined"
            @pointermove="selectNearest"
            @pointerdown="onPointerDown"
            @pointerleave="onPointerLeave"
            @pointercancel="selectedIndex = null"
            @focus="hasValues && (selectedIndex ??= 0)"
            @blur="selectedIndex = null"
            @keydown="onKeydown"
        >
            <svg v-if="hasValues" width="100%" :height="plotHeight" aria-hidden="true">
                <g stroke="#E9EDF2" stroke-width="1" stroke-dasharray="3 4">
                    <line
                        v-for="fraction in gridFractions" :key="fraction"
                        :x1="inset" :x2="width - inset"
                        :y1="inset + fraction * (plotHeight - inset * 2)"
                        :y2="inset + fraction * (plotHeight - inset * 2)"
                    />
                </g>
                <g v-for="item in series" :key="item.key">
                    <path
                        :d="item.path" :stroke="item.color" fill="none" stroke-width="1.8"
                        stroke-linecap="round" stroke-linejoin="round"
                    />
                    <circle
                        v-for="sample in item.isolated" :key="sample.index"
                        :cx="sample.x" :cy="sample.y" :r="item.radius" :fill="item.color"
                    />
                </g>
                <g v-if="selectedPoint">
                    <line
                        :x1="selectedX" :x2="selectedX" :y1="inset" :y2="plotHeight - inset"
                        stroke="#A6AFBC" stroke-width="1" stroke-dasharray="3 3"
                    />
                    <circle
                        v-for="marker in selectedMarkers" :key="marker.key"
                        :cx="marker.x" :cy="marker.y" :r="marker.radius" :fill="marker.color"
                    />
                </g>
            </svg>
            <div v-else class="chart-empty" role="status">
                {{ points.length ? '暂无有效充电采样值' : '暂无充电数据曲线' }}
            </div>
            <div
                v-if="hasValues && selectedPoint" class="chart-tooltip" aria-hidden="true"
                :style="{ left: `${tooltipLeft}px`, width: `${tooltipWidth}px` }"
            >
                <div class="tooltip-time">{{ formatTime(selectedPoint.time, true) }}</div>
                <div v-for="metric in metrics" :key="metric.key" class="tooltip-row">
                    <span class="tooltip-label">
                        <span class="legend-dot" :style="{ backgroundColor: metric.color }"></span>
                        {{ metric.label }}
                    </span>
                    <span class="tooltip-value">
                        {{ formatValue(selectedPoint[metric.key]) }}
                        <span class="tooltip-unit">{{ metric.unit }}</span>
                    </span>
                </div>
            </div>
        </div>

        <svg v-if="points.length" class="chart-axis" width="100%" height="18" aria-hidden="true">
            <text v-for="tick in timeTicks" :key="tick.time" :x="tick.x" y="12" :text-anchor="tick.anchor">
                {{ formatTime(tick.time) }}
            </text>
        </svg>
        <p class="chart-scale-note">功率与电量使用独立刻度</p>
    </section>
</template>

<style scoped>
.charge-data-chart {
    width: 100%;
    min-width: 0;
    color: #485365;
    background: #fff;
    font-variant-numeric: tabular-nums;
}

.chart-legend {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 18px;
    margin: 0;
    padding: 0 8px;
    list-style: none;
    font-size: 11px;
    line-height: 16px;
}

.chart-legend li,
.tooltip-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
}

.legend-dot {
    display: inline-block;
    flex: 0 0 5px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
}

.chart-plot {
    position: relative;
    height: 94px;
    margin-top: 8px;
    border-radius: 4px;
    outline: none;
    touch-action: pan-y;
}

.chart-plot:focus-visible {
    outline: 2px solid #2489fb;
    outline-offset: 3px;
}

.chart-plot svg {
    display: block;
    overflow: hidden;
}

.chart-empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: #929ba8;
    font-size: 12px;
    pointer-events: none;
}

.chart-axis {
    display: block;
    overflow: hidden;
    fill: #929ba8;
    font-size: 10px;
}

.chart-scale-note {
    margin: 2px 8px 0;
    color: #929ba8;
    text-align: right;
    font-size: 10px;
    line-height: 14px;
}

.chart-tooltip {
    position: absolute;
    top: 7px;
    z-index: 1;
    box-sizing: border-box;
    max-width: calc(100% - 12px);
    padding: 7px 9px;
    border: 1px solid #e9edf2;
    border-radius: 7px;
    background: rgb(255 255 255 / 96%);
    box-shadow: 0 2px 10px rgb(26 43 67 / 8%);
    font-size: 11px;
    line-height: 19px;
    pointer-events: none;
    animation: tooltip-appear 100ms ease-out;
}

.tooltip-time {
    color: #293647;
    font-weight: 600;
}

.tooltip-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
}

.tooltip-label {
    flex-shrink: 0;
}

.tooltip-value {
    min-width: 0;
    text-align: right;
    overflow-wrap: anywhere;
}

.tooltip-unit {
    color: #7c8798;
}

@keyframes tooltip-appear {
    from { opacity: 0; }
    to { opacity: 1; }
}

@media (prefers-reduced-motion: reduce) {
    .chart-tooltip {
        animation: none;
    }
}
</style>
