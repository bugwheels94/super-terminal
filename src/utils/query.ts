import { QueryClient, QueryFunction, QueryKey, useQuery, UseQueryOptions } from "@tanstack/react-query";
import { ApiError } from "./error";

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: { refetchOnWindowFocus: false },
    // A request that timed out may still have run on the server (running a script,
    // creating something), so a retry would do it again.
    mutations: { retry: false },
  },
});

/** The react-query key `useCachedQuery` stores a query under. */
export const cacheKey = (key: string | QueryKey): QueryKey =>
  Array.isArray(key) ? [...key, "query"] : [key, "query"];

/** A query under `cacheKey(key)`, retried until the server answers, even with an error. */
export const useCachedQuery = <T>(
  key: string | QueryKey,
  queryFn: QueryFunction<T>,
  options: Omit<UseQueryOptions<T, ApiError>, "queryKey" | "queryFn"> = {},
) =>
  useQuery<T, ApiError>({
    queryKey: cacheKey(key),
    queryFn,
    retry: (_, error) => !(error.status >= 400 && error.status <= 500),
    ...options,
  });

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
