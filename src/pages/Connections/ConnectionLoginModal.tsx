import { useEffect, useRef, useState } from "react";
import { debounce } from "lodash-es";
import { Drawer } from "../components/Drawer";
import { createTerminal } from "../../utils/Terminal";
import { pool, ServerMessage } from "../../utils/connection";
import {
  getConnectionLogin,
  onOpenConnectionLogin,
  resizeConnectionLogin,
  sendConnectionLoginInput,
  useConnectionEvents,
  useConnectionStatuses,
  useGetConnections,
} from "../../services/connections";
import "./Connections.css";

/**
 * Shows the PTY running `ssh` for a connection so SSO / 2FA / host-key / password
 * prompts work exactly as in a normal terminal. Opens by itself when a connection
 * needs a login and closes once it is connected. Mount once at the app root.
 */
export default function ConnectionLoginModal() {
  useConnectionEvents();
  const { data: statuses } = useConnectionStatuses();
  const { data: connections } = useGetConnections();
  const [openId, setOpenId] = useState<number | null>(null);
  const previous = useRef<Record<number, string>>({});

  useEffect(() => onOpenConnectionLogin(setOpenId), []);

  // Auto open on "waiting_for_login", auto close when that connection is connected.
  useEffect(() => {
    if (!statuses) return;
    Object.values(statuses).forEach((status) => {
      const before = previous.current[status.id];
      if (status.state === "waiting_for_login" && before !== "waiting_for_login") {
        setOpenId((current) => current ?? status.id);
      }
      if (status.state === "connected" && before && before !== "connected") {
        setOpenId((current) => (current === status.id ? null : current));
      }
      previous.current[status.id] = status.state;
    });
  }, [statuses]);

  const connection = connections?.find((c) => c.id === openId);
  const status = openId !== null ? statuses?.[openId] : undefined;

  return (
    <Drawer
      className="login-drawer"
      title={`Login: ${connection?.name ?? ""}`}
      open={openId !== null}
      onClose={() => setOpenId(null)}
    >
      {openId !== null && (
        <div className="login-terminal">
          <div className="login-terminal-status">
            Status: <strong>{status?.state ?? "idle"}</strong>
            {status?.message ? ` — ${status.message}` : ""}
          </div>
          <LoginXterm key={openId} id={openId} />
        </div>
      )}
    </Drawer>
  );
}

function LoginXterm({ id }: { id: number }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!ref.current) return;
    const { xterm, addons } = createTerminal(ref.current, { fontSize: 13, scrollback: 2000 });
    let disposed = false;
    // Buffer live output until the backlog has been written, so order is preserved.
    let pending: string[] | null = [];

    const listener = ({ detail: message }: CustomEvent<ServerMessage>) => {
      if (message.name !== "ssh-login-data" || Number(message.data?.id) !== id) return;
      if (message.data.reset) xterm.reset();
      if (pending) pending.push(message.data.data);
      else xterm.write(message.data.data);
    };
    pool.local.addEventListener("message", listener);

    getConnectionLogin(id)
      .then((backlog) => {
        if (disposed) return;
        xterm.write(backlog || "");
        pending?.forEach((chunk) => xterm.write(chunk));
        pending = null;
      })
      .catch(() => {
        pending = null;
      });

    const input = xterm.onData((data) => sendConnectionLoginInput(id, data));
    const resize = xterm.onResize(debounce(({ cols, rows }) => resizeConnectionLogin(id, cols, rows), 200));
    // Fit once the dialog has been laid out, and again whenever it changes size.
    const fit = () => {
      try {
        addons.fit.fit();
      } catch (e) {
        // not visible yet
      }
    };
    const frame = requestAnimationFrame(() => {
      fit();
      resizeConnectionLogin(id, xterm.cols, xterm.rows);
    });
    const observer = new ResizeObserver(() => fit());
    observer.observe(ref.current);
    xterm.focus();

    return () => {
      disposed = true;
      cancelAnimationFrame(frame);
      observer.disconnect();
      pool.local.removeEventListener("message", listener);
      input.dispose();
      resize.dispose();
      xterm.dispose();
    };
  }, [id]);
  return <div ref={ref} className="login-terminal-xterm" />;
}
