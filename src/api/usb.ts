import { convertFileSrc, invoke } from '@tauri-apps/api/core';

export function has_usb_drive(): Promise<boolean> {
    return invoke<boolean>('has_usb_drive_cmd');
}

export function select_usb_folder(forceSelect = false): Promise<string | null> {
    return invoke<string | null>('select_usb_folder_cmd', { forceSelect });
}

export interface UsbEntry {
    name: string;
    path: string;
    isDirectory: boolean;
    size: number | null;
    modifiedAt: number | null;
}

export interface UsbDirectory {
    name: string;
    entries: UsbEntry[];
}

export function list_usb_directory(directory: string): Promise<UsbDirectory> {
    return invoke<UsbDirectory>('list_usb_directory_cmd', { directory });
}

export async function read_usb_file(path: string, offset: number, length: number): Promise<Uint8Array> {
    const bytes = await invoke<number[]>('read_usb_file_cmd', { path, offset, length });
    return new Uint8Array(bytes);
}

export async function create_usb_video_source(path: string): Promise<{ id: string; size: number; url: string }> {
    const source = await invoke<{ id: string; size: number }>('create_usb_video_source_cmd', { path });
    return { ...source, url: convertFileSrc(source.id, 'usb-video') };
}

export function release_usb_video_source(id: string): Promise<void> {
    return invoke<void>('release_usb_video_source_cmd', { id });
}

/** Save one camera's original MP4 using the native save picker; false means canceled. */
export function export_usb_video(path: string): Promise<boolean> {
    return invoke<boolean>('export_usb_video_cmd', { path });
}
