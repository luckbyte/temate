import { invoke } from '@tauri-apps/api/core';
import { dataToMaps } from '../utils/dataUtil';
import type { ApiResponse } from '../types/types';

export async function tire_pressure_records(): Promise<Map<string, unknown>[]> {
    const end = new Date();
    const start = new Date(end.getTime() - 30 * 24 * 60 * 60 * 1000);
    const rawSql = `
        WITH ps AS (
            SELECT drive_id, date,
                ROW_NUMBER() OVER (PARTITION BY drive_id ORDER BY date ASC, id ASC) AS seqnum,
                tpms_pressure_fl AS front_left,
                tpms_pressure_fr AS front_right,
                tpms_pressure_rl AS rear_left,
                tpms_pressure_rr AS rear_right
            FROM positions
            WHERE date BETWEEN '${start.toISOString()}' AND '${end.toISOString()}'
                AND tpms_pressure_fl IS NOT NULL
                AND tpms_pressure_fr IS NOT NULL
                AND tpms_pressure_rl IS NOT NULL
                AND tpms_pressure_rr IS NOT NULL
                AND drive_id IS NOT NULL
                AND car_id = 1
        )
        SELECT drive_id, ROUND(EXTRACT(EPOCH FROM date) * 1000) AS date_ts,
            front_left, front_right, rear_left, rear_right
        FROM ps
        WHERE seqnum = 5
        ORDER BY drive_id DESC
        LIMIT 3
    `;
    const response = await invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql }] });
    return dataToMaps(response);
}
