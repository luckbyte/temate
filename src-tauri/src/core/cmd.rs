use crate::core::config::{
    config_exists, load_grafana_config, save_grafana_config, GrafanaConfig, GrafanaConfigPayload,
};
use crate::core::grafana::{
    build_queries, fetch_default_datasource, query_grafana_api, GrafanaDatasource,
    GrafanaUserQuery, ParsedGrafanaResult,
};
use tauri::AppHandle;

/// 保存 Grafana 配置
#[tauri::command]
pub async fn save_grafana_config_cmd(
    app: AppHandle,
    payload: GrafanaConfigPayload,
) -> Result<GrafanaConfig, String> {
    let datasource = fetch_default_datasource(&payload.grafana_url, &payload.api_key).await?;
    let config = GrafanaConfig {
        grafana_url: payload.grafana_url,
        api_key: payload.api_key,
        datasource_uid: datasource.uid,
        datasource_type: datasource.datasource_type,
    };
    save_grafana_config(&app, &config)?;
    Ok(config)
}

/// 读取 Grafana 配置
#[tauri::command]
pub fn load_grafana_config_cmd(app: AppHandle) -> Result<GrafanaConfig, String> {
    load_grafana_config(&app)
}

/// 检查配置是否存在
#[tauri::command]
pub fn check_grafana_config_cmd(app: AppHandle) -> bool {
    config_exists(&app)
}

/// 查询 Grafana API（使用存储的配置）
#[tauri::command]
pub async fn query_grafana_cmd(
    app: AppHandle,
    queries: Vec<GrafanaUserQuery>,
) -> Result<ParsedGrafanaResult, String> {
    let config = load_grafana_config(&app)?;
    let datasource = GrafanaDatasource {
        uid: config.datasource_uid.clone(),
        datasource_type: config.datasource_type.clone(),
    };
    let prepared_queries = build_queries(queries, &datasource);
    query_grafana_api(&config.grafana_url, &config.api_key, prepared_queries).await
}
