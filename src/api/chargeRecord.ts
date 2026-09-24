import { invoke } from '@tauri-apps/api/core';
import { dataToMaps } from '../utils/dataUtil';
import type { ApiResponse } from '../types/types';

export interface ChargeDetails {
    summary: Map<string, unknown>;
    curve: Map<string, unknown>[];
}

async function queryChargeRecords(chargeId?: number, offset = 0, limit = 20): Promise<Map<string, unknown>[]> {
    const rawSql = `
        WITH data AS (
            SELECT
                round(extract(epoch FROM cp.start_date) * 1000) AS start_date_ts,
                round(extract(epoch FROM cp.end_date) * 1000) AS end_date_ts,
                cp.start_date,
                cp.end_date,
                CONCAT_WS(', ', COALESCE(addresses.name, NULLIF(CONCAT_WS(' ', addresses.road, addresses.house_number), '')), addresses.city) AS address,
                g.name AS geofence_name,
                g.id AS geofence_id,
                p.latitude,
                p.longitude,
                cp.charge_energy_added,
                cp.charge_energy_used,
                cp.duration_min,
                cp.start_battery_level,
                cp.end_battery_level,
                cp.end_rated_range_km - cp.start_rated_range_km AS range_added,
                cp.outside_temp_avg,
                cp.id,
                p.odometer - LAG(p.odometer) OVER (ORDER BY cp.start_date, cp.id) AS distance,
                cars.efficiency,
                cp.car_id,
                cp.cost,
                MAX(c.charger_voltage) AS max_charger_voltage,
                CASE WHEN COUNT(c.id) = 0 THEN NULL
                     WHEN NULLIF(mode() WITHIN GROUP (ORDER BY c.charger_phases), 0) IS NULL THEN 'DC'
                     ELSE 'AC'
                END AS charge_type,
                p.odometer,
                cp.start_rated_range_km,
                cp.end_rated_range_km,
                MAX(c.charger_power) AS max_charger_power
            FROM charging_processes cp
            LEFT JOIN charges c ON cp.id = c.charging_process_id
            LEFT JOIN positions p ON p.id = cp.position_id
            LEFT JOIN cars ON cars.id = cp.car_id
            LEFT JOIN addresses ON addresses.id = cp.address_id
            LEFT JOIN geofences g ON g.id = cp.geofence_id
            WHERE cp.car_id = 1
                ${chargeId === undefined
                    ? "AND (cp.charge_energy_added IS NULL OR cp.charge_energy_added > 0) AND ('-1' = '-1' OR cp.geofence_id IN (-1))"
                    : `AND cp.id = ${chargeId}`}
            GROUP BY 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 19, p.odometer
        )
        SELECT
            start_date_ts,
            end_date_ts,
            car_id,
            id,
            start_date,
            end_date,
            COALESCE(geofence_name, address) AS address,
            charge_type,
            duration_min,
            cost,
            cost / NULLIF(GREATEST(charge_energy_added, charge_energy_used), 0) AS cost_per_kwh,
            charge_energy_added,
            GREATEST(charge_energy_used, charge_energy_added) AS charge_energy_used,
            charge_energy_added / NULLIF(GREATEST(charge_energy_used, charge_energy_added), 0) AS charging_efficiency,
            convert_celsius(outside_temp_avg, 'C') AS outside_temp_avg_c,
            charge_energy_added * 60 / NULLIF(duration_min, 0) AS charge_energy_added_per_hour,
            convert_km(range_added * 60 / NULLIF(duration_min, 0), 'km') AS range_added_per_hour_km,
            convert_km(range_added, 'km') AS range_added_km,
            convert_km(start_rated_range_km, 'km') AS start_range_km,
            convert_km(end_rated_range_km, 'km') AS end_range_km,
            start_battery_level,
            end_battery_level,
            convert_km(odometer::numeric, 'km') AS odometer_km,
            max_charger_voltage,
            max_charger_power,
            latitude,
            longitude
        FROM data
        ${chargeId === undefined ? `WHERE (distance >= 0 OR distance IS NULL)
            AND duration_min >= 0
            AND (charge_type IN ('AC', 'DC') OR charge_type IS NULL)
            AND address ILIKE '%%'` : ''}
        ORDER BY start_date DESC, id DESC
        ${chargeId === undefined ? `LIMIT ${limit} OFFSET ${offset}` : ''}
    `;
    const response = await invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql }] });
    return dataToMaps(response);
}

export async function charge_records(offset = 0, limit = 20): Promise<Map<string, unknown>[]> {
    return queryChargeRecords(undefined, offset, limit);
}

export async function charge_details(chargeId: string): Promise<ChargeDetails | null> {
    const id = Number(chargeId);
    if (!/^[1-9]\d*$/.test(chargeId) || !Number.isSafeInteger(id)) {
        throw new Error('无效的充电记录编号');
    }

    const summary = (await queryChargeRecords(id))[0];
    if (!summary) return null;

    const rawSql = `
        SELECT
            round(extract(epoch FROM c.date) * 1000) AS timestamp,
            c.battery_level,
            c.charger_power,
            CASE WHEN c.battery_heater_on OR c.battery_heater THEN 10 ELSE 0 END AS battery_heater,
            convert_km(c.rated_battery_range_km, 'km') AS range_km,
            c.charger_voltage,
            CASE WHEN c.charger_phases = 2 THEN 3 WHEN c.charger_phases = 1 THEN 1 ELSE 0 END AS charger_phases,
            c.charger_actual_current,
            c.charger_pilot_current,
            convert_celsius(c.outside_temp, 'C') AS outside_temp_c
        FROM charges c
        JOIN charging_processes p ON p.id = c.charging_process_id
        WHERE p.car_id = 1 AND c.charging_process_id = ${id}
        ORDER BY c.date ASC, c.id ASC
    `;
    const response = await invoke<ApiResponse>('query_grafana_cmd', { queries: [{ rawSql }] });
    return { summary, curve: dataToMaps(response) };
}
