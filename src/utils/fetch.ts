import { pool } from './connection';

/** Request/response over the local connection. Use `conn.fetch` for a specific connection. */
export const fetchSocket = <T>(
	name: string,
	options: { data?: unknown; namespace?: string; forget?: boolean } = {}
): Promise<T> => pool.local.fetch<T>(name, options);
