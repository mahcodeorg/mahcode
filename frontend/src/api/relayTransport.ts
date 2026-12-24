// `Transport` over an end-to-end encrypted relay channel (design §5, §8.2).
//
// HTTP requests become `http_request` inner messages (allow-listed headers
// only, never a bearer token: the Noise device identity authenticates us);
// the daemon's status and `Retry-After` flow back into `ApiClient`'s existing
// 401/429 handling. `/api/ws` becomes a virtual socket on the same channel.

import { RELAY_REVOKED_MESSAGE } from '../store/authState';
import { fromBase64 } from '../relay/b64';
import type { RelayChannel, HttpResponseMessage } from '../relay/channel';
import { REQUEST_HEADER_ALLOW, type HeaderList } from '../relay/framing';
import type { RequestInit, Transport, TransportResponse, VirtualSocket } from './transport';

function toResponse(message: HttpResponseMessage): TransportResponse {
  const headers = Array.isArray(message.headers) ? message.headers : [];
  return {
    status: message.status,
    headers: {
      get(name: string) {
        const wanted = name.toLowerCase();
        const found = headers.find((pair) => Array.isArray(pair) && String(pair[0]).toLowerCase() === wanted);
        return found ? String(found[1]) : null;
      },
    },
    async text() {
      if (typeof message.body === 'string') return message.body;
      if (typeof message.body_b64 === 'string') return new TextDecoder().decode(fromBase64(message.body_b64));
      return '';
    },
    async arrayBuffer() {
      const bytes =
        typeof message.body_b64 === 'string'
          ? fromBase64(message.body_b64)
          : new TextEncoder().encode(typeof message.body === 'string' ? message.body : '');
      return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
    },
  };
}

export class RelayTransport implements Transport {
  readonly kind = 'relay' as const;
  readonly rejectedMessage = RELAY_REVOKED_MESSAGE;

  constructor(readonly channel: RelayChannel) {}

  async request(method: string, path: string, init: RequestInit): Promise<TransportResponse> {
    const headers: HeaderList = Object.entries(init.headers).filter(([name]) => REQUEST_HEADER_ALLOW.has(name.toLowerCase()));
    const response = await this.channel.request(
      { method, path, headers, ...(init.body !== undefined ? { body: init.body } : {}) },
      init.signal,
    );
    return toResponse(response);
  }

  openSocket(path: string, protocols: string[]): VirtualSocket {
    return this.channel.openSocket(path, protocols);
  }

  recycle(silentMs: number): void {
    this.channel.resetIfSilent(silentMs);
  }

  wake(replace: boolean): void {
    this.channel.wake(replace);
  }

  dispose(): void {
    this.channel.dispose();
  }
}
