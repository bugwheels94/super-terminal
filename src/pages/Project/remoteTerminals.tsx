import { useEffect, useMemo, useState } from "react";
import { useQueries, useQueryClient } from "@tanstack/react-query";
import { Connection, SocketState, pool } from "../../utils/connection";
import {
  CachedRemoteTerminal,
  ConnectionStatus,
  ProjectRemote,
  RemoteConnection,
  RemoteProjectData,
  connectConnection,
  deleteProjectRemote,
  loadRemoteProject,
  openConnectionLogin,
  cacheRemoteTerminals,
  projectRemotesQueryKey,
  remoteTerminalsQueryKey,
} from "../../services/connections";
import { useTerminalBroadcasts } from "../../services/terminalBroadcasts";
import { reportError } from "../../utils/notify";
import { updateCached } from "../../utils/reactQueryPlus/cache";
import { byId, replaceWhere } from "../../utils/lists";

/** Subscribe to socket state of several connections at once. */
function useSocketStates(conns: Connection[]): [SocketState, number][] {
  const [, force] = useState(0);
  useEffect(() => {
    const update = () => force((n) => n + 1);
    conns.forEach((c) => c.addEventListener("state", update));
    return () => conns.forEach((c) => c.removeEventListener("state", update));
  }, [conns]);
  return conns.map((c) => [c.state, c.generation]);
}

export type RemoteTerminalsResult = {
  remote: ProjectRemote;
  conn: Connection;
  data?: RemoteProjectData;
  /** `data` was loaded after this view mounted (safe to mount terminals from). */
  fresh: boolean;
  error: unknown;
  socketState: SocketState;
};

/** Load the terminals of every remote project linked to the current local project. */
export function useRemoteTerminals(remotes: ProjectRemote[]): RemoteTerminalsResult[] {
  const conns = useMemo(() => remotes.map((r) => pool.get(r.connectionId)), [remotes]);
  const states = useSocketStates(conns);
  const results = useQueries({
    queries: remotes.map((remote, i) => ({
      // The generation is part of the key so a reconnect reloads the project: it
      // rejoins the broadcast group and replays logs written while we were away.
      queryKey: [...remoteTerminalsQueryKey(conns[i].id, remote.remoteProjectSlug), states[i][1]],
      queryFn: () => loadRemoteProject(conns[i].id, remote.remoteProjectSlug),
      enabled: states[i][0] === "open",
      placeholderData: (prev: RemoteProjectData | undefined) => prev,
      staleTime: Infinity,
      // Terminals replay the logs they mount with: load a current snapshot on mount.
      refetchOnMount: "always" as const,
      refetchOnWindowFocus: false,
      retry: 2,
    })),
  });
  useRememberRemoteTerminals(remotes, results.map((r) => r?.data));
  return remotes.map((remote, i) => ({
    remote,
    conn: conns[i],
    data: results[i]?.data,
    fresh: !!results[i]?.isFetchedAfterMount && !results[i]?.isPlaceholderData,
    error: results[i]?.error,
    socketState: states[i][0],
  }));
}

/**
 * Store each remote project's terminal list on the local server when it changes, so
 * the next start shows one placeholder per terminal (stable grid) until it connects.
 */
function useRememberRemoteTerminals(remotes: ProjectRemote[], data: (RemoteProjectData | undefined)[]) {
  const queryClient = useQueryClient();
  const lists = data.map((d) =>
    d
      ? JSON.stringify(
          d.terminals.map((t): CachedRemoteTerminal => ({ id: t.id, title: t.title ?? null, minimized: !!t.minimized })),
        )
      : null,
  );
  const key = lists.join("|");
  useEffect(() => {
    remotes.forEach((remote, i) => {
      const list = lists[i];
      if (list === null || list === JSON.stringify(remote.cachedTerminals ?? [])) return;
      const terminals: CachedRemoteTerminal[] = JSON.parse(list);
      cacheRemoteTerminals(remote.id, terminals).catch((e) => console.warn("Could not cache the remote's terminal list", e));
      updateCached<ProjectRemote[]>(queryClient, projectRemotesQueryKey(remote.projectId), (list) =>
        replaceWhere(list, byId(remote.id), (r) => ({ ...r, cachedTerminals: terminals })),
      );
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, remotes]);
}

/** Applies a remote server's terminal broadcasts to the cached remote project. Renders nothing. */
export function RemoteBroadcasts({ remote }: { remote: ProjectRemote }) {
  const queryClient = useQueryClient();
  const conn = pool.get(remote.connectionId);
  useTerminalBroadcasts(conn, (projectId, update) => {
    let emptied = false;
    queryClient.setQueriesData<RemoteProjectData>(
      { queryKey: remoteTerminalsQueryKey(conn.id, remote.remoteProjectSlug) },
      (old) => {
        if (!old || old.remoteProjectId !== projectId) return old;
        const terminals = update(old.terminals);
        if (old.terminals.length > 0 && terminals.length === 0) emptied = true;
        return { ...old, terminals };
      },
    );
    // Last remote terminal closed: unlink so opening the project doesn't connect for nothing.
    if (emptied) deleteProjectRemote(remote.id).catch(reportError("Could not remove the remote project"));
  });
  return null;
}

const stateText: Record<string, string> = {
  idle: "Not connected",
  connecting: "Connecting…",
  waiting_for_login: "Waiting for login",
  bootstrapping: "Starting remote server…",
  connected: "Loading terminals…",
  reconnecting: "Reconnecting…",
  offline: "Offline",
  error: "Error",
};

/** Grid tile shown for a linked remote while its terminals can't be loaded. */
export function RemotePlaceholder({
  remote,
  connection,
  status,
  title,
}: {
  remote: ProjectRemote;
  connection?: RemoteConnection;
  status?: ConnectionStatus;
  /** Title of the remote terminal this tile stands in for, if known. */
  title?: string | null;
}) {
  const state = status?.state ?? "idle";
  return (
    <div className="terminal-panel remote-placeholder">
      <div className="terminal-title-bar">
        <span className="terminal-title">
          <span className="terminal-connection-badge terminal-connection-badge--connecting">
            {connection?.name ?? `connection ${remote.connectionId}`}
          </span>
          {title || remote.remoteProjectSlug || "Untitled Project"}
        </span>
      </div>
      <div className="remote-placeholder-body">
        <div className="remote-placeholder-state">{stateText[state] ?? state}</div>
        {status?.message && <div className="remote-placeholder-message">{status.message}</div>}
        <div className="remote-placeholder-actions">
          {connection?.type === "ssh" && (
            <button onClick={() => openConnectionLogin(remote.connectionId)}>Show login terminal</button>
          )}
          {state !== "connected" && (
            <button onClick={() => connectConnection(remote.connectionId).catch(reportError("Could not connect"))}>
              {state === "idle" || state === "error" || state === "offline" ? "Connect" : "Retry"}
            </button>
          )}
          <button onClick={() => deleteProjectRemote(remote.id).catch(reportError("Could not remove it from the project"))}>Remove from project</button>
        </div>
      </div>
    </div>
  );
}
