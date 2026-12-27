import { useEffect, useSyncExternalStore } from "react";
import { Connection, pool, ServerMessage } from "../utils/connection";

/**
 * The local server's message bus (see `crates/super-terminal/src/bus`): items that
 * need attention (e.g. a Claude session waiting for input), including those mirrored
 * from remote connections, and one-off events such as `ui/focus`.
 */
export type BusOrigin = {
  host: string;
  /** Remote connection the item came through; unset for items of the local server. */
  connection?: number;
  connectionName?: string;
  project?: string;
  remoteProject?: string;
  /** Terminal id on the server the publisher runs on. */
  terminal?: number;
  terminalTitle?: string;
};

export type BusItem = {
  id: string;
  topic: string;
  key: string;
  data: any;
  origin: BusOrigin;
  updatedAt: number;
  stale: boolean;
};

export type BusEvent = { topic: string; data: any; origin: BusOrigin; at: number };

type Snapshot = { items: BusItem[]; seq: number };

const local = pool.local;

class BusStore {
  private items = new Map<string, BusItem>();
  private list: BusItem[] = [];
  private listeners = new Set<() => void>();
  private eventListeners = new Set<(e: BusEvent) => void>();
  private started = false;

  private start() {
    if (this.started) return;
    this.started = true;
    local.addEventListener("message", this.onMessage as EventListener);
    // Items may have changed while the socket was down: take a fresh snapshot.
    local.addEventListener("open", this.refresh);
    this.refresh();
  }

  private refresh = () => {
    local
      .fetch<Snapshot>("get:items", { namespace: "bus", data: {}, timeoutMs: 10_000 })
      .then((snap) => {
        this.items = new Map((snap?.items || []).map((i) => [i.id, i]));
        this.changed();
      })
      .catch(() => {
        // An older server without the bus: nothing to show.
      });
  };

  private onMessage = ({ detail: message }: CustomEvent<ServerMessage>) => {
    if (message.name !== "bus-change") return;
    const change = message.data || {};
    if (change.op === "set" && change.item) {
      this.items.set(change.item.id, change.item);
      this.changed();
    } else if (change.op === "clear" && change.item) {
      this.items.delete(change.item.id);
      this.changed();
    } else if (change.op === "event" && change.event) {
      this.eventListeners.forEach((fn) => fn(change.event));
    }
  };

  private changed() {
    this.list = Array.from(this.items.values()).sort((a, b) => a.updatedAt - b.updatedAt);
    this.listeners.forEach((fn) => fn());
  }

  subscribe = (fn: () => void) => {
    this.start();
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };

  getSnapshot = () => this.list;

  onEvent(fn: (e: BusEvent) => void) {
    this.start();
    this.eventListeners.add(fn);
    return () => {
      this.eventListeners.delete(fn);
    };
  }
}

const store = new BusStore();

/** All current bus items (re-renders on change). */
export function useBusItems(): BusItem[] {
  return useSyncExternalStore(store.subscribe, store.getSnapshot);
}

/** Call `fn` for bus events whose topic is `topic`. */
export function useBusEvent(topic: string, fn: (e: BusEvent) => void) {
  useEffect(() => store.onEvent((e) => e.topic === topic && fn(e)), [topic, fn]);
}

/** Whether a bus item was published from `terminalId` on `conn`'s server. */
export function itemIsForTerminal(item: BusItem, conn: Connection, terminalId: number) {
  if (item.origin.terminal !== terminalId) return false;
  return conn.isLocal ? item.origin.connection == null : item.origin.connection === Number(conn.id);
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
