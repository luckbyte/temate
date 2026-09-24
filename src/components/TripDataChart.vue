<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { Ref } from 'vue';

type ChartPoint = { time: number; speed: number | null; power: number | null; battery: number | null };

const props = defineProps<{
    points: ChartPoint[];
}>();

const metrics = [
    { key: 'speed', label: '速度', unit: 'km/h', color: '#2489FB' },
    { key: 'power', label: '功率', unit: 'kW', color: '#FBA124' },
    { key: 'battery', label: '电量', unit: '%', color: '#22C960' },
] as const;

const plot: Ref<HTMLDivElement | null> = ref(null);
const width = ref(350);
const selectedIndex = ref<number | null>(null);
const plotHeight = 120;
const inset = 8;
const gridFractions = [0, 0.25, 0.5, 0.75, 1];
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

function formatTime(time: number) {
    const date = new Date(time);
    return [date.getHours(), date.getMinutes(), date.getSeconds()]
        .map(value => String(value).padStart(2, '0'))
        .join(':');
}

function formatValue(value: number | null) {
    return isValue(value) ? String(Number(value.toFixed(2))) : '—';
}

const series = computed(() => metrics.map((metric, metricIndex) => {
    let min = Infinity;
    let max = -Infinity;
    for (const point of props.points) {
        const value = point[metric.key];
        if (isValue(value)) {
            min = Math.min(min, value);
            max = Math.max(max, value);
        }
    }

    const samples = props.points.map(point => {
        const value = point[metric.key];
        if (!isValue(value)) return null;
        const fraction = max === min ? 0.5 : (value - min) / (max - min);
        return {
            x: xAt(point.time),
            y: plotHeight - inset - fraction * (plotHeight - inset * 2),
        };
    });
    const path: string[] = [];
    const isolated: { x: number; y: number; index: number }[] = [];
    samples.forEach((sample, index) => {
        if (!sample) return;
        path.push(`${samples[index - 1] ? 'L' : 'M'}${sample.x},${sample.y}`);
        if (!samples[index - 1] && !samples[index + 1]) {
            isolated.push({ ...sample, index });
        }
    });

    return { ...metric, samples, path: path.join(' '), isolated, radius: 4.5 - metricIndex * 1.25 };
}));

const hasValues = computed(() => series.value.some(item => item.path.length > 0));
const selectedPoint = computed((): ChartPoint | null => selectedIndex.value === null
    ? null
    : props.points[selectedIndex.value] ?? null);
const selectedX = computed(() => {
    const point: ChartPoint | null = selectedPoint.value;
    return point ? xAt(point.time) : 0;
});
const tooltipWidth = computed(() => Math.min(160, Math.max(0, width.value - 12)));
const tooltipLeft = computed(() => Math.max(6, Math.min(
    selectedX.value - tooltipWidth.value / 2,
    width.value - tooltipWidth.value - 6,
)));
const selectionText = computed(() => {
    const point: ChartPoint | null = selectedPoint.value;
    if (!point) return '使用左右方向键选择采样点';
    return `${formatTime(point.time)}，${metrics.map(metric =>
        `${metric.label} ${formatValue(point[metric.key])}${isValue(point[metric.key]) ? ` ${metric.unit}` : ''}`,
    ).join('，')}`;
});

function selectNearest(event: PointerEvent) {
    const element: HTMLDivElement | null = plot.value;
    if (!props.points.length || !element || !event.isPrimary) return;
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
    if (!props.points.length) return;
    const current = selectedIndex.value ?? 0;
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

watch(() => [props.points, props.points.length], () => { selectedIndex.value = null; });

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
    <section class="trip-data-chart" aria-label="行程数据曲线">
        <ul class="chart-legend" aria-label="图例">
            <li v-for="metric in metrics" :key="metric.key">
                <span class="legend-dot" :style="{ backgroundColor: metric.color }" aria-hidden="true"></span>
                <span>{{ metric.label }} <span class="legend-unit">{{ metric.unit }}</span></span>
            </li>
        </ul>

        <div
            ref="plot"
            class="chart-plot"
            :role="points.length ? 'slider' : 'group'"
            :tabindex="points.length ? 0 : -1"
            aria-label="行程采样点，使用左右方向键切换"
            :aria-valuemin="points.length ? 1 : undefined"
            :aria-valuemax="points.length || undefined"
            :aria-valuenow="points.length ? (selectedIndex ?? 0) + 1 : undefined"
            :aria-valuetext="points.length ? selectionText : undefined"
            @pointermove="selectNearest"
            @pointerdown="onPointerDown"
            @pointerleave="onPointerLeave"
            @focus="points.length && (selectedIndex ??= 0)"
            @blur="selectedIndex = null"
            @keydown="onKeydown"
        >
            <svg v-if="points.length" width="100%" :height="plotHeight" aria-hidden="true">
                <g stroke="#E9EDF2" stroke-width="1" stroke-dasharray="3 4">
                    <template v-for="fraction in gridFractions" :key="fraction">
                        <line
                            :x1="inset" :x2="width - inset"
                            :y1="inset + fraction * (plotHeight - inset * 2)"
                            :y2="inset + fraction * (plotHeight - inset * 2)"
                        />
                        <line
                            :x1="inset + fraction * plotWidth" :x2="inset + fraction * plotWidth"
                            :y1="inset" :y2="plotHeight - inset"
                        />
                    </template>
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
                <g v-if="selectedPoint && selectedIndex !== null">
                    <line
                        :x1="selectedX" :x2="selectedX" :y1="inset" :y2="plotHeight - inset"
                        stroke="#A6AFBC" stroke-width="1" stroke-dasharray="3 3"
                    />
                    <template v-for="item in series" :key="item.key">
                        <circle
                            v-if="item.samples[selectedIndex]"
                            :cx="item.samples[selectedIndex]!.x" :cy="item.samples[selectedIndex]!.y"
                            :r="item.radius" :fill="item.color"
                        />
                    </template>
                </g>
            </svg>
            <div v-if="!points.length || !hasValues" class="chart-empty" role="status">
                {{ points.length ? '暂无有效采样值' : '暂无数据曲线' }}
            </div>
            <div
                v-if="selectedPoint" class="chart-tooltip" aria-hidden="true"
                :style="{ left: `${tooltipLeft}px`, width: `${tooltipWidth}px` }"
            >
                <div class="tooltip-time">{{ formatTime(selectedPoint.time) }}</div>
                <div v-for="metric in metrics" :key="metric.key" class="tooltip-row">
                    <span class="tooltip-label">
                        <span class="legend-dot" :style="{ backgroundColor: metric.color }"></span>
                        {{ metric.label }}
                    </span>
                    <span class="tooltip-value">
                        {{ formatValue(selectedPoint[metric.key]) }}
                        <span v-if="isValue(selectedPoint[metric.key])" class="tooltip-unit">{{ metric.unit }}</span>
                    </span>
                </div>
            </div>
        </div>

        <div v-if="points.length" class="chart-axis" :class="{ 'single-time': firstTime === lastTime }" aria-hidden="true">
            <span>{{ formatTime(firstTime) }}</span>
            <span v-if="lastTime !== firstTime">{{ formatTime(lastTime) }}</span>
        </div>
        <p class="chart-scale-note">各指标独立刻度</p>
    </section>
</template>

<style scoped>
.trip-data-chart {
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

.legend-unit,
.tooltip-unit {
    color: #7c8798;
}

.chart-plot {
    position: relative;
    height: 120px;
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
    display: flex;
    justify-content: space-between;
    padding: 0 8px;
    color: #929ba8;
    font-size: 10px;
    line-height: 16px;
}

.chart-axis.single-time {
    justify-content: center;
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
