import { useEffect } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { pool, ServerMessage } from "../utils/connection";
import { useQueryPlus } from "../utils/reactQueryPlus/query";
import { Terminal } from "./terminals";
import { cacheKey } from "../utils/reactQueryPlus/cache";
import { confirmDialog } from "../utils/dialog";
import { reportError } from "../utils/notify";

export type ConnectionType = "ssh" | "http";

export type RemoteConnection = {
  id: number;
  name: string;
  type: ConnectionType;
  // ssh
  sshHost?: string | null;
  sshUser?: string | null;
  sshPort?: number | null;
  remotePort?: number | null;
  localPort?: number | null;
  autoInstall?: boolean;
  // http
  url?: string | null;
  hasPassword?: boolean;
};

/** Body for create/update. `password: undefined` keeps the stored one, `""` clears it. */
export type RemoteConnectionInput = Omit<RemoteConnection, "id" | "hasPassword"> & {
  password?: string;
};

export type ConnectionState =
  | "idle"
  | "connecting"
  | "waiting_for_login"
  | "bootstrapping"
  | "connected"
  | "reconnecting"
  | "offline"
  | "error";

export type ConnectionStatus = {
  id: number;
  state: ConnectionState;
  message?: string | null;
  version?: string | null;
  localPort?: number | null;
};

export type ProjectRemote = {
  id: number;
  projectId: number;
  connectionId: number;
  remoteProjectSlug: string;
  position: number;
  /** Last known terminals of the remote project; placeholders use them until it loads. */
  cachedTerminals?: CachedRemoteTerminal[] | null;
};

export type CachedRemoteTerminal = { id: number; title: string | null; minimized?: boolean };

/** Remember a remote project's terminals for the next start. */
export const cacheRemoteTerminals = (remoteId: number, terminals: CachedRemoteTerminal[]) =>
  local.fetch("patch:project-remote", { namespace: NS, data: { id: remoteId, terminals } });

const NS = "connection";
const local = pool.local;

export const connectionsQueryKey = "/connections";
export const connectionStatusesQueryKey = "/connection-statuses";
export const projectRemotesQueryKey = (projectId: number) => `/projects/${projectId}/remotes`;
export const remoteTerminalsQueryKey = (connId: string, slug: string) => ["remote-terminals", connId, slug];

export const useGetConnections = () =>
  useQueryPlus<RemoteConnection[]>(connectionsQueryKey, () =>
    local.fetch<RemoteConnection[]>("get:connections", { namespace: NS }),
  );

export const useConnectionStatuses = () =>
  useQueryPlus<Record<number, ConnectionStatus>>(
    connectionStatusesQueryKey,
    async () => {
      const list = await local.fetch<ConnectionStatus[]>("get:connection-statuses", { namespace: NS });
      return Object.fromEntries(list.map((s) => [s.id, s]));
    },
    { hideGlobalLoader: true, hideGlobalFetcher: true },
  );

export const useGetProjectRemotes = (projectId: number) =>
  useQueryPlus<ProjectRemote[]>(projectRemotesQueryKey(projectId), () =>
    local.fetch<ProjectRemote[]>("get:project-remotes", { namespace: NS, data: { projectId } }),
  );

export const saveConnection = (id: number | null, connection: RemoteConnectionInput) =>
  id === null
    ? local.fetch<RemoteConnection>("post:connection", { namespace: NS, data: { connection } })
    : local.fetch<RemoteConnection>("patch:connection", { namespace: NS, data: { id, connection } });

export const deleteConnection = (id: number) =>
  local.fetch("delete:connection", { namespace: NS, data: { id } }).then(() => pool.drop(id));

export const connectConnection = (id: number) =>
  local.fetch<ConnectionStatus>("connect:connection", { namespace: NS, data: { id } });

/** Run the install command from the README on the SSH host, then restart its server. */
export const reinstallConnection = (id: number) =>
  local.fetch<ConnectionStatus>("reinstall:connection", { namespace: NS, data: { id } });

/** The install command from the README, run on the remote when reinstalling. */
export const INSTALL_COMMAND =
  "curl -fsSL https://raw.githubusercontent.com/bugwheels94/super-terminal/master/install.sh | sh -s -- --headless";

/** Status messages meaning the remote binary is not this app's build. */
export const isOutdatedMessage = (message?: string | null) =>
  !!message && (message.includes("older release") || message.startsWith("Remote is build"));

/** Confirm, reinstall, and show the login terminal so the progress is visible. */
export async function confirmReinstall(connection: { id: number; name: string; sshHost?: string | null }) {
  const host = connection.sshHost || connection.name;
  const ok = await confirmDialog(
    `Reinstall super-terminal-headless on ${host}?\n\n` +
      `Runs on the remote:\n${INSTALL_COMMAND}\n\n` +
      `The remote server is then restarted on the new binary, so shells in its terminals restart ` +
      `(their screens are kept).`,
    { confirmLabel: "Reinstall" },
  );
  if (!ok) return;
  reinstallConnection(connection.id)
    .then(() => openConnectionLogin(connection.id))
    .catch(reportError("Reinstall failed"));
}

/** A concrete `Host` alias from ~/.ssh/config on the machine running this server. */
export type SshHost = { alias: string; hostName: string | null; user: string | null; port: number | null };

export const useSshHosts = (enabled = true) =>
  useQuery({
    queryKey: ["/ssh-hosts"],
    queryFn: () => local.fetch<SshHost[]>("get:ssh-hosts", { namespace: NS }),
    enabled,
    staleTime: 30_000,
  });

export const disconnectConnection = (id: number) =>
  local.fetch("disconnect:connection", { namespace: NS, data: { id } });

export const getConnectionLogin = (id: number) =>
  local.fetch<string>("get:connection-login", { namespace: NS, data: { id } });

export const sendConnectionLoginInput = (id: number, input: string) =>
  local.fetch("post:connection-login-input", { namespace: NS, data: { id, data: input }, forget: true });

export const resizeConnectionLogin = (id: number, cols: number, rows: number) =>
  local.fetch("patch:connection-login", { namespace: NS, data: { id, cols, rows }, forget: true });

export const addProjectRemote = (projectId: number, connectionId: number, remoteProjectSlug?: string) =>
  local.fetch<ProjectRemote>("post:project-remote", {
    namespace: NS,
    data: { projectId, connectionId, remoteProjectSlug },
  });

export const deleteProjectRemote = (id: number) =>
  local.fetch("delete:project-remote", { namespace: NS, data: { id } });

export type RemoteProjectData = {
  remoteProjectId: number;
  terminals: Terminal[];
  /** Socket generation the data was loaded on; terminals remount (and restore their screens) when it changes. */
  generation: number;
};

/** Open (or create) the mirror project on the remote, join its broadcast group, load terminals. */
export async function loadRemoteProject(connId: string, slug: string): Promise<RemoteProjectData> {
  const conn = pool.get(connId);
  const generation = conn.generation;
  const remoteProjectId = await conn.fetch<number>("put:project", { namespace: "project", data: slug });
  await conn.fetch("get:project", { namespace: "project", data: remoteProjectId });
  let terminals = await conn.fetch<Terminal[]>("get:terminals", {
    namespace: "terminal",
    data: remoteProjectId,
  });
  if (terminals.length === 0) {
    // Linked but empty (e.g. all closed from elsewhere): start with one terminal.
    // The server handles a socket's messages in order, so the next list includes it.
    conn.fetch("post:terminal", { namespace: "terminal", data: { projectId: remoteProjectId, terminal: {} }, forget: true });
    terminals = await conn.fetch<Terminal[]>("get:terminals", { namespace: "terminal", data: remoteProjectId });
  }
  return { remoteProjectId, terminals, generation };
}

/**
 * Create a terminal on a remote connection for a local project. The first time, this
 * only links the remote project: loading it creates the project with its first
 * terminal (or shows the terminals it already has).
 */
export async function createRemoteTerminal(
  localProjectId: number,
  connectionId: number,
  existing?: ProjectRemote,
) {
  if (!existing) return addProjectRemote(localProjectId, connectionId);
  const remote = existing;
  const conn = pool.get(connectionId);
  const projects = await conn.fetch<{ id: number; slug: string }[]>("get:projects", { namespace: "project" });
  const found = projects.find((p) => p.slug === remote.remoteProjectSlug);
  if (found) {
    await conn.fetch("post:terminal", {
      namespace: "terminal",
      data: { projectId: found.id, terminal: {} },
      forget: true,
    });
  } else {
    // A new project is created together with its first terminal.
    await conn.fetch<number>("put:project", { namespace: "project", data: remote.remoteProjectSlug });
  }
  return remote;
}

const loginListeners = new EventTarget();
/** Ask the login modal to show the ssh login terminal for a connection. */
export const openConnectionLogin = (id: number) =>
  loginListeners.dispatchEvent(new CustomEvent("open", { detail: id }));
export const onOpenConnectionLogin = (fn: (id: number) => void) => {
  const listener = (e: Event) => fn((e as CustomEvent<number>).detail);
  loginListeners.addEventListener("open", listener);
  return () => loginListeners.removeEventListener("open", listener);
};

/**
 * Keeps connection-related caches in sync with server broadcasts. Mount once.
 * Also nudges a remote socket to reconnect as soon as its connection is up again.
 */
export function useConnectionEvents() {
  const queryClient = useQueryClient();
  useEffect(() => {
    function listener({ detail: message }: CustomEvent<ServerMessage>) {
      switch (message.name) {
        case "connection-status": {
          const status = message.data as ConnectionStatus;
          // Upsert even before the first fetch: statuses only arrive this way.
          queryClient.setQueryData<Record<number, ConnectionStatus>>(cacheKey(connectionStatusesQueryKey), (old) => ({
            ...(old || {}),
            [status.id]: status,
          }));
          if (status.state === "connected") pool.get(status.id).reconnectNow();
          break;
        }
        case "response|connections-changed":
          queryClient.invalidateQueries({ queryKey: [connectionsQueryKey] });
          break;
        case "response|project-remotes-changed":
          queryClient.invalidateQueries({
            queryKey: [projectRemotesQueryKey(Number(message.data?.projectId))],
          });
          break;
      }
    }
    // Statuses may have changed while the local socket was down.
    let firstOpen = local.state !== "open";
    const onOpen = () => {
      if (firstOpen) {
        firstOpen = false;
        return;
      }
      queryClient.invalidateQueries({ queryKey: [connectionStatusesQueryKey] });
      queryClient.invalidateQueries({ queryKey: [connectionsQueryKey] });
    };
    local.addEventListener("message", listener);
    local.addEventListener("open", onOpen);
    return () => {
      local.removeEventListener("message", listener);
      local.removeEventListener("open", onOpen);
    };
  }, [queryClient]);
}
