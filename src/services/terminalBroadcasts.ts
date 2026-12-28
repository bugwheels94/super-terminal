import { useEffect, useRef } from "react";
import { Connection, ServerMessage } from "../utils/connection";
import { Terminal } from "./terminals";

export type TerminalListUpdater = (projectId: number, update: (terminals: Terminal[]) => Terminal[]) => void;

/**
 * Applies a connection's terminal broadcasts (post/patch/delete) to a terminal list.
 * The same server messages arrive from local and remote servers; only where the list
 * is cached differs, which `apply` decides.
 */
export function useTerminalBroadcasts(conn: Connection, apply: TerminalListUpdater) {
  const applyRef = useRef(apply);
  applyRef.current = apply;
  useEffect(() => {
    function listener({ detail: message }: CustomEvent<ServerMessage>) {
      if (typeof message.name !== "string") return;
      const projectId = Number(message.data?.projectId);
      switch (message.name) {
        case "response|post:terminal":
          applyRef.current(projectId, (terminals) =>
            terminals.some((t) => t.id === message.data.terminal.id)
              ? terminals
              : [...terminals, message.data.terminal],
          );
          break;
        case "response|patch:terminal": {
          const terminalId = Number(message.data.terminalId);
          applyRef.current(projectId, (terminals) =>
            terminals.map((t) => (t.id === terminalId ? { ...t, ...message.data.terminal } : t)),
          );
          break;
        }
        case "response|delete:terminal": {
          const terminalId = Number(message.data.terminalId);
          applyRef.current(projectId, (terminals) => terminals.filter((t) => t.id !== terminalId));
          break;
        }
      }
    }
    conn.addEventListener("message", listener);
    return () => conn.removeEventListener("message", listener);
  }, [conn]);
}
