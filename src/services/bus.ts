import { useEffect } from "react";
import { Connection, pool, ServerMessage } from "../utils/connection";

/**
 * Events from the local server's message bus (see `crates/super-terminal/src/bus`),
 * such as `ui/focus`. The bus's items (e.g. agents waiting for input) are for other
 * subscribers (the Hammerspoon overlay); the UI doesn't show them.
 */
export type BusOrigin = {
  host: string;
  /** Remote connection the event came through; unset for the local server's. */
  connection?: number;
  connectionName?: string;
  project?: string;
  remoteProject?: string;
  /** Terminal id on the server the publisher runs on. */
  terminal?: number;
  terminalTitle?: string;
};

export type BusEvent = { topic: string; data: any; origin: BusOrigin; at: number };

const local = pool.local;

class BusEvents {
  private listeners = new Set<(e: BusEvent) => void>();
  private started = false;

  private start() {
    if (this.started) return;
    this.started = true;
    local.addEventListener("message", this.onMessage as EventListener);
    // Subscribing is joining the server's bus group, which `get:items` does (again on
    // every reconnect). `ui/focus` is never an item, so the reply is empty.
    local.addEventListener("open", this.subscribe);
    this.subscribe();
  }

  private subscribe = () => {
    local.fetch("get:items", { namespace: "bus", data: { topic: "ui/focus" }, timeoutMs: 10_000 }).catch(() => {
      // An older server without the bus: no events.
    });
  };

  private onMessage = ({ detail: message }: CustomEvent<ServerMessage>) => {
    if (message.name !== "bus-change") return;
    const change = message.data || {};
    if (change.op === "event" && change.event) this.listeners.forEach((fn) => fn(change.event));
  };

  on(fn: (e: BusEvent) => void) {
    this.start();
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  }
}

const events = new BusEvents();

/** Call `fn` for bus events whose topic is `topic`. */
export function useBusEvent(topic: string, fn: (e: BusEvent) => void) {
  useEffect(() => events.on((e) => e.topic === topic && fn(e)), [topic, fn]);
}

/** Whether a `ui/focus` event targets `terminalId` on `conn`'s server. */
export function focusIsForTerminal(data: any, conn: Connection, terminalId: number) {
  if (!data || Number(data.terminal) !== terminalId) return false;
  const connection = data.connection == null ? null : Number(data.connection);
  return conn.isLocal ? connection === null : connection === Number(conn.id);
}

/** Publish on the local server's bus. */
export function publish(message: { topic: string; key?: string; data?: unknown; retain?: boolean; clear?: boolean }) {
  return local.fetch("post:publish", { namespace: "bus", data: message });
}
