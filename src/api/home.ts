import { invoke } from "@tauri-apps/api/core";
import { dataToMap, dataToMaps } from "../utils/dataUtil";
import { ApiResponse } from "../types/types";

//车辆状态
export async function car_state() {
    const rawSql = `
        SELECT state, start_date FROM states WHERE car_id = 1 ORDER BY start_date DESC LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse);
}

export interface CarStateHistory {
    windowStartMs: number;
    windowEndMs: number;
    intervals: { state: string; startMs: number; endMs: number }[];
}

export async function car_state_history(): Promise<CarStateHistory> {
    const rawSql = `
        WITH window_bounds AS (
            SELECT
                NOW() - INTERVAL '24 hours' AS window_start,
                NOW() AS window_end,
                NOW() - INTERVAL '31 days' AS lookback_start
        ), state_events AS (
            SELECT
                s.start_date AS event_date,
                LOWER(s.state::text) AS state,
                CASE
                    WHEN LOWER(s.state::text) = 'offline' THEN 3
                    WHEN LOWER(s.state::text) = 'asleep' THEN 4
                    WHEN LOWER(s.state::text) = 'online' THEN 5
                    WHEN LOWER(s.state::text) = 'driving' THEN 1
                    WHEN LOWER(s.state::text) = 'charging' THEN 2
                    WHEN LOWER(s.state::text) = 'updating' THEN 6
                    ELSE -1
                END AS event_order
            FROM states s
            CROSS JOIN window_bounds bounds
            WHERE s.car_id = 1
              AND s.start_date <= bounds.window_end
              AND (
                  s.start_date >= bounds.lookback_start
                  OR COALESCE(s.end_date, bounds.window_end) > bounds.window_start
              )

            UNION ALL

            SELECT d.start_date + INTERVAL '1 second', 'driving', 1
            FROM drives d
            CROSS JOIN window_bounds bounds
            WHERE d.car_id = 1
              AND d.start_date <= bounds.window_end
              AND (
                  d.start_date >= bounds.lookback_start
                  OR COALESCE(d.end_date, bounds.window_end) > bounds.window_start
              )

            UNION ALL

            SELECT d.end_date, 'online', 0
            FROM drives d
            CROSS JOIN window_bounds bounds
            WHERE d.car_id = 1
              AND d.end_date IS NOT NULL
              AND d.end_date >= bounds.lookback_start
              AND d.end_date <= bounds.window_end

            UNION ALL

            SELECT cp.start_date + INTERVAL '1 second', 'charging', 2
            FROM charging_processes cp
            CROSS JOIN window_bounds bounds
            WHERE cp.car_id = 1
              AND cp.start_date <= bounds.window_end
              AND (
                  cp.start_date >= bounds.lookback_start
                  OR COALESCE(cp.end_date, bounds.window_end) > bounds.window_start
              )

            UNION ALL

            SELECT cp.end_date, 'online', 0
            FROM charging_processes cp
            CROSS JOIN window_bounds bounds
            WHERE cp.car_id = 1
              AND cp.end_date IS NOT NULL
              AND cp.end_date >= bounds.lookback_start
              AND cp.end_date <= bounds.window_end

            UNION ALL

            SELECT u.start_date + INTERVAL '1 second', 'updating', 6
            FROM updates u
            CROSS JOIN window_bounds bounds
            WHERE u.car_id = 1
              AND u.start_date <= bounds.window_end
              AND (
                  u.start_date >= bounds.lookback_start
                  OR COALESCE(u.end_date, bounds.window_end) > bounds.window_start
              )

            UNION ALL

            SELECT u.end_date, 'online', 0
            FROM updates u
            CROSS JOIN window_bounds bounds
            WHERE u.car_id = 1
              AND u.end_date IS NOT NULL
              AND u.end_date >= bounds.lookback_start
              AND u.end_date <= bounds.window_end
        ), collapsed_events AS (
            SELECT DISTINCT ON (event_date)
                event_date,
                state
            FROM state_events
            WHERE event_date IS NOT NULL
              AND event_order >= 0
            ORDER BY event_date ASC, event_order DESC
        ), seed_event AS (
            SELECT
                bounds.window_start AS event_date,
                previous.state
            FROM window_bounds bounds
            CROSS JOIN LATERAL (
                SELECT state
                FROM collapsed_events event
                WHERE event.event_date <= bounds.window_start
                ORDER BY event.event_date DESC
                LIMIT 1
            ) previous
        ), relevant_events AS (
            SELECT event_date, state FROM seed_event

            UNION ALL

            SELECT
                event.event_date,
                event.state
            FROM collapsed_events event
            CROSS JOIN window_bounds bounds
            WHERE event.event_date > bounds.window_start
              AND event.event_date <= bounds.window_end
        ), resolved_intervals AS (
            SELECT
                event_date AS start_date,
                LEAD(
                    event_date,
                    1,
                    (SELECT window_end FROM window_bounds)
                ) OVER (ORDER BY event_date) AS end_date,
                state
            FROM relevant_events
        )
        SELECT
            state,
            EXTRACT(EPOCH FROM start_date) * 1000 AS start_ms,
            EXTRACT(EPOCH FROM end_date) * 1000 AS end_ms,
            EXTRACT(EPOCH FROM bounds.window_start) * 1000 AS window_start_ms,
            EXTRACT(EPOCH FROM bounds.window_end) * 1000 AS window_end_ms
        FROM window_bounds bounds
        LEFT JOIN resolved_intervals ON end_date > start_date
        ORDER BY start_date ASC
    `;
    const response = await invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql }] });
    if (response.status !== 200) throw new Error(`车辆状态查询失败（${response.status}）`);
    const timestamp = (value: unknown) => typeof value === 'number' || (typeof value === 'string' && value.trim() !== '')
        ? Number(value) : NaN;
    const bounds = response.data[0];
    // Use the database clock even when no state intervals are available.
    const windowStartMs = timestamp(bounds?.window_start_ms);
    const windowEndMs = timestamp(bounds?.window_end_ms);
    if (!Number.isFinite(windowStartMs) || !Number.isFinite(windowEndMs) || windowEndMs <= windowStartMs) {
        throw new Error('车辆状态时间范围无效');
    }
    const intervals = response.data.filter(row => row.state !== null).map(row => {
        const startMs = timestamp(row.start_ms);
        const endMs = timestamp(row.end_ms);
        if (typeof row.state !== 'string' || !Number.isFinite(startMs) || !Number.isFinite(endMs) || endMs <= startMs) {
            throw new Error('车辆状态时间段无效');
        }
        return { state: row.state, startMs, endMs };
    });
    return { windowStartMs, windowEndMs, intervals };
}

//车辆版本
export async function car_version() {
    const rawSql = `
        SELECT version FROM updates WHERE car_id = 1 ORDER BY start_date DESC LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse).get('version');
}

//续航里程
export async function range_km() {
    const rawSql = `
        SELECT convert_km(rated_battery_range_km, 'km') AS range_km 
        FROM positions 
        WHERE car_id = 1  
        AND rated_battery_range_km IS NOT NULL 
        ORDER BY date DESC 
        LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse).get('range_km');
}

//今日里程
export async function today_km() {
    const rawSql = `
        SELECT convert_km((max(odometer) - min(odometer))::numeric, 'km') as consumption_km 
        FROM positions 
        WHERE car_id = '1'
        AND date >= (CURRENT_DATE - INTERVAL '8 hour')  
        AND date < (CURRENT_DATE + INTERVAL '1 day' - INTERVAL '8 hour')
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse).get('consumption_km');
}

//车内外温度
export async function car_temperature() {
    const rawSql = `
        SELECT convert_celsius(outside_temp, 'C') AS driver_temperature_c, 
               convert_celsius(inside_temp, 'C') AS inside_temperature_c 
        FROM positions 
        WHERE driver_temp_setting IS NOT NULL AND inside_temp IS NOT NULL AND car_id = '1' 
        ORDER BY date DESC LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse);
}

//电池状态
export async function battery_status() {
    const rawSql = `
        SELECT battery_level, date FROM 
        (
            SELECT battery_level, date 
            FROM positions WHERE car_id = '1' 
            ORDER BY date DESC 
            LIMIT 1
        ) pos 
        UNION ALL 
        SELECT battery_level, date FROM 
        (
            SELECT battery_level, date 
            FROM charges c 
            JOIN charging_processes p ON p.id = c.charging_process_id 
            WHERE p.car_id = '1' 
            ORDER BY date DESC 
            LIMIT 1
        ) chg 
        ORDER BY date DESC LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse);
}

//胎压状态
export async function tire_pressure_status() {
    const rawSql = `
        SELECT tpms_pressure_fl, tpms_pressure_fr, tpms_pressure_rl, tpms_pressure_rr 
        FROM positions 
        WHERE car_id = 1 AND tpms_pressure_fl IS NOT NULL 
        ORDER BY date DESC
        LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse);
}

//车辆位置
export async function car_location() {
    const rawSql = `
        SELECT latitude, longitude, date
        FROM positions 
        WHERE car_id = 1 AND latitude IS NOT NULL AND longitude IS NOT NULL
        ORDER BY date DESC 
        LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse);
}

//总里程
export async function total_km() {
    const rawSql = `
        SELECT convert_km(odometer::numeric, 'km') as "odometer_km" 
        FROM positions 
        WHERE car_id = 1 AND ideal_battery_range_km IS NOT NULL
        ORDER BY date DESC 
        LIMIT 1
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMap(res as ApiResponse).get('odometer_km');
}

//月度里程
export async function monthly_km() {
    const rawSql = `
        WITH data AS 
        (  
            SELECT duration_min > 1 AND distance > 1 AND 
                (start_position.usable_battery_level IS NULL  OR (end_position.battery_level - end_position.usable_battery_level) = 0) AS is_sufficiently_precise, 
                NULLIF(GREATEST(start_ideal_range_km - end_ideal_range_km, 0), 0) AS range_diff,    
                date_trunc('month', start_date::TIMESTAMP) as local_period, drives.*  
            FROM drives
            LEFT JOIN positions start_position ON start_position_id = start_position.id
            LEFT JOIN positions end_position ON end_position_id = end_position.id
        )
        SELECT  EXTRACT(EPOCH FROM date_trunc('month', local_period)) * 1000 AS date_from,
                EXTRACT(EPOCH FROM date_trunc('month', local_period + ('1 month')::INTERVAL)) * 1000 AS date_to,
                to_char(local_period, 'YYYY Month') AS display, local_period AS date, sum(duration_min) * 60 AS sum_duration_h,
                convert_km(max(end_km)::integer - min(start_km)::integer, 'km') AS sum_distance_km, count(*) AS cnt, 
                sum(distance) / sum(range_diff) AS efficiency
        FROM data
        WHERE car_id = 1
            AND start_date >= date_trunc('month', CURRENT_DATE::timestamp) - INTERVAL '5 months'
            AND start_date < date_trunc('month', CURRENT_DATE::timestamp) + INTERVAL '1 month'
        GROUP BY date
        ORDER BY date;
    `;
    
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMaps(res as ApiResponse);
}