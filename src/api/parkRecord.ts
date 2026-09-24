import { invoke } from '@tauri-apps/api/core';
import { dataToMaps } from '../utils/dataUtil';
import type { ApiResponse } from '../types/types';

export async function park_records(offset = 0, limit = 20): Promise<Map<string, unknown>[]> {
    const rawSql = `
        WITH activities AS (
            SELECT d.id, 'drive' AS kind, d.start_date, d.end_date,
                d.start_rated_range_km AS start_range, d.end_rated_range_km AS end_range,
                sp.battery_level AS start_battery, ep.battery_level AS end_battery,
                d.end_address_id AS address_id, d.end_geofence_id AS geofence_id
            FROM drives d
            LEFT JOIN positions sp ON sp.id = d.start_position_id
            LEFT JOIN positions ep ON ep.id = d.end_position_id
            WHERE d.car_id = 1
            UNION ALL
            SELECT id, 'charge', start_date, end_date,
                start_rated_range_km, end_rated_range_km,
                start_battery_level, end_battery_level, address_id, geofence_id
            FROM charging_processes
            WHERE car_id = 1
        ), first_position AS (
            SELECT id, date, rated_battery_range_km, battery_level
            FROM positions
            WHERE car_id = 1 AND rated_battery_range_km IS NOT NULL
            ORDER BY date, id LIMIT 1
        ), activity_boundaries AS (
            SELECT * FROM activities
            UNION ALL
            SELECT p.id, 'position', p.date, p.date,
                p.rated_battery_range_km, p.rated_battery_range_km,
                p.battery_level, p.battery_level, NULL::integer, NULL::integer
            FROM first_position p
            WHERE NOT EXISTS (SELECT 1 FROM activities a WHERE a.start_date <= p.date)
        ), activity_extents AS (
            SELECT *, MAX(COALESCE(end_date, 'infinity'::timestamp)) OVER (
                ORDER BY start_date, kind, id
                ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
            ) AS previous_end
            FROM activity_boundaries
        ), activity_timeline AS (
            SELECT kind || '-' || id AS id, end_date AS start_date,
                end_range AS start_range, end_battery AS start_battery, address_id, geofence_id,
                LEAD(start_date) OVER activity_order AS next_activity_at,
                LEAD(start_range) OVER activity_order AS next_activity_range,
                LEAD(start_battery) OVER activity_order AS next_activity_battery
            FROM activity_extents
            WHERE previous_end IS NULL OR COALESCE(end_date, 'infinity'::timestamp) > previous_end
            WINDOW activity_order AS (ORDER BY start_date, kind, id)
        ), parking_samples AS (
            SELECT t.id, t.start_date, t.start_range, t.start_battery, t.address_id, t.geofence_id,
                t.next_activity_at IS NULL AS is_ongoing,
                CASE WHEN t.next_activity_at IS NOT NULL THEN t.next_activity_at ELSE p.date END AS end_date,
                CASE WHEN t.next_activity_at IS NOT NULL THEN t.next_activity_range
                    ELSE p.rated_battery_range_km END AS end_range,
                CASE WHEN t.next_activity_at IS NOT NULL THEN t.next_activity_battery
                    ELSE p.battery_level END AS end_battery
            FROM activity_timeline t
            LEFT JOIN LATERAL (
                SELECT date, rated_battery_range_km, battery_level
                FROM positions
                WHERE car_id = 1 AND t.next_activity_at IS NULL AND date >= t.start_date
                ORDER BY date DESC, id DESC LIMIT 1
            ) p ON TRUE
            WHERE t.start_date IS NOT NULL
        ), recent_parks AS (
            SELECT *, EXTRACT(EPOCH FROM end_date - start_date) AS duration_seconds
            FROM parking_samples
            WHERE end_date > start_date
            ORDER BY start_date DESC, id DESC
            LIMIT ${limit} OFFSET ${offset}
        ), parking_metrics AS (
            SELECT r.*, CASE WHEN start_range IS NOT NULL AND end_range IS NOT NULL
                THEN GREATEST(start_range - end_range, 0) * c.efficiency END AS consumption_kwh
            FROM recent_parks r
            JOIN cars c ON c.id = 1
        )
        SELECT r.id, ROUND(EXTRACT(EPOCH FROM r.start_date) * 1000) AS start_date_ts,
            ROUND(EXTRACT(EPOCH FROM r.end_date) * 1000) AS end_date_ts,
            r.is_ongoing, r.duration_seconds / 60.0 AS duration_min,
            COALESCE(NULLIF(g.name, ''), NULLIF(CONCAT_WS(', ',
                COALESCE(NULLIF(a.name, ''), NULLIF(CONCAT_WS(' ', a.road, a.house_number), '')),
                a.city), '')) AS address,
            r.start_battery AS start_battery_level, r.end_battery AS end_battery_level,
            convert_km(r.start_range::numeric, 'km') AS start_range_km,
            convert_km(r.end_range::numeric, 'km') AS end_range_km,
            r.consumption_kwh, r.consumption_kwh * 3600000 / r.duration_seconds AS power_w,
            CASE WHEN sleep.covered_seconds > 0
                THEN COALESCE(sleep.standby_seconds, 0) * 100.0 / r.duration_seconds END AS sleep_ratio,
            sleep.covered_seconds < r.duration_seconds AS sleep_incomplete
        FROM parking_metrics r
        LEFT JOIN addresses a ON a.id = r.address_id
        LEFT JOIN geofences g ON g.id = r.geofence_id
        LEFT JOIN LATERAL (
            SELECT SUM(EXTRACT(EPOCH FROM
                LEAST(COALESCE(s.end_date, r.end_date), r.end_date) - GREATEST(s.start_date, r.start_date)
            )) AS covered_seconds,
                SUM(EXTRACT(EPOCH FROM
                    LEAST(COALESCE(s.end_date, r.end_date), r.end_date) - GREATEST(s.start_date, r.start_date)
                )) FILTER (WHERE s.state IN ('asleep', 'offline')) AS standby_seconds
            FROM states s
            WHERE s.car_id = 1 AND s.start_date < r.end_date
                AND (s.end_date IS NULL OR s.end_date > r.start_date)
        ) sleep ON TRUE
        ORDER BY r.start_date DESC, r.id DESC
    `;
    const response = await invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql }] });
    return dataToMaps(response);
}
