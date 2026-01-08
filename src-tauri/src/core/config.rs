use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

/// 用户输入的基础配置
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GrafanaConfigPayload {
    pub grafana_url: String,
    pub api_key: String,
}

/// 持久化的完整配置（包含数据源信息）
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GrafanaConfig {
    #[serde(rename = "grafanaUrl")]
    pub grafana_url: String,
    #[serde(rename = "apiKey")]
    pub api_key: String,
    #[serde(rename = "datasourceUid")]
    pub datasource_uid: String,
    #[serde(rename = "datasourceType")]
    pub datasource_type: String,
}

const STORE_NAME: &str = "grafana_config.json";
const CONFIG_KEY: &str = "grafana_config";

/// 保存 Grafana 配置
pub fn save_grafana_config(app: &AppHandle, config: &GrafanaConfig) -> Result<(), String> {
    let store = app
        .store(STORE_NAME)
        .map_err(|e| format!("无法访问 store: {}", e))?;

    let config_value =
        serde_json::to_value(&config).map_err(|e| format!("序列化配置失败: {}", e))?;

    store.set(CONFIG_KEY.to_string(), config_value);

    store
        .save()
        .map_err(|e| format!("保存 store 失败: {}", e))?;

    Ok(())
}

/// 读取 Grafana 配置
pub fn load_grafana_config(app: &AppHandle) -> Result<GrafanaConfig, String> {
    let store = app
        .store(STORE_NAME)
        .map_err(|e| format!("无法访问 store: {}", e))?;

    let config_value = store
        .get(CONFIG_KEY)
        .ok_or("配置不存在，请先设置 Grafana 配置")?;

    let config: GrafanaConfig =
        serde_json::from_value(config_value.clone()).map_err(|e| format!("解析配置失败: {}", e))?;

    Ok(config)
}

/// 检查配置是否存在
pub fn config_exists(app: &AppHandle) -> bool {
    app.store(STORE_NAME)
        .map(|store| store.get(CONFIG_KEY).is_some())
        .unwrap_or(false)
}
