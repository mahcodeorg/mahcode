// Pairing with a daemon through the relay (design §7).
//
// 1. Parse the `mahcode://pair?...` link (from a QR code, paste, or deep link).
// 2. Generate a fresh X25519 keypair for this machine.
// 3. Open `wss://<relay>/v1/pair/<mid>` with the gate-hash subprotocol, run
//    Noise IK (prologue `…|pair`), send `pair_request`.
// 4. Show the SAS ("Enter on your computer: 123 456") and our fingerprint
//    while the human approves on the computer.
// 5. `pair_result approved` carries the client token; the caller stores it
//    with the private key and adds "<name> (via relay)".

import { sha256 } from '@noble/hashes/sha2';
import { formatRetryIn } from '../store/authState';
import type { RelayInfo, RelaySecrets } from '../store/servers';
import { fromBase64, toBase64Url, toHex, utf8 } from './b64';
import type { PairMessage } from './framing';
import { fingerprint, generateKeyPair, prologueFor, sas, type KeyPair } from './noise';
import { SecureSocket, relaySocketUrl, type WebSocketFactory } from './secureSocket';

export interface PairingLink {
  relayUrl: string;
  machineId: string;
  /** Machine label from the link (sanitized). */
  name: string;
  /** Daemon static public key, base64url (as in the link). */
  daemonKey: string;
  code: string;
  /** Expiry, Unix milliseconds. */
  expiresAt: number;
}

export class PairingLinkError extends Error {
  constructor(
    message: string,
    readonly reason: 'invalid' | 'version' | 'expired' = 'invalid',
  ) {
    super(message);
    this.name = 'PairingLinkError';
  }
}

const CODE_RE = /^[0-9a-hjkmnp-tv-z]{16}$/;
const MACHINE_RE = /^[0-9a-f]{32}$/;
const LINK_RE = /^mahcode:\/\/pair\/?\?(.*)$/is;

/** Strips control characters, ANSI escapes and bidi overrides; trims to `max`. */
export function sanitizeLabel(text: string, max = 64): string {
  return text
    .replace(/\u001b\[[0-9;?]*[ -/]*[@-~]/g, '')
    .replace(/[\u0000-\u001f\u007f-\u009f‎‏‪-‮⁦-⁩]/g, '')
    .trim()
    .slice(0, max);
}

/** Dev/test relays: plain http only to the local machine. */
function isAllowedRelayUrl(url: URL): boolean {
  if (url.protocol === 'https:') return true;
  return url.protocol === 'http:' && (url.hostname === 'localhost' || url.hostname === '127.0.0.1');
}

export function parsePairingLink(text: string, now = Date.now()): PairingLink {
  const match = LINK_RE.exec(text.trim());
  if (!match) throw new PairingLinkError('Not a mahcode pairing link (mahcode://pair?…).');
  const params = new URLSearchParams(match[1]!.split('#')[0]);
  const v = params.get('v');
  if (v !== '1') throw new PairingLinkError('This pairing link needs a newer app. Update the app.', 'version');
  const relay = params.get('relay') ?? '';
  let relayUrl: URL;
  try {
    relayUrl = new URL(relay);
  } catch {
    throw new PairingLinkError('The pairing link has no valid relay address.');
  }
  if (!isAllowedRelayUrl(relayUrl)) throw new PairingLinkError('The relay address must use https://.');
  const machineId = params.get('machine') ?? '';
  if (!MACHINE_RE.test(machineId)) throw new PairingLinkError('The pairing link has an invalid machine id.');
  const daemonKey = params.get('key') ?? '';
  let keyBytes: Uint8Array;
  try {
    keyBytes = fromBase64(daemonKey);
  } catch {
    throw new PairingLinkError('The pairing link has an invalid machine key.');
  }
  if (keyBytes.length !== 32 || /[+/=]/.test(daemonKey)) throw new PairingLinkError('The pairing link has an invalid machine key.');
  const code = params.get('code') ?? '';
  if (!CODE_RE.test(code)) throw new PairingLinkError('The pairing link has an invalid code.');
  const exp = Number(params.get('exp'));
  if (!Number.isSafeInteger(exp) || exp <= 0) throw new PairingLinkError('The pairing link has no valid expiry.');
  const expiresAt = exp * 1000;
  if (expiresAt <= now) throw new PairingLinkError('This pairing link has expired. Start a new pairing on your computer.', 'expired');
  const origin = relayUrl.origin + relayUrl.pathname.replace(/\/+$/, '');
  return {
    relayUrl: origin,
    machineId,
    name: sanitizeLabel(params.get('name') ?? '') || 'mahcode machine',
    daemonKey,
    code,
    expiresAt,
  };
}

/** `hex(SHA-256("mahcode-pair-gate-v1:" + machine_id + ":" + code))` (§7.2). */
export function gateHash(machineId: string, code: string): string {
  return toHex(sha256(utf8(`mahcode-pair-gate-v1:${machineId}:${code}`)));
}

/** Lowercase hex SHA-256 of a token's text form (as stored by the relay). */
export function tokenHash(token: string): string {
  return toHex(sha256(utf8(token)));
}

export type PairFailureKind = 'bad_code' | 'busy' | 'expired' | 'rejected' | 'throttled' | 'offline' | 'error';

export class PairingFailure extends Error {
  constructor(
    readonly kind: PairFailureKind,
    message: string,
  ) {
    super(message);
    this.name = 'PairingFailure';
  }
}

const FAILURE_TEXT: Record<Exclude<PairFailureKind, 'throttled'>, string> = {
  bad_code: 'The computer did not accept the pairing code. Start a new pairing there.',
  busy: 'Another device is already using this pairing link. Start a new pairing on your computer.',
  expired: 'This pairing link has expired or was cancelled. Start a new pairing on your computer.',
  rejected: 'Pairing was rejected on the computer.',
  offline: 'The computer is offline (it has no connection to the relay).',
  error: 'Pairing failed. Start a new pairing on your computer and try again.',
};

function failure(kind: PairFailureKind, detail?: string): PairingFailure {
  if (kind === 'throttled') return new PairingFailure(kind, `Too many failed attempts — ${detail ?? 'try again later'}`);
  return new PairingFailure(kind, FAILURE_TEXT[kind]);
}

export interface PairingResult {
  machineName: string;
  relay: RelayInfo;
  secrets: RelaySecrets;
}

export interface PairingOptions {
  deviceName: string;
  platform: 'android' | 'ios' | 'macos' | 'web';
  factory?: WebSocketFactory;
  /** Fixed device key (tests). */
  deviceKey?: KeyPair;
  now?: () => number;
}

export interface PairingEvents {
  /** Handshake done; `fingerprint` is this device's. */
  onSecured?(info: { fingerprint: string; sas: string }): void;
  /** The daemon accepted the code and waits for the human to type the SAS. */
  onWaitingApproval?(info: { fingerprint: string; sas: string }): void;
}

export interface PairingHandle {
  result: Promise<PairingResult>;
  cancel(): void;
}

export const PAIR_HANDSHAKE_TIMEOUT_MS = 15_000;

export function startPairing(link: PairingLink, options: PairingOptions, events: PairingEvents = {}): PairingHandle {
  const deviceKey = options.deviceKey ?? generateKeyPair();
  const ownFingerprint = fingerprint(deviceKey.publicKey);
  let code = '';
  let settled = false;
  let socket: SecureSocket | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let resolveResult!: (result: PairingResult) => void;
  let rejectResult!: (error: Error) => void;
  const result = new Promise<PairingResult>((resolve, reject) => {
    resolveResult = resolve;
    rejectResult = reject;
  });

  const settle = (outcome: PairingResult | Error) => {
    if (settled) return;
    settled = true;
    if (timer) clearTimeout(timer);
    socket?.close(1000, '');
    if (outcome instanceof Error) rejectResult(outcome);
    else resolveResult(outcome);
  };

  const onMessage = (message: PairMessage) => {
    if (message.t === 'pair_status' && message.status === 'waiting_approval') {
      events.onWaitingApproval?.({ fingerprint: ownFingerprint, sas: code });
      return;
    }
    if (message.t !== 'pair_result') return;
    if (message.status !== 'approved') {
      const kind = (['bad_code', 'busy', 'expired', 'rejected'] as const).find((k) => k === message.status) ?? 'error';
      settle(failure(kind));
      return;
    }
    const { device_id: deviceId, client_token: clientToken, machine_id: machineId } = message;
    if (typeof deviceId !== 'string' || typeof clientToken !== 'string' || machineId !== link.machineId) {
      settle(failure('error'));
      return;
    }
    settle({
      machineName: sanitizeLabel(message.machine_name ?? '') || link.name,
      relay: { relayUrl: link.relayUrl, machineId: link.machineId, daemonKey: link.daemonKey, deviceId },
      secrets: { clientToken, devicePrivateKey: toBase64Url(deviceKey.privateKey) },
    });
  };

  try {
    socket = new SecureSocket(
      {
        url: relaySocketUrl(link.relayUrl, `/v1/pair/${link.machineId}`),
        protocols: ['mahcode-relay.v1', `mahcode-relay.pair.${gateHash(link.machineId, link.code)}`],
        prologue: prologueFor(link.machineId, 'pair'),
        staticKey: deviceKey,
        remoteStatic: fromBase64(link.daemonKey),
        factory: options.factory,
      },
      {
        onHandshake: (keys) => {
          if (timer) clearTimeout(timer);
          timer = null;
          code = sas(keys.handshakeHash);
          events.onSecured?.({ fingerprint: ownFingerprint, sas: code });
          socket?.send({
            t: 'pair_request',
            v: 1,
            code: link.code,
            device_name: sanitizeLabel(options.deviceName) || 'mahcode device',
            platform: options.platform,
          } satisfies PairMessage);
        },
        onMessage: (message) => onMessage(message as PairMessage),
        onClose: (closeCode, reason) => {
          if (closeCode === 4408) settle(failure('expired'));
          else if (closeCode === 4429) {
            const seconds = Number(/retry_after=(\d+)/.exec(reason)?.[1] ?? 300);
            const now = options.now?.() ?? Date.now();
            settle(failure('throttled', formatRetryIn(now + seconds * 1000, now)));
          } else if (closeCode === 4503) settle(failure('offline'));
          else settle(failure('error'));
        },
      },
    );
  } catch {
    settle(failure('error'));
  }
  timer = setTimeout(() => settle(failure('error')), PAIR_HANDSHAKE_TIMEOUT_MS);
  if (settled && timer) clearTimeout(timer);

  return {
    result,
    cancel: () => settle(new PairingFailure('error', 'Pairing cancelled.')),
  };
}
