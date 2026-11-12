// Inner framing (design §4.4) and inner protocol messages (§5, §7.4).
//
// Every application message is one UTF-8 JSON object split into transport
// plaintexts `flags ‖ chunk`. Bit 0 of `flags` = more chunks follow. All
// chunks but the last are exactly CHUNK_SIZE bytes; chunks of one message are
// contiguous.

import { fromUtf8, utf8 } from './b64';
import { MAX_PLAINTEXT } from './noise';

export const CHUNK_SIZE = MAX_PLAINTEXT - 1;
export const MAX_ASSEMBLED = 32 * 1024 * 1024;
const FLAG_MORE = 0x01;

/** A framing violation with the close code the channel must use. */
export class FramingError extends Error {
  constructor(
    message: string,
    readonly code: 4400 | 4413,
  ) {
    super(message);
    this.name = 'FramingError';
  }
}

/** Splits a serialized message into transport plaintexts. */
export function chunkMessage(bytes: Uint8Array): Uint8Array[] {
  const out: Uint8Array[] = [];
  let offset = 0;
  do {
    const end = Math.min(offset + CHUNK_SIZE, bytes.length);
    const more = end < bytes.length;
    const plaintext = new Uint8Array(1 + end - offset);
    plaintext[0] = more ? FLAG_MORE : 0;
    plaintext.set(bytes.subarray(offset, end), 1);
    out.push(plaintext);
    offset = end;
  } while (offset < bytes.length);
  return out;
}

export function encodeMessage(message: InnerMessage | Record<string, unknown>): Uint8Array[] {
  return chunkMessage(utf8(JSON.stringify(message)));
}

/** Reassembles transport plaintexts into complete JSON messages. */
export class Reassembler {
  private parts: Uint8Array[] = [];
  private size = 0;

  /** Returns the parsed object when `plaintext` completed a message. */
  push(plaintext: Uint8Array): Record<string, unknown> | null {
    if (plaintext.length === 0) throw new FramingError('empty transport message', 4400);
    const flags = plaintext[0]!;
    if ((flags & ~FLAG_MORE) !== 0) throw new FramingError('reserved flag bits set', 4400);
    const chunk = plaintext.subarray(1);
    this.size += chunk.length;
    if (this.size > MAX_ASSEMBLED) throw new FramingError('message too large', 4413);
    this.parts.push(chunk.slice());
    if (flags & FLAG_MORE) return null;
    const whole = new Uint8Array(this.size);
    let offset = 0;
    for (const part of this.parts) {
      whole.set(part, offset);
      offset += part.length;
    }
    this.parts = [];
    this.size = 0;
    let parsed: unknown;
    try {
      parsed = JSON.parse(fromUtf8(whole));
    } catch {
      throw new FramingError('malformed inner message', 4400);
    }
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      throw new FramingError('inner message is not an object', 4400);
    }
    return parsed as Record<string, unknown>;
  }
}

export type HeaderList = [string, string][];

/** Messages of the connect purpose (§5); unknown `t` values are ignored by receivers. */
export type InnerMessage =
  | { t: 'hello'; v: number; device_id: string; machine_name: string; daemon_version: string }
  | {
      t: 'http_request';
      id: number;
      method: string;
      path: string;
      headers: HeaderList;
      body?: string;
      body_b64?: string;
    }
  | { t: 'http_response'; id: number; status: number; headers: HeaderList; body?: string; body_b64?: string }
  | { t: 'cancel'; id: number }
  | { t: 'ws_open'; id: number; path: string; protocols: string[] }
  | { t: 'ws_opened'; id: number; protocol: string | null }
  | { t: 'ws_message'; id: number; text?: string; binary_b64?: string }
  | { t: 'ws_close'; id: number; code: number; reason: string; http_status?: number }
  | { t: 'ping'; nonce: string }
  | { t: 'pong'; nonce: string }
  | { t: 'error'; id?: number; code: string; message: string };

/** Messages of the pair purpose (§7.4). */
export type PairMessage =
  | { t: 'pair_request'; v: 1; code: string; device_name: string; platform: string }
  | { t: 'pair_status'; status: string }
  | {
      t: 'pair_result';
      status: string;
      device_id?: string;
      client_token?: string;
      machine_id?: string;
      machine_name?: string;
    };

/** Request headers the daemon forwards (§5); others are not sent at all. */
export const REQUEST_HEADER_ALLOW = new Set([
  'accept',
  'accept-language',
  'content-type',
  'if-none-match',
  'if-modified-since',
]);
