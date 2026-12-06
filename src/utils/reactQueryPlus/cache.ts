import type { QueryClient, QueryKey } from "@tanstack/react-query";

/** The react-query key `useQueryPlus` stores a query under. */
export const cacheKey = (key: string | QueryKey): QueryKey =>
  Array.isArray(key) ? [...key, "query"] : [key, "query"];

/**
 * Update cached data, only if it is loaded: a broadcast that arrives before the first
 * fetch must neither crash nor invent a partial list (the fetch brings the real data).
 */
export function updateCached<T>(client: QueryClient, key: string | QueryKey, update: (old: T) => T) {
  client.setQueryData<T>(cacheKey(key), (old) => (old === undefined ? old : update(old)));
}

export function setCached<T>(client: QueryClient, key: string | QueryKey, value: T) {
  client.setQueryData<T>(cacheKey(key), value);
}
