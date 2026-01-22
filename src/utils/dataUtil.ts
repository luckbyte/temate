import { ApiResponse } from '../types/types';
export function dataToMap(response: ApiResponse): Map<string, any> {
  return new Map(Object.entries(response.data[0]));
}

export function dataToMaps(response: ApiResponse): Map<string, any>[] {
  return response.data.map((item) => new Map(Object.entries(item)));
}