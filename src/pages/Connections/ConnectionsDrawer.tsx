import { useMemo, useState } from "react";
import { Drawer } from "../components/Drawer";
import { Autocomplete } from "../components/Autocomplete";
import {
  ConnectionStatus,
  ConnectionType,
  RemoteConnection,
  RemoteConnectionInput,
  connectConnection,
  deleteConnection,
  disconnectConnection,
  openConnectionLogin,
  saveConnection,
  useConnectionStatuses,
  useGetConnections,
  confirmReinstall,
  INSTALL_COMMAND,
  isOutdatedMessage,
  SshHost,
  useSshHosts,
} from "../../services/connections";
import "./Connections.css";
import { reportError } from "../../utils/notify";
import { confirmDialog } from "../../utils/dialog";

const stateColor: Record<string, string> = {
  connected: "#16a34a",
  connecting: "#f59e0b",
  bootstrapping: "#f59e0b",
  reconnecting: "#f59e0b",
  waiting_for_login: "#2563eb",
  offline: "#dc2626",
  error: "#dc2626",
  idle: "#9ca3af",
};

function StatusDot({ status }: { status?: ConnectionStatus }) {
  const state = status?.state ?? "idle";
  return (
    <span
      className="connection-dot"
      style={{ background: stateColor[state] ?? "#9ca3af" }}
      title={status?.message ? `${state}: ${status.message}` : state}
    />
  );
}

function describe(c: RemoteConnection) {
  if (c.type === "ssh") {
    const target = c.sshUser ? `${c.sshUser}@${c.sshHost}` : c.sshHost;
    return `ssh ${target}${c.sshPort ? `:${c.sshPort}` : ""} → remote :${c.remotePort ?? 3879}`;
  }
  return `${c.url}${c.hasPassword ? " (password)" : ""}`;
}

export default function ConnectionsDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { data: connections } = useGetConnections();
  const { data: statuses } = useConnectionStatuses();
  const [editing, setEditing] = useState<RemoteConnection | "new" | null>(null);

  return (
    <Drawer title="Connections" open={open} onClose={onClose}>
      <div className="connections">
        {editing ? (
          <ConnectionForm
            initial={editing === "new" ? null : editing}
            onDone={() => setEditing(null)}
          />
        ) : (
          <>
            <p className="connections-hint">
              Terminals run on Local, or on a connection below. Right-click a project →{" "}
              <strong>New Remote Terminal</strong> to start one.
            </p>
            {(connections || []).length === 0 && <p className="connections-empty">No connections yet.</p>}
            {(connections || []).map((c) => {
              const status = statuses?.[c.id];
              const active = status && !["idle", "error", "offline"].includes(status.state);
              return (
                <div key={c.id} className="connection-row">
                  <StatusDot status={status} />
                  <div className="connection-main">
                    <div>
                      <strong>{c.name}</strong> <span className="connection-type">{c.type.toUpperCase()}</span>
                    </div>
                    <div className="connection-desc">{describe(c)}</div>
                    {status?.message && (
                      <div className="connection-message">
                        {status.message}
                        {c.type === "ssh" && isOutdatedMessage(status.message) && (
                          <>
                            {" "}
                            <button className="connection-link" onClick={() => confirmReinstall(c)}>
                              Reinstall on remote
                            </button>
                          </>
                        )}
                      </div>
                    )}
                  </div>
                  <div className="connection-actions">
                    {c.type === "ssh" && (
                      <button onClick={() => openConnectionLogin(c.id)}>Login terminal</button>
                    )}
                    {active ? (
                      <button onClick={() => disconnectConnection(c.id)}>Disconnect</button>
                    ) : (
                      <button onClick={() => connectConnection(c.id).catch(reportError("Could not connect"))}>Connect</button>
                    )}
                    {c.type === "ssh" && (
                      <button
                        title={`Run on the remote: ${INSTALL_COMMAND}`}
                        onClick={() => confirmReinstall(c)}
                      >
                        Reinstall
                      </button>
                    )}
                    <button onClick={() => setEditing(c)}>Edit</button>
                    <button
                      onClick={async () => {
                        const ok = await confirmDialog(
                          `Delete connection "${c.name}"? Its terminals keep running on the remote.`,
                          { confirmLabel: "Delete", danger: true },
                        );
                        if (ok) deleteConnection(c.id).catch(reportError("Could not delete the connection"));
                      }}
                    >
                      Delete
                    </button>
                  </div>
                </div>
              );
            })}
            <button className="connections-add" onClick={() => setEditing("new")}>
              + Add connection
            </button>
          </>
        )}
      </div>
    </Drawer>
  );
}

function numberOrNull(v: string) {
  const n = parseInt(v, 10);
  return Number.isFinite(n) ? n : null;
}

/** `user@hostname:port` from the ssh config, omitting what adds nothing. */
function describeSshHost(h: SshHost) {
  const host = h.hostName && h.hostName !== h.alias ? h.hostName : "";
  const port = h.port && h.port !== 22 ? `:${h.port}` : "";
  if (host) return `${h.user ? `${h.user}@` : ""}${host}${port}`;
  if (h.user) return `as ${h.user}${port ? `, port ${h.port}` : ""}`;
  return port ? `port ${h.port}` : undefined;
}

function ConnectionForm({ initial, onDone }: { initial: RemoteConnection | null; onDone: () => void }) {
  const [type, setType] = useState<ConnectionType>(initial?.type ?? "ssh");
  const [name, setName] = useState(initial?.name ?? "");
  const [sshHost, setSshHost] = useState(initial?.sshHost ?? "");
  const [sshUser, setSshUser] = useState(initial?.sshUser ?? "");
  const [sshPort, setSshPort] = useState(initial?.sshPort ? String(initial.sshPort) : "");
  const [remotePort, setRemotePort] = useState(String(initial?.remotePort ?? 3879));
  const [localPort, setLocalPort] = useState(initial?.localPort ? String(initial.localPort) : "");
  const [autoInstall, setAutoInstall] = useState(initial?.autoInstall ?? true);
  const [url, setUrl] = useState(initial?.url ?? "");
  const [password, setPassword] = useState<string | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const { data: sshHosts } = useSshHosts(type === "ssh");
  const hostOptions = useMemo(
    () => (sshHosts || []).map((h) => ({ value: h.alias, description: describeSshHost(h) })),
    [sshHosts],
  );

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    const body: RemoteConnectionInput =
      type === "ssh"
        ? {
            type,
            name: name || sshHost,
            sshHost: sshHost.trim(),
            sshUser: sshUser.trim() || null,
            sshPort: numberOrNull(sshPort),
            remotePort: numberOrNull(remotePort) ?? 3879,
            localPort: numberOrNull(localPort),
            autoInstall,
          }
        : {
            type,
            name: name || url,
            url: url.trim(),
            // Empty keeps the saved password.
            password: password ? password : undefined,
          };
    setSaving(true);
    try {
      await saveConnection(initial?.id ?? null, body);
      onDone();
    } catch (err: any) {
      setError(err?.message || String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form className="connection-form" onSubmit={submit}>
      <label>
        Type
        <select value={type} onChange={(e) => setType(e.target.value as ConnectionType)} disabled={!!initial}>
          <option value="ssh">SSH (runs super-terminal on the host over a tunnel)</option>
          <option value="http">HTTP (an already running super-terminal server)</option>
        </select>
      </label>
      <label>
        Name
        <input value={name} onChange={(e) => setName(e.target.value)} placeholder="devbox" />
      </label>
      {type === "ssh" ? (
        <>
          <label>
            Host
            <Autocomplete
              value={sshHost}
              onChange={setSshHost}
              options={hostOptions}
              required
              placeholder="Pick an alias from ~/.ssh/config or type any host"
            />
          </label>
          <label>
            Username (optional)
            <input value={sshUser} onChange={(e) => setSshUser(e.target.value)} placeholder="from ~/.ssh/config if empty" />
          </label>
          <label>
            SSH port (optional)
            <input value={sshPort} onChange={(e) => setSshPort(e.target.value)} placeholder="22" inputMode="numeric" />
          </label>
          <label>
            Remote super-terminal port
            <input value={remotePort} onChange={(e) => setRemotePort(e.target.value)} inputMode="numeric" />
          </label>
          <label>
            Local forwarded port (optional)
            <input
              value={localPort}
              onChange={(e) => setLocalPort(e.target.value)}
              placeholder="auto (first free from 3880; also used if this one is taken)"
              inputMode="numeric"
            />
          </label>
          <label className="connection-form-check">
            <input type="checkbox" checked={autoInstall} onChange={(e) => setAutoInstall(e.target.checked)} />
            Install super-terminal-headless on the host if it is missing
          </label>
        </>
      ) : (
        <>
          <label>
            Address
            <input value={url} onChange={(e) => setUrl(e.target.value)} required placeholder="http://192.168.1.20:3879" />
          </label>
          <label>
            Password {initial?.hasPassword ? "(leave empty to keep the saved one)" : "(optional)"}
            <input type="password" value={password ?? ""} onChange={(e) => setPassword(e.target.value)} />
          </label>
        </>
      )}
      {error && <div className="connection-error">{error}</div>}
      <div className="connection-form-actions">
        <button type="button" onClick={onDone}>
          Cancel
        </button>
        <button type="submit" disabled={saving}>
          {saving ? "Saving…" : "Save"}
        </button>
      </div>
    </form>
  );
}
