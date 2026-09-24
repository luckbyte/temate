import { invoke } from '@tauri-apps/api/core';
import { dataToMaps } from '../utils/dataUtil';
import type { ApiResponse } from '../types/types';

export interface TripStatistics {
    summary: Map<string, unknown>;
    elevation: Map<string, unknown>;
    recovery: Map<string, unknown>;
    curve: Map<string, unknown>[];
}

//行程记录列表
export async function trip_records(offset = 0, limit = 20) {
    const rawSql = `
        WITH data AS (
            SELECT
                round(extract(epoch FROM start_date)) * 1000 AS start_date_ts,
                round(extract(epoch FROM end_date)) * 1000 AS end_date_ts,
                car.id AS car_id,
                CASE WHEN start_geofence.id IS NULL THEN CONCAT('new?lat=', start_position.latitude, '&lng=', start_position.longitude)
                     WHEN start_geofence.id IS NOT NULL THEN CONCAT(start_geofence.id, '/edit')
                END AS start_path,
                CASE WHEN end_geofence.id IS NULL THEN CONCAT('new?lat=', end_position.latitude, '&lng=', end_position.longitude)
                     WHEN end_geofence.id IS NOT NULL THEN CONCAT(end_geofence.id, '/edit')
                END AS end_path,
                TO_CHAR((duration_min * INTERVAL '1 minute'), 'HH24:MI') AS duration_str,
                drives.id AS drive_id,
                start_date,
                COALESCE(start_geofence.name, CONCAT_WS(', ', COALESCE(start_address.name, nullif(CONCAT_WS(' ', start_address.road, start_address.house_number), '')), start_address.city)) AS start_address,
                COALESCE(end_geofence.name, CONCAT_WS(', ', COALESCE(end_address.name, nullif(CONCAT_WS(' ', end_address.road, end_address.house_number), '')), end_address.city)) AS end_address,
                duration_min,
                distance,
                start_rated_range_km,
                end_rated_range_km,
                start_position.battery_level AS start_battery_level,
                end_position.battery_level AS end_battery_level,
                start_position.latitude AS start_latitude,
                start_position.longitude AS start_longitude,
                end_position.latitude AS end_latitude,
                end_position.longitude AS end_longitude,
                false AS reduced_range,
                true AS is_sufficiently_precise,
                NULLIF(GREATEST(start_rated_range_km - end_rated_range_km, 0), 0) AS range_diff,
                car.efficiency AS car_efficiency,
                outside_temp_avg,
                distance / NULLIF(duration_min, 0) * 60 AS avg_speed,
                speed_max,
                power_max
            FROM drives
            LEFT JOIN addresses start_address ON start_address_id = start_address.id
            LEFT JOIN addresses end_address ON end_address_id = end_address.id
            LEFT JOIN positions start_position ON start_position_id = start_position.id
            LEFT JOIN positions end_position ON end_position_id = end_position.id
            LEFT JOIN geofences start_geofence ON start_geofence_id = start_geofence.id
            LEFT JOIN geofences end_geofence ON end_geofence_id = end_geofence.id
            LEFT JOIN cars car ON car.id = drives.car_id
            WHERE drives.car_id = 1
                AND convert_km(distance::numeric, 'km') >= 0
                AND convert_km(distance::numeric, 'km') / NULLIF(duration_min, 0) * 60 >= 0
                AND ('-1' = '-1' OR start_geofence.id IN (-1) OR end_geofence.id IN (-1))
            ORDER BY start_date DESC, drives.id DESC
            LIMIT ${limit} OFFSET ${offset}
        )
        SELECT
            start_date_ts,
            end_date_ts,
            car_id,
            start_path,
            end_path,
            duration_str,
            drive_id,
            start_date,
            start_address,
            end_address,
            duration_min,
            convert_km(distance::numeric, 'km') AS distance_km,
            convert_km(start_rated_range_km::numeric, 'km') AS start_range_km,
            convert_km(end_rated_range_km::numeric, 'km') AS end_range_km,
            start_battery_level AS "% Start",
            end_battery_level AS "% End",
            convert_celsius(outside_temp_avg, 'C') AS outside_temp_C,
            convert_km(avg_speed::numeric, 'km') AS speed_avg_km,
            convert_km(speed_max::numeric, 'km') AS speed_max_km,
            power_max,
            reduced_range AS has_reduced_range,
            start_latitude,
            start_longitude,
            end_latitude,
            end_longitude,
            CASE WHEN is_sufficiently_precise THEN
                (range_diff * car_efficiency) / NULLIF(distance, 0) * 1000
            END AS efficiency,
            range_diff * car_efficiency AS "consumption_kWh"
        FROM data
        ORDER BY start_date DESC, drive_id DESC
    `;
    const res = await invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql }] });
    return dataToMaps(res);
}

export async function trip_statistics(driveId: string): Promise<TripStatistics | null> {
    const id = Number(driveId);
    if (!/^[1-9]\d*$/.test(driveId) || !Number.isSafeInteger(id)) {
        throw new Error('无效的行程编号');
    }

    const summarySql = `
        SELECT
            drives.id AS drive_id,
            round(extract(epoch FROM start_date)) * 1000 AS start_date_ts,
            round(extract(epoch FROM end_date)) * 1000 AS end_date_ts,
            COALESCE(start_geofence.name, CONCAT_WS(', ', COALESCE(start_address.name, nullif(CONCAT_WS(' ', start_address.road, start_address.house_number), '')), start_address.city)) AS start_address,
            COALESCE(end_geofence.name, CONCAT_WS(', ', COALESCE(end_address.name, nullif(CONCAT_WS(' ', end_address.road, end_address.house_number), '')), end_address.city)) AS end_address,
            duration_min,
            convert_km(distance::numeric, 'km') AS distance_km,
            start_position.battery_level AS "% Start",
            end_position.battery_level AS "% End",
            convert_km(start_rated_range_km::numeric, 'km') AS start_range_km,
            convert_km(end_rated_range_km::numeric, 'km') AS end_range_km,
            convert_celsius(outside_temp_avg, 'C') AS outside_temp_c,
            convert_km((distance / NULLIF(duration_min, 0) * 60)::numeric, 'km') AS speed_avg_km,
            convert_km(speed_max::numeric, 'km') AS speed_max_km,
            power_max,
            NULLIF(GREATEST(start_rated_range_km - end_rated_range_km, 0), 0) * car.efficiency / NULLIF(distance, 0) * 1000 AS efficiency,
            NULLIF(GREATEST(start_rated_range_km - end_rated_range_km, 0), 0) * car.efficiency AS "consumption_kWh"
        FROM drives
        LEFT JOIN addresses start_address ON start_address_id = start_address.id
        LEFT JOIN addresses end_address ON end_address_id = end_address.id
        LEFT JOIN positions start_position ON start_position_id = start_position.id
        LEFT JOIN positions end_position ON end_position_id = end_position.id
        LEFT JOIN geofences start_geofence ON start_geofence_id = start_geofence.id
        LEFT JOIN geofences end_geofence ON end_geofence_id = end_geofence.id
        LEFT JOIN cars car ON car.id = drives.car_id
        WHERE drives.car_id = 1 AND drives.id = ${id}
    `;
    const response = await invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql: summarySql }] });
    const summary = dataToMaps(response)[0];
    if (!summary) return null;

    const elevationSql = `
        WITH height AS (
            SELECT elevation - LAG(elevation) OVER (ORDER BY date ASC, id ASC) AS diff
            FROM positions
            WHERE car_id = 1 AND drive_id = ${id}
        )
        SELECT
            ROUND(SUM(CASE WHEN diff > 0 THEN diff WHEN diff IS NOT NULL THEN 0 END)::numeric, 0) AS "UP",
            ROUND(SUM(CASE WHEN diff < 0 THEN -diff WHEN diff IS NOT NULL THEN 0 END)::numeric, 0) AS "DOWN"
        FROM height
    `;
    const recoverySql = `
        WITH data AS (
            SELECT power, extract(epoch FROM date - LAG(date) OVER (ORDER BY date ASC, id ASC)) AS seconds
            FROM positions
            WHERE car_id = 1 AND drive_id = ${id}
        )
        SELECT SUM(CASE WHEN power < 0 THEN -power * seconds / 3600.0 ELSE 0 END) AS recovered_kwh
        FROM data
        WHERE seconds > 0 AND seconds < 1.5
    `;
    const curveSql = `
        SELECT
            round(extract(epoch FROM date) * 1000) AS time,
            speed AS speed_kmh,
            power,
            ideal_battery_range_km AS range_ideal_km,
            est_battery_range_km AS range_estimated_km,
            battery_level,
            usable_battery_level,
            CASE WHEN battery_heater THEN 1 ELSE 0 END AS battery_heater,
            latitude,
            longitude
        FROM positions
        WHERE car_id = 1 AND drive_id = ${id}
        ORDER BY date ASC, id ASC
    `;
    const [elevation, recovery, curve] = await Promise.all([
        invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql: elevationSql }] }),
        invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql: recoverySql }] }),
        invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql: curveSql }] }),
    ]);
    return {
        summary,
        elevation: dataToMaps(elevation)[0],
        recovery: dataToMaps(recovery)[0],
        curve: dataToMaps(curve),
    };
}
