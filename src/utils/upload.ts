/**
 * Files dropped on a terminal are uploaded to the terminal's own server (a remote
 * terminal gets a path on the remote machine) and their paths pasted into it. The
 * server keeps them for a day (crates/super-terminal/src/uploads.rs).
 */
import type { Connection } from './connection';

/** Raw bytes per message: about 5.6 MB once base64 encoded, under the 16 MB frame limit. */
const CHUNK_BYTES = 4 * 1024 * 1024;

/** Quote a path for the shell when it has anything a shell would interpret. */
export function shellQuote(path: string) {
	return /^[A-Za-z0-9_./~@%+=:,-]+$/.test(path) ? path : `'${path.replace(/'/g, `'\\''`)}'`;
}

function base64(buffer: ArrayBuffer) {
	const bytes = new Uint8Array(buffer);
	let binary = '';
	for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	return btoa(binary);
}

function randomId() {
	const bytes = crypto.getRandomValues(new Uint8Array(10));
	return Array.from(bytes, (b) => (b % 36).toString(36)).join('');
}

/** Upload `file` in chunks; resolves to its path on the server. */
export async function uploadFile(conn: Connection, file: File): Promise<string> {
	const id = randomId();
	for (let offset = 0; ; ) {
		const piece = file.slice(offset, offset + CHUNK_BYTES);
		const last = offset + piece.size >= file.size;
		const reply = await conn.fetch<{ path: string | null }>('post:terminal-upload', {
			namespace: 'terminal',
			data: { id, name: file.name, offset, last, data: base64(await piece.arrayBuffer()) },
			// Not queued for later: the user is waiting for the path now.
			dropIfClosed: true,
		});
		offset += piece.size;
		if (last) {
			if (!reply?.path) throw new Error('The server did not return a path');
			return reply.path;
		}
	}
}
