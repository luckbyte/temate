export type RangeReader = (offset: number, length: number) => Promise<Uint8Array>;

export interface TeslaTelemetry {
  /** Sample presentation time (player time for readAt), not a telemetry timestamp. */
  sampleTimeSeconds: number;
  version: number;
  frameSequence: string;
  gear: number;
  speedMps: number;
  /** Raw protocol value; the pedal scale and steering units are undocumented. */
  acceleratorPedalPosition: number;
  steeringWheelAngle: number;
  blinkerLeft: boolean;
  blinkerRight: boolean;
  brakeApplied: boolean;
  autopilotState: number;
  latitude: number;
  longitude: number;
  heading: number;
  accelerationX: number;
  accelerationY: number;
  accelerationZ: number;
}

export interface VideoMetadata {
  durationSeconds: number;
  width: number;
  height: number;
  codec: string;
  frameRate: number | null;
  totalSamples: number;
  scannedSamples: number;
  telemetryStatus: 'available' | 'not-found' | 'limited' | 'unsupported' | 'error';
  telemetry: TeslaTelemetry | null;
  telemetryError?: string;
}

const READ_LIMIT = 1024 * 1024;
const DATA_LIMIT = 8 * READ_LIMIT;
const SAMPLE_READ_WINDOW = 4096;
const SAMPLE_READ_LIMIT = 128;
const NAL_LIMIT = 4096;
const SAMPLE_LIMIT = 120;
const BOX_LIMIT = 4096;
const TABLE_LIMIT = 1_000_000;
// Five typed arrays: PTS/offset (8 each), duration/description/order (4 each).
const INDEX_LIMIT = 32 * READ_LIMIT;
const MAX_SAMPLE_AGE = 0.25;

function requireValid(condition: boolean, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

function safe(value: number): number {
  requireValid(Number.isSafeInteger(value) && value >= 0, 'MP4 偏移或大小超出安全范围');
  return value;
}

function bounds(view: DataView, offset: number, length: number): void {
  requireValid(Number.isSafeInteger(offset) && Number.isSafeInteger(length)
    && offset >= 0 && length >= 0 && offset <= view.byteLength - length, 'MP4 或遥测数据被截断');
}

function uint64(view: DataView, offset: number): number {
  bounds(view, offset, 8);
  const value = view.getBigUint64(offset);
  requireValid(value <= BigInt(Number.MAX_SAFE_INTEGER), 'MP4 64 位数值超出安全范围');
  return Number(value);
}

function fourcc(view: DataView, offset: number): string {
  bounds(view, offset, 4);
  return String.fromCharCode(...new Uint8Array(view.buffer, view.byteOffset + offset, 4));
}

interface Box { type: string; start: number; end: number }
interface Table { offset: number; count: number; version: number }
interface Description { codec: string; width: number; height: number; nalLength: number }
interface TelemetryResult {
  status: 'available' | 'not-found' | 'unsupported' | 'error';
  telemetry: TeslaTelemetry | null;
  error?: string;
}
interface SampleIndex {
  times: Float64Array;
  durations: Uint32Array;
  timescale: number;
  endSeconds: number;
  sampleSize: (index: number) => number;
  readSample: (index: number) => Promise<TeslaTelemetry | null>;
}

class UnsupportedTelemetry extends Error {}

function telemetryFailure(error: unknown): TelemetryResult {
  return {
    status: error instanceof UnsupportedTelemetry ? 'unsupported' : 'error',
    telemetry: null,
    error: error instanceof Error ? error.message : '遥测读取失败',
  };
}

export async function inspectDashcamVideo(read: RangeReader, size: number, scanTelemetry = true): Promise<VideoMetadata> {
  const { metadata, index } = await parseDashcamVideo(read, size, scanTelemetry ? 'scan' : 'duration');
  if (!index) return metadata;
  let consumed = 0;
  try {
    for (let i = 0; i < index.times.length; i++) {
      const length = index.sampleSize(i);
      if (length > DATA_LIMIT - consumed) break;
      const telemetry = await index.readSample(i);
      consumed += length;
      metadata.scannedSamples++;
      if (telemetry) {
        metadata.telemetry = telemetry;
        metadata.telemetryStatus = 'available';
        return metadata;
      }
    }
    metadata.telemetryStatus = metadata.scannedSamples < metadata.totalSamples ? 'limited' : 'not-found';
  } catch (error) {
    const failure = telemetryFailure(error);
    metadata.telemetryStatus = failure.status;
    metadata.telemetryError = failure.error;
  }
  return metadata;
}

/** Index only: no SEI is read until readAt. Metadata remains an unscanned snapshot. */
export async function createDashcamTelemetryReader(read: RangeReader, size: number): Promise<{
  metadata: VideoMetadata;
  readAt: (seconds: number) => Promise<{
    status: 'available' | 'not-found' | 'unsupported' | 'error';
    telemetry: TeslaTelemetry | null;
    error?: string;
  }>;
}> {
  const { metadata, index } = await parseDashcamVideo(read, size, 'index');
  const duration = metadata.durationSeconds;
  const unavailable: TelemetryResult = metadata.telemetryStatus === 'unsupported'
    ? { status: 'unsupported', telemetry: null, error: metadata.telemetryError }
    : { status: 'not-found', telemetry: null };
  const absent = (): TelemetryResult => ({ status: 'not-found', telemetry: null });
  // Decode order need not be presentation order (signed ctts / B-frames).
  const order = new Uint32Array(index?.times.length ?? 0);
  for (let i = 0; i < order.length; i++) order[i] = i;
  if (index) order.sort((a, b) => index.times[a] - index.times[b] || a - b);
  let busy = false;
  let cachedIndex = -1;
  let cached: TelemetryResult | undefined;
  const copy = (value: TelemetryResult): TelemetryResult => ({
    ...value, telemetry: value.telemetry ? { ...value.telemetry } : null,
  });
  return {
    metadata,
    readAt: async seconds => {
      if (!Number.isFinite(seconds)) return telemetryFailure(new Error('播放时间无效'));
      if (seconds < 0 || seconds >= duration) return absent();
      if (!index) return copy(unavailable);
      if (seconds >= index.endSeconds) return absent();
      let low = 0;
      let high = order.length;
      while (low < high) {
        const mid = (low + high) >>> 1;
        if (index.times[order[mid]] / index.timescale <= seconds) low = mid + 1;
        else high = mid;
      }
      if (!low) return absent();
      const sample = order[low - 1];
      const start = index.times[sample] / index.timescale;
      const end = (index.times[sample] + index.durations[sample]) / index.timescale;
      // Never carry data across a presentation gap, outside the timeline, or >250 ms.
      if (start < 0 || seconds >= end || seconds - start > MAX_SAMPLE_AGE) return absent();
      if (cachedIndex === sample && cached) return copy(cached);
      // No unbounded pending queue or media cache; callers normally await each read.
      if (busy) return telemetryFailure(new Error('另一个遥测样本正在读取'));
      if (index.sampleSize(sample) > DATA_LIMIT) {
        return telemetryFailure(new UnsupportedTelemetry('遥测样本超过 8 MiB 限制'));
      }
      busy = true;
      try {
        const telemetry = await index.readSample(sample);
        cached = { status: telemetry ? 'available' : 'not-found', telemetry };
        cachedIndex = sample;
        // Deliberately do not fall back: an absent current sample clears old data.
        return copy(cached);
      } catch (error) {
        return telemetryFailure(error);
      } finally {
        busy = false;
      }
    },
  };
}

async function parseDashcamVideo(read: RangeReader, size: number, mode: 'scan' | 'duration' | 'index'):
Promise<{ metadata: VideoMetadata; index?: SampleIndex }> {
  safe(size);
  requireValid(size >= 8, 'MP4 文件过短');
  const readBytes = async (offset: number, length: number): Promise<Uint8Array> => {
    safe(offset);
    safe(length);
    requireValid(length <= DATA_LIMIT && offset <= size - length, 'MP4 读取范围无效或超限');
    const result = new Uint8Array(length);
    for (let done = 0; done < length;) {
      const count = Math.min(READ_LIMIT, length - done);
      const bytes = await read(offset + done, count);
      requireValid(bytes instanceof Uint8Array && bytes.length === count, 'MP4 读取数据不完整');
      result.set(bytes, done);
      done += count;
    }
    return result;
  };

  let moov: Box | undefined;
  let fragmented = false;
  const media: Box[] = [];
  for (let offset = 0, count = 0; offset < size; count++) {
    requireValid(count < BOX_LIMIT, 'MP4 顶层 box 数量超限');
    const header = await readBytes(offset, 8);
    const view = new DataView(header.buffer);
    let length = view.getUint32(0);
    let headerSize = 8;
    if (length === 1) {
      const extended = await readBytes(offset + 8, 8);
      length = uint64(new DataView(extended.buffer), 0);
      headerSize = 16;
    } else if (length === 0) {
      length = size - offset;
    }
    requireValid(length >= headerSize && length <= size - offset, 'MP4 box 大小无效');
    const box = { type: fourcc(view, 4), start: offset + headerSize, end: offset + length };
    if (box.type === 'moov') {
      requireValid(!moov, 'MP4 包含重复 moov');
      requireValid(length <= DATA_LIMIT, 'MP4 moov 超过 8 MiB 限制');
      moov = box;
    } else if (box.type === 'mdat') {
      media.push(box);
    } else if (box.type === 'moof') {
      fragmented = true;
    }
    offset = box.end;
  }
  requireValid(!!moov, 'MP4 缺少 moov');
  const bytes = await readBytes(moov.start, moov.end - moov.start);
  const view = new DataView(bytes.buffer);
  let boxCount = 0;
  const children = (start: number, end: number): Box[] => {
    bounds(view, start, end - start);
    const result: Box[] = [];
    while (start < end) {
      requireValid(++boxCount <= BOX_LIMIT * 4 && end - start >= 8, 'MP4 子 box 数量超限或被截断');
      let length = view.getUint32(start);
      let header = 8;
      if (length === 1) {
        requireValid(end - start >= 16, 'MP4 扩展 box 被截断');
        length = uint64(view, start + 8);
        header = 16;
      } else if (length === 0) length = end - start;
      requireValid(length >= header && length <= end - start, 'MP4 子 box 大小无效');
      result.push({ type: fourcc(view, start + 4), start: start + header, end: start + length });
      start += length;
    }
    return result;
  };
  const unique = (boxes: Box[], type: string, required = true): Box | undefined => {
    const found = boxes.filter(box => box.type === type);
    requireValid(found.length <= 1 && (!required || found.length === 1), `MP4 ${type} 缺失或重复`);
    return found[0];
  };
  const fullBox = (box: Box, minimum: number, versions = [0]): number => {
    requireValid(box.end - box.start >= minimum, `MP4 ${box.type} 被截断`);
    const version = view.getUint8(box.start);
    requireValid(versions.includes(version), `MP4 ${box.type} 版本不支持`);
    requireValid((view.getUint32(box.start) & 0xffffff) === 0, `MP4 ${box.type} 标志无效`);
    return version;
  };
  const table = (box: Box, stride: number, versions = [0]): Table => {
    const version = fullBox(box, 8, versions);
    const count = view.getUint32(box.start + 4);
    requireValid(count <= TABLE_LIMIT && box.end - box.start === 8 + stride * count,
      `MP4 ${box.type} 表大小无效或超限`);
    return { offset: box.start + 8, count, version };
  };

  const root = children(0, bytes.length);
  fragmented ||= !!unique(root, 'mvex', false);
  let track: Box[] | undefined;
  let selectedTrack: Box[] = [];
  for (const trak of root.filter(box => box.type === 'trak')) {
    const trackBoxes = children(trak.start, trak.end);
    const mdia = unique(trackBoxes, 'mdia')!;
    const mdiaBoxes = children(mdia.start, mdia.end);
    const handler = unique(mdiaBoxes, 'hdlr')!;
    fullBox(handler, 24);
    if (fourcc(view, handler.start + 8) === 'vide' && !track) {
      track = mdiaBoxes;
      selectedTrack = trackBoxes;
    }
  }
  requireValid(!!track, 'MP4 缺少视频轨道');
  const mdhd = unique(track, 'mdhd')!;
  const mdhdVersion = fullBox(mdhd, 24, [0, 1]);
  requireValid(mdhd.end - mdhd.start >= (mdhdVersion ? 36 : 24), 'MP4 mdhd 被截断');
  const timescale = view.getUint32(mdhd.start + (mdhdVersion ? 20 : 12));
  requireValid(timescale > 0, 'MP4 视频时间基无效');
  const rawDuration = mdhdVersion
    ? view.getBigUint64(mdhd.start + 24) : BigInt(view.getUint32(mdhd.start + 16));
  const unknownDuration = rawDuration === (mdhdVersion ? 0xffffffffffffffffn : 0xffffffffn);
  requireValid(unknownDuration || rawDuration <= BigInt(Number.MAX_SAFE_INTEGER), 'MP4 时长超出安全范围');
  const mediaDuration = unknownDuration ? 0 : Number(rawDuration);
  const minf = unique(track, 'minf')!;
  const stbl = unique(children(minf.start, minf.end), 'stbl')!;
  const boxes = children(stbl.start, stbl.end);
  const stsd = unique(boxes, 'stsd')!;
  fullBox(stsd, 8);
  const entries = children(stsd.start + 8, stsd.end);
  requireValid(entries.length > 0 && entries.length === view.getUint32(stsd.start + 4), 'MP4 stsd 条目数无效');
  const descriptions: Description[] = entries.map(entry => {
    requireValid(entry.end - entry.start >= 78, 'MP4 视频描述被截断');
    const description = {
      codec: entry.type,
      width: view.getUint16(entry.start + 24),
      height: view.getUint16(entry.start + 26),
      nalLength: 0,
    };
    requireValid(description.width > 0 && description.height > 0, 'MP4 视频尺寸无效');
    if (entry.type !== 'avc1' && entry.type !== 'avc3') return description;
    const avcC = unique(children(entry.start + 78, entry.end), 'avcC')!;
    requireValid(avcC.end - avcC.start >= 7 && view.getUint8(avcC.start) === 1, 'MP4 avcC 无效');
    description.nalLength = (view.getUint8(avcC.start + 4) & 3) + 1;
    requireValid(description.nalLength !== 3, 'MP4 AVC NAL 长度格式无效');
    let position = avcC.start + 6;
    const parameterSets = (count: number): void => {
      for (let i = 0; i < count; i++) {
        requireValid(position + 2 <= avcC.end, 'MP4 avcC 参数集被截断');
        const length = view.getUint16(position);
        position += 2;
        requireValid(length > 0 && length <= avcC.end - position, 'MP4 avcC 参数集大小无效');
        position += length;
      }
    };
    parameterSets(view.getUint8(avcC.start + 5) & 31);
    requireValid(position < avcC.end, 'MP4 avcC 缺少 PPS 数量');
    parameterSets(view.getUint8(position++));
    if (position < avcC.end) {
      requireValid(avcC.end - position >= 4, 'MP4 avcC 扩展被截断');
      position += 3;
      parameterSets(view.getUint8(position++));
    }
    requireValid(position === avcC.end, 'MP4 avcC 包含无效尾部');
    return description;
  });

  const stsz = unique(boxes, 'stsz', !fragmented);
  let totalSamples = 0;
  let fixedSize = 0;
  let sizesOffset = 0;
  if (stsz) {
    fullBox(stsz, 12);
    fixedSize = view.getUint32(stsz.start + 4);
    totalSamples = view.getUint32(stsz.start + 8);
    sizesOffset = stsz.start + 12;
    requireValid((fixedSize > 0 || totalSamples <= TABLE_LIMIT)
      && stsz.end - sizesOffset === (fixedSize ? 0 : totalSamples * 4), 'MP4 stsz 表大小无效或超限');
  }
  const sampleSize = (index: number): number => fixedSize || view.getUint32(sizesOffset + index * 4);
  const canIndex = totalSamples <= TABLE_LIMIT && totalSamples * 28 <= INDEX_LIMIT;
  const indexedSamples = mode === 'duration' ? 0
    : mode === 'index' && canIndex ? totalSamples : Math.min(totalSamples, SAMPLE_LIMIT);
  const times = new Float64Array(indexedSamples);
  const durations = new Uint32Array(indexedSamples);
  let ticks = 0;
  let timingSamples = 0;
  const sttsBox = unique(boxes, 'stts', !fragmented);
  if (sttsBox) {
    const stts = table(sttsBox, 8);
    for (let i = 0; i < stts.count; i++) {
      const count = view.getUint32(stts.offset + i * 8);
      const delta = view.getUint32(stts.offset + i * 8 + 4);
      requireValid(count > 0, 'MP4 stts 包含空条目');
      for (let j = 0; j < Math.min(count, indexedSamples - timingSamples); j++) {
        times[timingSamples + j] = ticks + j * delta;
        durations[timingSamples + j] = delta;
      }
      ticks = safe(ticks + safe(count * delta));
      timingSamples = safe(timingSamples + count);
    }
    requireValid(timingSamples === totalSamples, 'MP4 stts 与 stsz 样本数不一致');
  }
  const cttsBox = unique(boxes, 'ctts', false);
  if (cttsBox) {
    const ctts = table(cttsBox, 8, [0, 1]);
    let index = 0;
    for (let i = 0; i < ctts.count; i++) {
      const count = view.getUint32(ctts.offset + i * 8);
      const offset = ctts.version ? view.getInt32(ctts.offset + i * 8 + 4) : view.getUint32(ctts.offset + i * 8 + 4);
      requireValid(count > 0, 'MP4 ctts 包含空条目');
      for (let j = index; j < Math.min(index + count, times.length); j++) {
        times[j] += offset;
        requireValid(Number.isSafeInteger(times[j]), 'MP4 显示时间超出安全范围');
      }
      index = safe(index + count);
    }
    requireValid(index === totalSamples, 'MP4 ctts 样本数不一致');
  }
  const stscBox = unique(boxes, 'stsc', !fragmented);
  const stsc = stscBox ? table(stscBox, 12) : undefined;
  const usedDescriptions = new Set<number>();
  if (stsc) {
    for (let i = 0; i < stsc.count; i++) {
      const index = view.getUint32(stsc.offset + i * 12 + 8) - 1;
      requireValid(index >= 0 && index < descriptions.length, 'MP4 stsc 视频描述索引无效');
      usedDescriptions.add(index);
    }
  }
  const firstIndex = stsc && stsc.count ? view.getUint32(stsc.offset + 8) - 1 : 0;
  const first = descriptions[firstIndex];
  const activeDescriptions = usedDescriptions.size ? [...usedDescriptions].map(index => descriptions[index]) : [first];
  const result: VideoMetadata = {
    // stts is exact for nonfragmented samples; mdhd also covers empty/fragmented tables.
    durationSeconds: (ticks || mediaDuration) / timescale,
    width: first.width,
    height: first.height,
    codec: first.codec,
    frameRate: ticks > 0 ? totalSamples * timescale / ticks : null,
    totalSamples,
    scannedSamples: 0,
    telemetryStatus: 'not-found',
    telemetry: null,
  };
  if (mode === 'duration') {
    result.telemetryStatus = totalSamples > 0 ? 'limited' : 'not-found';
    return { metadata: result };
  }
  if (fragmented || activeDescriptions.some(description => !description.nalLength)) {
    result.telemetryStatus = 'unsupported';
    result.telemetryError = fragmented ? '暂不支持分片 MP4 的遥测解析'
      : `暂不支持视频编码：${activeDescriptions.filter(description => !description.nalLength).map(description => description.codec).join(', ')}`;
    return { metadata: result };
  }

  let endSeconds = result.durationSeconds;
  if (mode === 'index') {
    result.telemetryStatus = totalSamples > 0 ? 'limited' : 'not-found';
    if (!canIndex) {
      result.telemetryStatus = 'unsupported';
      result.telemetryError = 'MP4 播放时间索引超过样本数或内存限制';
      return { metadata: result };
    }
    let presentationEnd = 0;
    for (let i = 0; i < times.length; i++) {
      const end = times[i] + durations[i];
      requireValid(Number.isSafeInteger(end), 'MP4 显示时间超出安全范围');
      presentationEnd = Math.max(presentationEnd, end);
    }
    result.durationSeconds = Math.max(endSeconds, presentationEnd / timescale);
    const mvhd = unique(root, 'mvhd', false);
    let movieScale = 0;
    if (mvhd) {
      const version = fullBox(mvhd, 100, [0, 1]);
      requireValid(mvhd.end - mvhd.start >= (version ? 112 : 100), 'MP4 mvhd 被截断');
      movieScale = view.getUint32(mvhd.start + (version ? 20 : 12));
      requireValid(movieScale > 0, 'MP4 影片时间基无效');
      const duration = version ? view.getBigUint64(mvhd.start + 24) : BigInt(view.getUint32(mvhd.start + 16));
      if (duration !== (version ? 0xffffffffffffffffn : 0xffffffffn)) {
        requireValid(duration <= BigInt(Number.MAX_SAFE_INTEGER), 'MP4 影片时长超出安全范围');
        result.durationSeconds = Number(duration) / movieScale;
      }
    }
    endSeconds = result.durationSeconds;
    const edts = unique(selectedTrack, 'edts', false);
    if (edts) {
      const elst = unique(children(edts.start, edts.end), 'elst')!;
      requireValid(elst.end - elst.start >= 4, 'MP4 elst 被截断');
      const version = view.getUint8(elst.start);
      if (version > 1) {
        result.telemetryStatus = 'unsupported';
        result.telemetryError = '暂不支持此 MP4 elst 编辑列表版本';
        return { metadata: result };
      }
      const edits = table(elst, version ? 20 : 12, [0, 1]);
      // Only a single rate-1 edit starting at media time zero preserves player time.
      // Empty edits, trims, repeats and rate changes must never silently use media PTS.
      const at = edits.offset;
      const identity = edits.count === 1 && movieScale > 0
        && (version ? view.getBigInt64(at + 8) === 0n : view.getInt32(at + 4) === 0)
        && view.getInt16(at + (version ? 16 : 8)) === 1
        && view.getInt16(at + (version ? 18 : 10)) === 0;
      if (!identity) {
        result.telemetryStatus = 'unsupported';
        result.telemetryError = '暂不支持此 MP4 elst 编辑列表的播放时间映射';
        return { metadata: result };
      }
      const editDuration = version ? uint64(view, at) : view.getUint32(at);
      endSeconds = Math.min(endSeconds, editDuration / movieScale);
    }
  }

  requireValid(!!stsc, 'MP4 缺少 stsc');
  const stco = unique(boxes, 'stco', false);
  const co64 = unique(boxes, 'co64', false);
  requireValid(!!stco !== !!co64, 'MP4 必须包含一个 stco 或 co64');
  const chunkTable = table((stco || co64)!, co64 ? 8 : 4);
  requireValid((totalSamples === 0 && stsc.count === 0 && chunkTable.count === 0)
    || (totalSamples > 0 && stsc.count > 0 && chunkTable.count > 0), 'MP4 样本与分块表不一致');
  const offsets = new Float64Array(indexedSamples);
  const descriptionIndices = new Uint32Array(indexedSamples);
  let sampleIndex = 0;
  for (let run = 0; run < stsc.count; run++) {
    const at = stsc.offset + run * 12;
    const firstChunk = view.getUint32(at);
    const perChunk = view.getUint32(at + 4);
    const description = view.getUint32(at + 8);
    const nextChunk = run + 1 < stsc.count ? view.getUint32(at + 12) : chunkTable.count + 1;
    requireValid((run !== 0 || firstChunk === 1) && firstChunk > 0 && nextChunk > firstChunk
      && nextChunk <= chunkTable.count + 1 && perChunk > 0
      && description > 0 && description <= descriptions.length, 'MP4 stsc 映射无效');
    requireValid(safe(sampleIndex + safe((nextChunk - firstChunk) * perChunk)) <= totalSamples,
      'MP4 分块样本数超出 stsz');
    for (let chunk = firstChunk; chunk < nextChunk; chunk++) {
      const entry = chunkTable.offset + (chunk - 1) * (co64 ? 8 : 4);
      const offset = co64 ? uint64(view, entry) : view.getUint32(entry);
      let length = 0;
      if (fixedSize) length = safe(fixedSize * perChunk);
      else for (let i = 0; i < perChunk; i++) length = safe(length + sampleSize(sampleIndex + i));
      const end = safe(offset + length);
      // mdat boxes are in file order. Binary search keeps large chunk tables bounded.
      let low = 0;
      let high = media.length;
      while (low < high) {
        const mid = (low + high) >>> 1;
        if (media[mid].start <= offset) low = mid + 1;
        else high = mid;
      }
      requireValid(low > 0 && end <= media[low - 1].end, 'MP4 样本超出 mdat 范围');
      let position = offset;
      for (let i = 0; i < Math.min(perChunk, indexedSamples - sampleIndex); i++) {
        offsets[sampleIndex + i] = position;
        descriptionIndices[sampleIndex + i] = description - 1;
        position = safe(position + sampleSize(sampleIndex + i));
      }
      sampleIndex += perChunk;
    }
  }
  requireValid(sampleIndex === totalSamples, 'MP4 分块表未覆盖全部样本');
  return {
    metadata: result,
    index: {
      times, durations, timescale, endSeconds, sampleSize,
      readSample: async index => inspectAvcSample(
        (offset, length) => readBytes(offsets[index] + offset, length), sampleSize(index),
        descriptions[descriptionIndices[index]].nalLength, times[index] / timescale,
      ),
    },
  };
}

async function inspectAvcSample(read: RangeReader, size: number, lengthSize: number, sampleTime: number): Promise<TeslaTelemetry | null> {
  let buffer: Uint8Array = new Uint8Array(0);
  let bufferStart = 0;
  let ranges = 0;
  const bytesAt = async (offset: number, length: number): Promise<Uint8Array> => {
    const bufferedEnd = bufferStart + buffer.length;
    if (offset >= bufferStart && offset + length <= bufferedEnd) {
      return buffer.subarray(offset - bufferStart, offset - bufferStart + length);
    }
    const retained = offset >= bufferStart && offset < bufferedEnd
      ? buffer.subarray(offset - bufferStart) : new Uint8Array(0);
    const count = Math.min(size - offset, Math.max(SAMPLE_READ_WINDOW, length));
    ranges += Math.ceil((count - retained.length) / READ_LIMIT);
    if (ranges > SAMPLE_READ_LIMIT) throw new UnsupportedTelemetry('遥测样本读取次数超限');
    const next = new Uint8Array(count);
    next.set(retained);
    next.set(await read(offset + retained.length, count - retained.length), retained.length);
    buffer = next;
    bufferStart = offset;
    return buffer.subarray(0, length);
  };
  let found: TeslaTelemetry | null = null;
  let nals = 0;
  for (let position = 0; position < size;) {
    if (++nals > NAL_LIMIT) throw new UnsupportedTelemetry('遥测样本 NAL 数量超限');
    requireValid(size - position >= lengthSize, 'AVC NAL 长度被截断');
    const header = await bytesAt(position, Math.min(lengthSize + 1, size - position));
    let length = 0;
    for (let i = 0; i < lengthSize; i++) length = length * 256 + header[i];
    position += lengthSize;
    requireValid(length > 0 && length <= size - position, 'AVC NAL 边界无效');
    const end = position + length;
    requireValid((header[lengthSize] & 0x80) === 0, 'AVC NAL 头无效');
    // Skip encoded pictures; only SEI bodies need to cross the USB bridge.
    if ((header[lengthSize] & 31) === 6) {
      const data = await bytesAt(position, length);
      const rbsp = new Uint8Array(length - 1);
      let count = 0;
      let zeros = 0;
      for (let i = 1; i < data.length; i++) {
        const byte = data[i];
        if (zeros === 2 && byte === 3) {
          requireValid(i + 1 < data.length && data[i + 1] <= 3, 'SEI 防竞争字节无效');
          zeros = 0;
          continue;
        }
        requireValid(zeros < 2 || byte > 2, 'SEI 缺少防竞争字节');
        rbsp[count++] = byte;
        zeros = byte === 0 ? zeros + 1 : 0;
      }
      let cursor = 0;
      const extended = (): number => {
        let value = 0;
        let byte: number;
        do {
          requireValid(cursor < count, 'SEI 消息头被截断');
          byte = rbsp[cursor++];
          value += byte;
        } while (byte === 255);
        return value;
      };
      while (cursor < count && !(cursor === count - 1 && rbsp[cursor] === 0x80)) {
        const type = extended();
        const size = extended();
        requireValid(size <= count - cursor - 1, 'SEI 声明的消息边界无效');
        const messageEnd = cursor + size;
        if (type === 5 && !found) {
          // The Tesla marker starts the payload; matching inside unrelated data is unsafe.
          let at = cursor;
          while (at < messageEnd && rbsp[at] === 0x42) at++;
          if (at > cursor && at < messageEnd && rbsp[at] === 0x69) {
            requireValid(at - cursor <= 256, 'Tesla SEI 标记长度超限');
            found = decodeTelemetry(rbsp.subarray(at + 1, messageEnd), sampleTime);
          }
        }
        cursor = messageEnd;
      }
      requireValid(cursor === count - 1 && rbsp[cursor] === 0x80, 'SEI 缺少有效 RBSP 结束标记');
    }
    position = end;
  }
  return found;
}

function decodeTelemetry(data: Uint8Array, sampleTime: number): TeslaTelemetry {
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
  let position = 0;
  let fields = 0;
  const varint = (): bigint => {
    let value = 0n;
    for (let i = 0; i < 10; i++) {
      requireValid(position < data.length, 'Tesla protobuf varint 被截断');
      const byte = data[position++];
      requireValid(i !== 9 || byte <= 1, 'Tesla protobuf varint 溢出');
      value |= BigInt(byte & 127) << BigInt(i * 7);
      if (!(byte & 128)) {
        requireValid(i === 0 || byte !== 0, 'Tesla protobuf varint 编码过长');
        return value;
      }
    }
    throw new Error('Tesla protobuf varint 编码过长');
  };
  const uint32 = (): number => {
    const value = varint();
    requireValid(value <= 0xffffffffn, 'Tesla protobuf uint32 溢出');
    return Number(value);
  };
  const tag = (): { field: number; wire: number } => {
    requireValid(++fields <= 65536, 'Tesla protobuf 字段数量超限');
    const key = uint32();
    requireValid(key >= 8, 'Tesla protobuf 字段编号无效');
    return { field: Math.floor(key / 8), wire: key & 7 };
  };
  const advance = (length: number): void => {
    bounds(view, position, length);
    position += length;
  };
  const skip = (field: number, wire: number, depth = 0): void => {
    if (wire === 0) { varint(); return; }
    if (wire === 1) { advance(8); return; }
    if (wire === 2) { const length = uint32(); advance(length); return; }
    if (wire === 5) { advance(4); return; }
    if (wire === 3) {
      requireValid(depth < 16, 'Tesla protobuf 分组嵌套超限');
      while (position < data.length) {
        const next = tag();
        if (next.wire === 4) {
          requireValid(next.field === field, 'Tesla protobuf 分组边界无效');
          return;
        }
        skip(next.field, next.wire, depth + 1);
      }
      throw new Error('Tesla protobuf 分组被截断');
    }
    throw new Error('Tesla protobuf wire type 无效');
  };
  // Recognize a version before assigning schema-specific meaning to other fields.
  let version: number | undefined;
  while (position < data.length) {
    const { field, wire } = tag();
    if (field === 1) {
      requireValid(wire === 0, 'Tesla protobuf 版本字段类型无效');
      version = uint32();
    } else skip(field, wire);
  }
  requireValid(version !== undefined, 'Tesla 遥测缺少版本字段');
  if (version !== 1) throw new UnsupportedTelemetry(`不支持 Tesla 遥测版本 ${version}（仅支持版本 1）`);
  const result: TeslaTelemetry = {
    sampleTimeSeconds: sampleTime, version, frameSequence: '0', gear: 0,
    speedMps: 0, acceleratorPedalPosition: 0, steeringWheelAngle: 0,
    blinkerLeft: false, blinkerRight: false, brakeApplied: false, autopilotState: 0,
    latitude: 0, longitude: 0, heading: 0, accelerationX: 0, accelerationY: 0, accelerationZ: 0,
  };
  const floatFields = ['speedMps', 'acceleratorPedalPosition', 'steeringWheelAngle'] as const;
  const doubleFields = ['latitude', 'longitude', 'heading', 'accelerationX', 'accelerationY', 'accelerationZ'] as const;
  const boolFields = ['blinkerLeft', 'blinkerRight', 'brakeApplied'] as const;
  position = 0;
  fields = 0;
  while (position < data.length) {
    const { field, wire } = tag();
    if (field > 16) { skip(field, wire); continue; }
    const expectedWire = field >= 11 ? 1 : field >= 4 && field <= 6 ? 5 : 0;
    requireValid(wire === expectedWire, `Tesla protobuf 字段 ${field} 类型无效`);
    if (wire === 1 || wire === 5) {
      bounds(view, position, wire === 1 ? 8 : 4);
      const value = wire === 1 ? view.getFloat64(position, true) : view.getFloat32(position, true);
      requireValid(Number.isFinite(value), 'Tesla 遥测包含非有限浮点数');
      if (wire === 1) result[doubleFields[field - 11]] = value;
      else result[floatFields[field - 4]] = value;
      position += wire === 1 ? 8 : 4;
    } else if (field === 1) uint32();
    else if (field === 3) result.frameSequence = varint().toString();
    else if (field >= 7 && field <= 9) result[boolFields[field - 7]] = varint() !== 0n;
    else {
      const value = varint();
      // Preserve forward-compatible uint32 enum values, including signed int32 encodings.
      requireValid(value <= 0xffffffffn || value >= 0xffffffff80000000n, 'Tesla protobuf 枚举溢出');
      const number = value <= 0xffffffffn ? Number(value) : Number(BigInt.asIntN(32, value));
      if (field === 2) result.gear = number;
      else result.autopilotState = number;
    }
  }
  return result;
}
