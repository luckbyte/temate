export interface GrafanaConfig {
    grafanaUrl: string;
    apiKey: string;
}

export interface ApiResponse {
  ref_id: string;
  status: number;
  data: Record<string, any>[];
}