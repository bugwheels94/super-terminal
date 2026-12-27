import { UseMutationOptions, useMutation } from "@tanstack/react-query";
import { ApiError } from "../utils/error";
import { Connection, LOCAL, pool } from "../utils/connection";
import { useMutationPlus } from "../utils/reactQueryPlus/mutation";
import { useQueryPlus } from "../utils/reactQueryPlus/query";
import { addPrefixIfNotEmpty } from "../utils/string";

export type Terminal = {
  id: number;
  height: number | null;
  width: number | null;
  x: number | null;
  y: number | null;
  z: number | null;
  minimized: boolean | null;
  maximized: boolean | null;
  /** Saved output to replay, from servers without a screen emulator (Windows, older). */
  logs?: {
    log: string;
  }[];
  /**
   * The screen as the server's emulator holds it: a libghostty-vt snapshot (base64),
   * restorable by a view with the same `libVersion`.
   */
  screen?: { cols: number; rows: number; libVersion: string; data: string };
  /** Sequence number of the last output chunk in `logs`/`screen` (newer servers only). */
  seq?: number;
  title?: string;
  shell?: string;
  mainCommand?: string;
  startupCommands?: string;
  startupEnvironmentVariables?: string;
  cwd?: string;
};
export type TerminalCommand = {
  terminalId: number;
  command: string;
};
export type PostTerminalRequest = {
  projectSlug: string;
};
export type PatchTerminalRequest = Partial<Omit<Terminal, "id">> & {
  restart?: true;
  meta?: {
    rows: number;
    cols: number;
  };
};
type CloneTerminalRequest = {
  id: number;
  terminal: {
    z?: number;
  };
};

/** Prefix query keys of non-local connections so ids from different servers never collide. */
const connPrefix = (connId: string) => (connId === LOCAL ? "" : `/connections/${connId}`);

export const getTerminalQueryKey = (
  projectId: number,
  terminalId?: number | string,
  connId: string = LOCAL,
) => `${connPrefix(connId)}/projects/${projectId}/terminals${addPrefixIfNotEmpty(terminalId, "/")}`;
export const getTerminalCommandsQueryKey = (terminalId: number, query?: string, connId: string = LOCAL) =>
  `${connPrefix(connId)}/terminals${addPrefixIfNotEmpty(terminalId, "/")}${addPrefixIfNotEmpty(query, "/")}`;

export const useGetTerminals = (projectId: number, options = {}, conn: Connection = pool.local) => {
  return useQueryPlus<Terminal[], ApiError>(
    getTerminalQueryKey(projectId, undefined, conn.id),
    () =>
      conn.fetch<Terminal[]>(`get:terminals`, {
        data: projectId,
        namespace: "terminal",
      }),
    options,
  );
};
export const useGetTerminalCommands = (
  terminalId: number,
  query: string,
  options: {},
  conn: Connection = pool.local,
) => {
  return useQueryPlus<TerminalCommand[], ApiError>(
    getTerminalCommandsQueryKey(terminalId, query, conn.id),
    () =>
      conn.fetch<TerminalCommand[]>(`get:terminal-commands`, {
        data: query,
        namespace: "terminal",
      }),
    {
      retry: (_, error) => {
        if (error.status === 401) return false;
        return true;
      },
      enabled: !!query,
      ...options,
    },
  );
};

/** Minimize or restore a terminal. Its server saves it and broadcasts the change to every window. */
export const setTerminalMinimized = (conn: Connection, projectId: number, id: number, minimized: boolean) =>
  conn.fetch(`patch:terminal`, {
    namespace: "terminal",
    data: { id, projectId, terminal: { minimized } },
    forget: true,
  });

export const postTerminal = (conn: Connection, projectId: number, terminal: Partial<Terminal> = {}) =>
  conn.fetch<Terminal>(`post:terminal`, {
    namespace: "terminal",
    data: {
      projectId,
      terminal,
    },
    // The server answers with a broadcast, not a response.
    forget: true,
  });

export const usePostTerminal = (id: number, conn: Connection = pool.local) => {
  return useMutationPlus<Terminal, { z?: number }, ApiError>(
    getTerminalQueryKey(id, undefined, conn.id),
    (terminal) => postTerminal(conn, id, terminal),
  );
};
export const useCloneTerminal = (
  projectId: number,
  options: UseMutationOptions<Terminal, ApiError, CloneTerminalRequest> = {},
  conn: Connection = pool.local,
) => {
  return useMutationPlus<Terminal, CloneTerminalRequest, ApiError>(
    getTerminalQueryKey(projectId, `terminal/copies`, conn.id),
    (body) =>
      conn.fetch<Terminal>(`clone:terminal`, {
        namespace: "terminal",
        data: {
          projectId,
          ...body,
        },
        forget: true,
      }),
    {
      retry: (_, error) => {
        if (error.status === 401) return false;
        return true;
      },
      ...options,
      onSuccess: (data, ...rest) => {
        if (options.onSuccess) options.onSuccess(data, ...rest);
      },
    },
  );
};
export const usePatchTerminal = (
  projectId: number,
  id: number,
  options: UseMutationOptions<Terminal, ApiError, PatchTerminalRequest> = {},
  conn: Connection = pool.local,
) => {
  return useMutation<Terminal, ApiError, PatchTerminalRequest>({
    mutationFn: (terminal) =>
      conn.fetch(`patch:terminal`, {
        namespace: "terminal",
        data: {
          id,
          projectId,
          terminal,
        },
        forget: true,
      }),
    ...options,
  });
};
export const useDeleteTerminal = (
  projectId: number,
  id: number,
  options: UseMutationOptions<unknown, ApiError> = {},
  conn: Connection = pool.local,
) => {
  return useMutationPlus(
    getTerminalQueryKey(projectId, id, conn.id),
    () =>
      conn.fetch(`delete:terminal`, {
        namespace: "terminal",
        data: {
          projectId,
          id,
        },
        forget: true,
      }),
    {
      retry: (_, error) => {
        if (error.status === 401) return false;
        return true;
      },
      ...options,
    },
  );
};
