import { invoke } from "@tauri-apps/api/core";
import { dataToMaps } from "../utils/dataUtil";
import { ApiResponse } from "../types/types";

//数据统计
export async function data_statistics(dateStr?: string) {
    const now = dateStr ? new Date(dateStr) : new Date();
    const startDate = new Date(now.getFullYear(), now.getMonth(), 1).toISOString();
    const endDate = new Date(now.getFullYear(), now.getMonth() + 1, 1).toISOString();
    const rawSql = `
        WITH monthly_drives AS (
            SELECT COUNT(*) AS trips,
                SUM(convert_km(distance::numeric, 'km')) AS total_mileage,
                SUM(duration_min) AS total_driving_time_min,
                AVG(CASE WHEN is_sufficiently_precise AND distance > 0
                    THEN (range_diff * car_efficiency) / NULLIF(distance, 0) * 1000
                END) AS avg_energy_consumption,
                SUM(range_diff * car_efficiency) AS total_consumption_kwh
            FROM (
                SELECT drives.distance, drives.duration_min, cars.efficiency AS car_efficiency,
                    duration_min > 1 AND distance > 1 AND (
                        start_position.usable_battery_level IS NULL OR
                        end_position.usable_battery_level IS NULL OR
                        (end_position.battery_level - end_position.usable_battery_level) = 0
                    ) AS is_sufficiently_precise,
                    NULLIF(GREATEST(start_rated_range_km - end_rated_range_km, 0), 0) AS range_diff
                FROM drives
                LEFT JOIN positions start_position ON start_position_id = start_position.id
                LEFT JOIN positions end_position ON end_position_id = end_position.id
                LEFT JOIN cars ON cars.id = drives.car_id
                WHERE drives.car_id = 1
                    AND start_date >= '${startDate}' AND start_date < '${endDate}'
                    AND convert_km(distance::numeric, 'km') >= 0
            ) drive_stats
        ), monthly_charges AS (
            SELECT COUNT(*) AS charges, SUM(charge_energy_added) AS total_charged,
                SUM(charge_energy_used) AS total_energy_used, SUM(COALESCE(cost, 0)) AS total_cost
            FROM charging_processes
            WHERE car_id = 1
                AND start_date >= '${startDate}' AND start_date < '${endDate}'
                AND (charge_energy_added IS NULL OR charge_energy_added > 0)
        ), activities AS (
            SELECT id, 'drive' AS kind, start_date, end_date,
                start_rated_range_km AS start_range, end_rated_range_km AS end_range
            FROM drives
            WHERE car_id = 1 AND start_date < '${endDate}'
            UNION ALL
            SELECT id, 'charge' AS kind, start_date, end_date,
                start_rated_range_km AS start_range, end_rated_range_km AS end_range
            FROM charging_processes
            WHERE car_id = 1 AND start_date < '${endDate}'
        ), first_position AS (
            SELECT id, date, rated_battery_range_km
            FROM positions
            WHERE car_id = 1 AND date < '${endDate}' AND rated_battery_range_km IS NOT NULL
            ORDER BY date, id LIMIT 1
        ), activity_boundaries AS (
            SELECT * FROM activities
            UNION ALL
            SELECT p.id, 'position', p.date, p.date,
                p.rated_battery_range_km, p.rated_battery_range_km
            FROM first_position p
            WHERE NOT EXISTS (SELECT 1 FROM activities a WHERE a.start_date <= p.date)
        ), activity_extents AS (
            SELECT *, MAX(COALESCE(end_date, 'infinity'::timestamp)) OVER (
                ORDER BY start_date, kind, id
                ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
            ) AS previous_end
            FROM activity_boundaries
        ), activity_timeline AS (
            SELECT end_date AS parked_at, end_range AS parked_range,
                LEAD(start_date) OVER activity_order AS next_activity_at,
                LEAD(start_range) OVER activity_order AS next_activity_range
            FROM activity_extents
            -- 嵌套活动的结束点不是停车起点。
            WHERE previous_end IS NULL OR COALESCE(end_date, 'infinity'::timestamp) > previous_end
            WINDOW activity_order AS (ORDER BY start_date, kind, id)
        ), parking_intervals AS (
            SELECT * FROM activity_timeline
            WHERE parked_at IS NOT NULL AND parked_at < '${endDate}'
                AND (next_activity_at IS NULL OR next_activity_at > '${startDate}')
                AND (next_activity_at IS NULL OR next_activity_at > parked_at)
        ), parking_samples AS (
            SELECT
                CASE WHEN parked_at >= '${startDate}' THEN parked_range
                    ELSE first_sample.rated_battery_range_km END AS start_range,
                CASE WHEN next_activity_at IS NOT NULL THEN next_activity_range
                    ELSE last_sample.rated_battery_range_km END AS end_range
            FROM parking_intervals t
            LEFT JOIN LATERAL (
                SELECT p.rated_battery_range_km
                FROM positions p
                WHERE p.car_id = 1 AND t.parked_at < '${startDate}'
                    AND p.date >= '${startDate}'
                    AND p.date < COALESCE(t.next_activity_at, '${endDate}')
                    AND p.rated_battery_range_km IS NOT NULL
                ORDER BY p.date, p.id LIMIT 1
            ) first_sample ON TRUE
            LEFT JOIN LATERAL (
                SELECT p.rated_battery_range_km
                FROM positions p
                WHERE p.car_id = 1 AND t.next_activity_at IS NULL
                    AND p.date >= GREATEST(t.parked_at, '${startDate}')
                    AND p.date < '${endDate}'
                    AND p.rated_battery_range_km IS NOT NULL
                ORDER BY p.date DESC, p.id DESC LIMIT 1
            ) last_sample ON TRUE
        ), monthly_parking AS (
            SELECT SUM(GREATEST(s.start_range - s.end_range, 0) * c.efficiency) AS consumption
            FROM parking_samples s
            JOIN cars c ON c.id = 1
            WHERE s.start_range IS NOT NULL AND s.end_range IS NOT NULL
        )
        SELECT md.trips, COALESCE(md.total_mileage, 0) AS mileage,
            COALESCE(md.total_driving_time_min / 60.0, 0) AS driving_time_hours,
            COALESCE(md.avg_energy_consumption, 0) AS energy_consumption,
            COALESCE(mc.charges, 0) AS charges, COALESCE(mc.total_charged, 0) AS charged,
            COALESCE(mc.total_cost, 0) AS total_cost,
            COALESCE(md.total_consumption_kwh, 0) AS drive_consumption,
            COALESCE(mp.consumption, 0) AS park_consumption,
            COALESCE(md.total_consumption_kwh, 0) + COALESCE(mp.consumption, 0) AS total_consumption,
            COALESCE(mc.total_energy_used, 0) AS total_energy_used
        FROM monthly_drives md
        CROSS JOIN monthly_charges mc
        CROSS JOIN monthly_parking mp
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMaps(res as ApiResponse);
}

//日历详情
export async function calendar_details(dateStr?: string) {
    const now = dateStr ? new Date(dateStr) : new Date();
    const startDate = new Date(now.getFullYear(), now.getMonth(), 1).toISOString();
    const endDate = new Date(now.getFullYear(), now.getMonth() + 1, 1).toISOString();
    const rawSql = `
        WITH daily_drives AS (
    SELECT EXTRACT(DAY FROM start_date AT TIME ZONE 'UTC' AT TIME ZONE 'Asia/Shanghai') as day, COUNT(*) as trips, SUM(convert_km(distance::numeric, 'km')) as mileage,
        SUM(duration_min) as driving_time_min 
    FROM drives
    WHERE car_id = 1 
    AND start_date >= '${startDate}' AND start_date < '${endDate}' AND convert_km(distance::numeric, 'km') >= 0
    GROUP BY EXTRACT(DAY FROM start_date AT TIME ZONE 'UTC' AT TIME ZONE 'Asia/Shanghai')), 
    daily_charges AS (
        SELECT EXTRACT(DAY FROM start_date AT TIME ZONE 'UTC' AT TIME ZONE 'Asia/Shanghai') as day, COUNT(*) as charge_count
        FROM charging_processes
        WHERE car_id = 1 AND start_date >= '${startDate}' AND start_date < '${endDate}' 
            AND (charge_energy_added IS NULL OR charge_energy_added > 0)
        GROUP BY EXTRACT(DAY FROM start_date AT TIME ZONE 'UTC' AT TIME ZONE 'Asia/Shanghai'))
        SELECT COALESCE(dd.day, dc.day) as day, COALESCE(dd.trips, 0) as trips, COALESCE(dd.mileage, 0) as mileage, 
            COALESCE(dd.driving_time_min / 60.0, 0) as driving_time_hours, COALESCE(dc.charge_count, 0) as charge_count
        FROM daily_drives dd FULL OUTER JOIN daily_charges dc ON dd.day = dc.day
        ORDER BY day
    `;
    const res = await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
    return dataToMaps(res as ApiResponse);
}