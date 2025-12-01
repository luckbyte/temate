use serde::{Deserialize, Serialize};

const DEFAULT_FORMAT: &str = "table";
const DEFAULT_INTERVAL_MS: u64 = 1000;
const DEFAULT_MAX_DATA_POINTS: u64 = 1000;
const DEFAULT_REF_ID: &str = "A";

// 调用方只需要提供 SQL，其他参数后端封装
#[derive(Debug, Serialize, Deserialize)]
pub struct GrafanaUserQuery {
    #[serde(rename = "rawSql")]
    pub raw_sql: String,
}

// Grafana API 请求数据结构
#[derive(Debug, Serialize, Deserialize)]
pub struct GrafanaQuery {
    #[serde(rename = "intervalMs")]
    pub interval_ms: Option<u64>,
    pub format: String,
    pub datasource: GrafanaDatasource,
    #[serde(rename = "maxDataPoints")]
    pub max_data_points: Option<u64>,
    #[serde(rename = "rawSql")]
    pub raw_sql: String,
    #[serde(rename = "refId")]
    pub ref_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GrafanaDatasource {
    pub uid: String,
    #[serde(rename = "type")]
    pub datasource_type: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GrafanaRequest {
    pub queries: Vec<GrafanaQuery>,
}

// Grafana API 响应数据结构
#[derive(Debug, Serialize, Deserialize)]
struct GrafanaResponse {
    pub results: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize)]
struct QueryResult {
    pub status: u16,
    pub frames: Vec<Frame>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Frame {
    pub schema: Schema,
    pub data: FrameData,
}

#[derive(Debug, Serialize, Deserialize)]
struct Schema {
    #[serde(rename = "refId")]
    pub ref_id: String,
    pub meta: serde_json::Value,
    pub fields: Vec<Field>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: String,
    #[serde(rename = "typeInfo")]
    pub type_info: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize)]
struct FrameData {
    pub values: Vec<Vec<serde_json::Value>>,
}

// 解析后的结果
#[derive(Debug, Serialize, Deserialize)]
pub struct ParsedGrafanaResult {
    pub ref_id: String,
    pub status: u16,
    pub data: Vec<serde_json::Value>,
    pub field_names: Vec<String>,
}

/// 请求 Grafana API
pub async fn query_grafana_api(
    grafana_url: &str,
    api_key: &str,
    queries: Vec<GrafanaQuery>,
) -> Result<ParsedGrafanaResult, String> {
    let client = reqwest::Client::new();

    let request_body = GrafanaRequest { queries };

    let response = client
        .post(&format!("{}/api/ds/query", grafana_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .header("Content-Type", "application/json")
        .json(&request_body)
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let error_text = response.text().await.unwrap_or_default();
        return Err(format!("Grafana API 返回错误: {} - {}", status, error_text));
    }

    let grafana_response: GrafanaResponse = response
        .json()
        .await
        .map_err(|e| format!("解析响应失败: {}", e))?;

    // 解析结果
    parse_response(grafana_response)
}

/// 根据用户输入构建 Grafana 查询
pub fn build_queries(
    user_queries: Vec<GrafanaUserQuery>,
    datasource: &GrafanaDatasource,
) -> Vec<GrafanaQuery> {
    user_queries
        .into_iter()
        .enumerate()
        .map(|(idx, user_query)| GrafanaQuery {
            interval_ms: Some(DEFAULT_INTERVAL_MS),
            format: DEFAULT_FORMAT.to_string(),
            datasource: datasource.clone(),
            max_data_points: Some(DEFAULT_MAX_DATA_POINTS),
            raw_sql: user_query.raw_sql,
            ref_id: format_ref_id(idx),
        })
        .collect()
}

fn format_ref_id(idx: usize) -> String {
    let _ = idx; // 当前需求固定为同一个 refId
    DEFAULT_REF_ID.to_string()
}

/// 调用 Grafana `/api/datasources`，获取默认数据源（优先默认数据源，否则取第一个）
pub async fn fetch_default_datasource(
    grafana_url: &str,
    api_key: &str,
) -> Result<GrafanaDatasource, String> {
    let client = reqwest::Client::new();
    let response = client
        .get(&format!("{}/api/datasources", grafana_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .map_err(|e| format!("获取数据源失败: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(format!("获取数据源失败: {} - {}", status, text));
    }

    let datasources: Vec<DatasourceItem> = response
        .json()
        .await
        .map_err(|e| format!("解析数据源列表失败: {}", e))?;

    let datasource = datasources
        .iter()
        .find(|ds| ds.is_default.unwrap_or(false))
        .or_else(|| datasources.first())
        .ok_or("Grafana 未返回任何数据源")?;

    Ok(GrafanaDatasource {
        uid: datasource.uid.clone(),
        datasource_type: datasource.datasource_type.clone(),
    })
}

#[derive(Debug, Deserialize)]
struct DatasourceItem {
    uid: String,
    #[serde(rename = "type")]
    datasource_type: String,
    #[serde(default, rename = "isDefault")]
    is_default: Option<bool>,
}

/// 解析 Grafana API 响应
fn parse_response(response: GrafanaResponse) -> Result<ParsedGrafanaResult, String> {
    // 获取第一个查询结果（通常只有一个 refId）
    let results_obj = response
        .results
        .as_object()
        .ok_or("响应格式错误: results 不是对象")?;

    // 获取第一个结果（通常是 "A"）
    let (ref_id, result_value) = results_obj.iter().next().ok_or("响应中没有查询结果")?;

    let query_result: QueryResult = serde_json::from_value(result_value.clone())
        .map_err(|e| format!("解析查询结果失败: {}", e))?;

    // 获取第一个 frame
    let frame = query_result.frames.first().ok_or("查询结果中没有数据帧")?;

    // 提取字段名
    let field_names: Vec<String> = frame.schema.fields.iter().map(|f| f.name.clone()).collect();

    // 提取数据值
    let mut parsed_data = Vec::new();

    if !frame.data.values.is_empty() {
        // 获取行数（所有字段的值的长度应该相同）
        let row_count = frame.data.values[0].len();

        // 为每一行创建一个对象
        for row_idx in 0..row_count {
            let mut row_obj = serde_json::Map::new();
            for (col_idx, field) in frame.schema.fields.iter().enumerate() {
                if col_idx < frame.data.values.len() {
                    let value = frame.data.values[col_idx]
                        .get(row_idx)
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    row_obj.insert(field.name.clone(), value);
                }
            }
            parsed_data.push(serde_json::Value::Object(row_obj));
        }
    }

    Ok(ParsedGrafanaResult {
        ref_id: ref_id.clone(),
        status: query_result.status,
        data: parsed_data,
        field_names,
    })
}
