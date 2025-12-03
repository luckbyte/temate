import { invoke } from "@tauri-apps/api/core";
import { GrafanaConfig } from "../types/types";

export async function save_grafana_config(url: string, apiKey: string) {
    await invoke("save_grafana_config_cmd", {
        payload: { grafana_url: url, api_key: apiKey },
      } );
}

export async function load_grafana_config(): Promise<GrafanaConfig> {
    const config = await invoke("load_grafana_config_cmd");
    return config as GrafanaConfig;
}

export async function check_grafana_config(): Promise<boolean> {
    return await invoke("check_grafana_config_cmd");
}

export async function query_grafana(raw_sql: string) {
    return await invoke("query_grafana_cmd", { queries: [{ rawSql: raw_sql }] });
}