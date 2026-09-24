import type { UsbDirectory, UsbEntry } from '../api/usb';

export interface DashcamVideo {
    camera: string;
    entry: UsbEntry;
}

export interface DashcamClip {
    id: string;
    date: string;
    time: string;
    folder: string;
    videos: DashcamVideo[];
    files: UsbEntry[];
}

export const cameraNames: Record<string, string> = {
    front: '前方', back: '后方', left_repeater: '左侧', right_repeater: '右侧',
    left: '左侧', right: '右侧', left_pillar: '左柱', right_pillar: '右柱',
};

export function formatVideoTime(seconds: number | undefined): string {
    if (seconds === undefined || !Number.isFinite(seconds)) return '00:00';
    const total = Math.max(0, Math.floor(seconds));
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor(total / 60) % 60;
    const remainder = total % 60;
    return `${hours ? `${hours}:` : ''}${String(minutes).padStart(2, '0')}:${String(remainder).padStart(2, '0')}`;
}

export async function scanDashcamClips(
    root: string,
    list: (path: string) => Promise<UsbDirectory>,
    cancelled: () => boolean,
    progress: (directories: number, clips: number) => void,
): Promise<DashcamClip[]> {
    const queue = [{ path: root, folder: '', depth: 0 }];
    const visited = new Set<string>();
    const clips: DashcamClip[] = [];
    for (let index = 0; index < queue.length; index++) {
        if (cancelled()) return [];
        const current = queue[index];
        if (visited.has(current.path)) continue;
        if (current.depth > 32 || visited.size >= 10000) throw new Error('录像目录层级或数量过多，请选择更具体的 TeslaCam 文件夹。');
        visited.add(current.path);
        const directory = await list(current.path);
        if (cancelled()) return [];
        const folder = current.folder || directory.name;
        const files = directory.entries.filter(entry => !entry.isDirectory && !entry.name.startsWith('._'));
        const groups = new Map<string, DashcamClip>();
        for (const entry of directory.entries) {
            if (entry.isDirectory) {
                queue.push({ path: entry.path, folder: `${folder}/${entry.name}`, depth: current.depth + 1 });
                continue;
            }
            if (!/\.mp4$/i.test(entry.name) || entry.name.startsWith('._')) continue;
            const match = /^(\d{4}-\d{2}-\d{2})_(\d{2}-\d{2}-\d{2})-(.+)\.mp4$/i.exec(entry.name);
            const key = match ? `${match[1]}_${match[2]}` : entry.path;
            let clip = groups.get(key);
            if (!clip) {
                clip = {
                    id: JSON.stringify([current.path, key]),
                    date: match?.[1] ?? '',
                    time: match ? match[2].replace(/-/g, ':') : entry.name,
                    folder, videos: [], files,
                };
                groups.set(key, clip);
            }
            clip.videos.push({ camera: match?.[3].toLowerCase() ?? 'unknown', entry });
        }
        clips.push(...groups.values());
        progress(visited.size, clips.length);
    }
    return clips.sort((a, b) => b.date.localeCompare(a.date) || b.time.localeCompare(a.time) || a.folder.localeCompare(b.folder));
}
