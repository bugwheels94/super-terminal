import { pool } from './connection';

/** The connection to the server that served this UI. Kept for existing call sites. */
export const ws = pool.local;
