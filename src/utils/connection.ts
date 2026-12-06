import { useEffect, useState } from 'react';
import { ApiError } from './error';

/** Id of the built-in connection to the server that served this UI. */
export const LOCAL = 'local';

export type SocketState = 'connecting' | 'open' | 'closed';

type FetchOptions = {
	data?: unknown;
	namespace?: string;
	forget?: boolean;
	/**
	 * Drop the message instead of queueing it while disconnected. For keystrokes and
	 * resizes: replaying them minutes later into whatever shell is there is dangerous
	 * (resizes are resent on reconnect anyway).
	 */
	dropIfClosed?: boolean;
	/** Fail the request if no reply arrives this long after it was sent. */
	timeoutMs?: number;
};
type Pending = { resolve: (v: any) => void; reject: (e: unknown) => void };

/**
 * A server that never answers (e.g. an older remote that doesn't know a request) must
 * not leave the UI waiting forever.
 */
const DEFAULT_TIMEOUT_MS = 60_000;

/** A frame from the server: a reply to a request (`id`) or a broadcast (`name`). */
export type ServerMessage = {
	id?: number | null;
	name?: string;
	data?: any;
	error?: string;
};
type TerminalDataListener = (data: string) => void;
type TerminalChunk = { data: string; seq: number };

/** Output kept for terminals nobody listens to yet (their view isn't mounted). */
const BACKLOG_PER_TERMINAL = 1_000_000;
const BACKLOG_TOTAL = 4_000_000;

/**
 * One WebSocket connection to a super-terminal server (local, or a remote one via
 * the local server's `/remote/:id/ws` pass-through). Each connection has its own
 * request ids and pending-request map so responses never cross connections.
 *
 * Each frame is parsed once here. Replies resolve their request; `terminal-data` goes
 * only to that terminal's listeners (`onTerminalData`); every other broadcast is a
 * 'message' event whose `detail` is the parsed `ServerMessage`. Also emits 'open',
 * 'close' and 'state'.
 */
export class Connection extends EventTarget {
	readonly id: string;
	readonly url: string;
	state: SocketState = 'connecting';
	/** Incremented on every successful (re)open; lets views refresh after a reconnect. */
	generation = 0;

	private socket: WebSocket | null = null;
	/** Messages waiting for the socket to open. */
	private queue: string[] = [];
	/** Requests waiting for a response; `sent` ones fail if the socket closes. */
	private pending = new Map<
		number,
		Pending & { sent: boolean; timeoutMs: number; timer?: ReturnType<typeof setTimeout> }
	>();
	private nextId = 0;
	private delay: number;
	private readonly minDelay: number;
	private readonly maxDelay: number;
	private disposed = false;
	private timer: ReturnType<typeof setTimeout> | null = null;
	private terminalListeners = new Map<number, Set<TerminalDataListener>>();
	/**
	 * Output that arrived before a terminal's view subscribed (between the log snapshot
	 * and the view mounting). Only from servers that number their output (`seq`), so it
	 * can be matched against the snapshot.
	 */
	private backlog = new Map<number, { chunks: TerminalChunk[]; bytes: number }>();
	private backlogBytes = 0;

	constructor(id: string, url: string, { minReconnectDelay = 100, maxReconnectDelay = 1000 } = {}) {
		super();
		this.id = id;
		this.url = url;
		this.minDelay = minReconnectDelay;
		this.maxDelay = maxReconnectDelay;
		this.delay = minReconnectDelay;
		this.connect();
	}

	get isLocal() {
		return this.id === LOCAL;
	}

	private connect() {
		if (this.disposed) return;
		this.setState('connecting');
		const socket = new WebSocket(this.url, 'ws');
		this.socket = socket;
		socket.addEventListener('open', () => {
			if (this.socket !== socket) return;
			this.delay = this.minDelay;
			this.generation += 1;
			this.setState('open');
			const queued = this.queue;
			this.queue = [];
			queued.forEach((m) => socket.send(m));
			this.pending.forEach((p, id) => {
				if (!p.sent) this.markSent(id);
			});
			this.dispatchEvent(new CustomEvent('open'));
		});
		socket.addEventListener('message', ({ data }) => {
			if (this.socket !== socket || typeof data !== 'string') return;
			this.onFrame(data);
		});
		socket.addEventListener('close', () => {
			if (this.socket !== socket) return;
			this.socket = null;
			// Sequence numbers are per server run; a new socket starts from a new snapshot.
			this.backlog.clear();
			this.backlogBytes = 0;
			this.setState('closed');
			this.rejectPending();
			this.dispatchEvent(new CustomEvent('close'));
			if (this.disposed) return;
			this.timer = setTimeout(() => this.connect(), this.delay);
			this.delay = Math.min(this.delay * 2, this.maxDelay);
		});
	}

	private setState(state: SocketState) {
		if (this.state === state) return;
		this.state = state;
		this.dispatchEvent(new CustomEvent('state', { detail: state }));
	}

	/** Fail requests whose message went out on the socket that just closed (no answer will come). */
	private rejectPending(all = false) {
		this.pending.forEach((p, id) => {
			if (!all && !p.sent) return;
			this.settle(id)?.reject(new ApiError('Connection closed', 503));
		});
	}

	/** Remove a pending request (and its timer); returns it if it was still pending. */
	private settle(id: number) {
		const entry = this.pending.get(id);
		if (!entry) return undefined;
		this.pending.delete(id);
		if (entry.timer) clearTimeout(entry.timer);
		return entry;
	}

	/** The request went out on the socket: start waiting for its reply. */
	private markSent(id: number) {
		const entry = this.pending.get(id);
		if (!entry) return;
		entry.sent = true;
		entry.timer = setTimeout(() => {
			this.settle(id)?.reject(new ApiError('The server did not answer in time', 504));
		}, entry.timeoutMs);
	}

	private onFrame(frame: string) {
		let message: ServerMessage;
		try {
			message = JSON.parse(frame);
		} catch (e) {
			return;
		}
		if (!message || typeof message !== 'object') return;
		if (message.id !== undefined && message.id !== null) {
			const entry = this.settle(message.id);
			if (message.error) entry?.reject(new ApiError(message.error, 500));
			else entry?.resolve(message.data);
			return;
		}
		if (message.name === 'terminal-data') {
			const id = Number(message.data?.id);
			const { data, seq } = message.data ?? {};
			if (typeof data !== 'string') return;
			const listeners = this.terminalListeners.get(id);
			if (listeners?.size) listeners.forEach((listener) => listener(data));
			else if (typeof seq === 'number') this.keepForLater(id, { data, seq });
			return;
		}
		this.dispatchEvent(new CustomEvent('message', { detail: message }));
	}

	private keepForLater(terminalId: number, chunk: TerminalChunk) {
		let entry = this.backlog.get(terminalId);
		if (!entry) {
			entry = { chunks: [], bytes: 0 };
			this.backlog.set(terminalId, entry);
		}
		entry.chunks.push(chunk);
		entry.bytes += chunk.data.length;
		this.backlogBytes += chunk.data.length;
		while (entry.bytes > BACKLOG_PER_TERMINAL && entry.chunks.length > 1) {
			const dropped = entry.chunks.shift()!;
			entry.bytes -= dropped.data.length;
			this.backlogBytes -= dropped.data.length;
		}
		// Over the total: forget the terminals that started buffering first.
		for (const [id, other] of this.backlog) {
			if (this.backlogBytes <= BACKLOG_TOTAL || id === terminalId) break;
			this.backlog.delete(id);
			this.backlogBytes -= other.bytes;
		}
	}

	/**
	 * Output of one terminal on this connection; returns an unsubscribe function.
	 * `after`: sequence number the view's log snapshot goes up to. Output buffered since
	 * then is delivered right away (call this right after writing the snapshot).
	 */
	onTerminalData(terminalId: number, listener: TerminalDataListener, after?: number): () => void {
		const buffered = this.backlog.get(terminalId);
		if (buffered) {
			this.backlog.delete(terminalId);
			this.backlogBytes -= buffered.bytes;
			if (typeof after === 'number') {
				buffered.chunks.filter((c) => c.seq > after).forEach((c) => listener(c.data));
			}
		}
		let listeners = this.terminalListeners.get(terminalId);
		if (!listeners) {
			listeners = new Set();
			this.terminalListeners.set(terminalId, listeners);
		}
		listeners.add(listener);
		return () => {
			listeners!.delete(listener);
			if (!listeners!.size && this.terminalListeners.get(terminalId) === listeners) {
				this.terminalListeners.delete(terminalId);
			}
		};
	}

	private get isOpen() {
		return !!this.socket && this.socket.readyState === WebSocket.OPEN;
	}

	send(message: string) {
		if (this.isOpen) this.socket!.send(message);
		else this.queue.push(message);
	}

	/** Send a request. While disconnected it is queued and sent once the socket opens. */
	fetch<T>(
		name: string,
		{
			data = {},
			namespace = '',
			forget = false,
			dropIfClosed = false,
			timeoutMs = DEFAULT_TIMEOUT_MS,
		}: FetchOptions = {}
	): Promise<T> {
		const id = ++this.nextId;
		const sent = this.isOpen;
		if (dropIfClosed && !sent) {
			return forget
				? (Promise.resolve(undefined) as Promise<T>)
				: Promise.reject(new ApiError('Not connected', 503));
		}
		const promise = forget
			? (Promise.resolve(undefined) as Promise<T>)
			: new Promise<T>((resolve, reject) => {
					this.pending.set(id, { resolve, reject, sent: false, timeoutMs });
			  });
		this.send(JSON.stringify({ name, namespace, data, id }));
		if (sent) this.markSent(id);
		return promise;
	}

	/** Force a reconnect now (e.g. after the remote came back) instead of waiting for backoff. */
	reconnectNow() {
		if (this.disposed || this.state === 'open') return;
		if (this.timer) clearTimeout(this.timer);
		this.timer = null;
		this.delay = this.minDelay;
		if (!this.socket) this.connect();
	}

	dispose() {
		this.disposed = true;
		if (this.timer) clearTimeout(this.timer);
		this.socket?.close();
		this.socket = null;
		this.queue = [];
		this.rejectPending(true);
	}

	addEventListener(type: 'message', listener: (evt: CustomEvent<ServerMessage>) => void): void;
	addEventListener(type: 'open' | 'close', listener: () => void): void;
	addEventListener(type: 'state', listener: (evt: CustomEvent<SocketState>) => void): void;
	addEventListener(type: string, listener: any): void {
		super.addEventListener(type, listener);
	}
	removeEventListener(type: 'message', listener: (evt: CustomEvent<ServerMessage>) => void): void;
	removeEventListener(type: 'open' | 'close', listener: () => void): void;
	removeEventListener(type: 'state', listener: (evt: CustomEvent<SocketState>) => void): void;
	removeEventListener(type: string, listener: any): void {
		super.removeEventListener(type, listener);
	}
}

function baseUrl() {
	const configured = import.meta.env.VITE_WS_URL as string | undefined;
	if (configured) return configured.replace(/\/ws\/?$/, '').replace(/\/$/, '');
	return (window.location.protocol === 'https:' ? 'wss://' : 'ws://') + window.location.host;
}

/** Pool of connections keyed by id: `local`, or a remote connection's numeric id. */
class ConnectionPool {
	readonly local: Connection;
	private connections = new Map<string, Connection>();

	constructor() {
		this.local = new Connection(LOCAL, `${baseUrl()}/ws`);
		this.connections.set(LOCAL, this.local);
	}

	get(id: string | number = LOCAL): Connection {
		const key = String(id);
		let conn = this.connections.get(key);
		if (!conn) {
			// Remote sockets go through the local server so they also work from LAN browsers.
			conn = new Connection(key, `${baseUrl()}/remote/${encodeURIComponent(key)}/ws`, {
				minReconnectDelay: 500,
				maxReconnectDelay: 5000,
			});
			this.connections.set(key, conn);
		}
		return conn;
	}

	/** Close and forget a remote connection (e.g. when it was deleted). */
	drop(id: string | number) {
		const key = String(id);
		if (key === LOCAL) return;
		this.connections.get(key)?.dispose();
		this.connections.delete(key);
	}
}

export const pool = new ConnectionPool();

export function useConnection(id: string | number = LOCAL) {
	return pool.get(id);
}

/** Re-renders when the socket state changes; returns [state, generation]. */
export function useSocketState(conn: Connection): [SocketState, number] {
	const [value, setValue] = useState<[SocketState, number]>([conn.state, conn.generation]);
	useEffect(() => {
		const update = () => setValue([conn.state, conn.generation]);
		update();
		conn.addEventListener('state', update);
		return () => conn.removeEventListener('state', update);
	}, [conn]);
	return value;
}
