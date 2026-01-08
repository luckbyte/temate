import { invoke } from "@tauri-apps/api/core";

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
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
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
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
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
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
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
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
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
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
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
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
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
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
}

//月度里程
export async function monthly_km() {
    const now = new Date();
    const timeFrom = new Date(now.getFullYear(), now.getMonth() + 1, 0).toISOString;
    const timeTo = new Date(now.getFullYear(), now.getMonth() - 6, 1).toISOString;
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
        WHERE car_id = 1 AND start_date BETWEEN '${timeFrom}' AND '${timeTo}'
        GROUP BY date
        ORDER BY date;
    `;
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: rawSql }] });
}