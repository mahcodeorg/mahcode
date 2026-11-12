// Noise_IK_25519_ChaChaPoly_BLAKE2s (Noise rev. 34), relay design §4.
//
// The client is always the initiator and learns the daemon's static key out of
// band (QR / pairing link). The responder role exists for unit tests only: it
// drives `RelayChannel` end-to-end against a fake relay. Handshake payloads are
// empty in v1; non-empty received payloads are ignored by callers.

import { chacha20poly1305 } from '@noble/ciphers/chacha';
import { x25519 } from '@noble/curves/ed25519';
import { blake2s } from '@noble/hashes/blake2s';
import { hmac } from '@noble/hashes/hmac';
import { concatBytes, toHex, utf8 } from './b64';

export const PROTOCOL_NAME = 'Noise_IK_25519_ChaChaPoly_BLAKE2s';
export const DH_LEN = 32;
export const TAG_LEN = 16;
export const MAX_NOISE_MESSAGE = 65_535;
/** Largest transport plaintext: one Noise message minus the AEAD tag. */
export const MAX_PLAINTEXT = MAX_NOISE_MESSAGE - TAG_LEN;
export const MSG1_LEN = DH_LEN + DH_LEN + TAG_LEN + TAG_LEN;
export const MSG2_LEN = DH_LEN + TAG_LEN;

export type Purpose = 'connect' | 'pair';

export interface KeyPair {
  /** 32 bytes, unclamped as generated; X25519 clamps internally. */
  privateKey: Uint8Array;
  publicKey: Uint8Array;
}

export class NoiseError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'NoiseError';
  }
}

export function generateKeyPair(): KeyPair {
  return keyPairFromPrivate(x25519.utils.randomPrivateKey());
}

export function keyPairFromPrivate(privateKey: Uint8Array): KeyPair {
  if (privateKey.length !== DH_LEN) throw new NoiseError('private key must be 32 bytes');
  return { privateKey, publicKey: x25519.getPublicKey(privateKey) };
}

/** `mahcode-relay-v1|<machine_id>|<purpose>` (design §4.1). */
export function prologueFor(machineId: string, purpose: Purpose): Uint8Array {
  return utf8(`mahcode-relay-v1|${machineId}|${purpose}`);
}

function dh(privateKey: Uint8Array, publicKey: Uint8Array): Uint8Array {
  try {
    return x25519.getSharedSecret(privateKey, publicKey);
  } catch {
    // noble rejects low-order points (all-zero shared secret).
    throw new NoiseError('invalid public key');
  }
}

const hash = (data: Uint8Array) => blake2s(data);
const hmacHash = (key: Uint8Array, data: Uint8Array) => hmac(blake2s, key, data);

function hkdf2(ck: Uint8Array, ikm: Uint8Array): [Uint8Array, Uint8Array] {
  const temp = hmacHash(ck, ikm);
  const o1 = hmacHash(temp, Uint8Array.of(1));
  const o2 = hmacHash(temp, concatBytes(o1, Uint8Array.of(2)));
  return [o1, o2];
}

/** 96-bit nonce: 4 zero bytes ‖ `n` as u64 little-endian. */
function nonceBytes(n: number): Uint8Array {
  const nonce = new Uint8Array(12);
  const view = new DataView(nonce.buffer);
  view.setUint32(4, n >>> 0, true);
  view.setUint32(8, Math.floor(n / 2 ** 32), true);
  return nonce;
}

/** One direction of an established channel (or the handshake cipher). */
export class CipherState {
  private n = 0;

  constructor(private readonly key: Uint8Array) {}

  get nonce(): number {
    return this.n;
  }

  encrypt(plaintext: Uint8Array, ad: Uint8Array = new Uint8Array(0)): Uint8Array {
    const out = chacha20poly1305(this.key, nonceBytes(this.next()), ad).encrypt(plaintext);
    return out;
  }

  /** Throws `NoiseError` on authentication failure; the channel must then be closed. */
  decrypt(ciphertext: Uint8Array, ad: Uint8Array = new Uint8Array(0)): Uint8Array {
    if (ciphertext.length < TAG_LEN) throw new NoiseError('ciphertext too short');
    const nonce = nonceBytes(this.n);
    let plaintext: Uint8Array;
    try {
      plaintext = chacha20poly1305(this.key, nonce, ad).decrypt(ciphertext);
    } catch {
      throw new NoiseError('decrypt failed');
    }
    this.next();
    return plaintext;
  }

  private next(): number {
    // The spec bound is 2^63; a JS number counter stays exact far beyond any
    // realistic session, and we refuse to continue before precision is lost.
    if (this.n >= Number.MAX_SAFE_INTEGER) throw new NoiseError('nonce exhausted');
    const n = this.n;
    this.n += 1;
    return n;
  }
}

class SymmetricState {
  h: Uint8Array;
  ck: Uint8Array;
  private cipher: CipherState | null = null;

  constructor() {
    // The protocol name (33 bytes) is longer than HASHLEN, so it is hashed.
    this.h = hash(utf8(PROTOCOL_NAME));
    this.ck = this.h;
  }

  mixHash(data: Uint8Array): void {
    this.h = hash(concatBytes(this.h, data));
  }

  mixKey(ikm: Uint8Array): void {
    const [ck, key] = hkdf2(this.ck, ikm);
    this.ck = ck;
    this.cipher = new CipherState(key);
  }

  encryptAndHash(plaintext: Uint8Array): Uint8Array {
    const out = this.cipher ? this.cipher.encrypt(plaintext, this.h) : plaintext;
    this.mixHash(out);
    return out;
  }

  decryptAndHash(ciphertext: Uint8Array): Uint8Array {
    const out = this.cipher ? this.cipher.decrypt(ciphertext, this.h) : ciphertext;
    this.mixHash(ciphertext);
    return out;
  }

  split(): [CipherState, CipherState] {
    const [k1, k2] = hkdf2(this.ck, new Uint8Array(0));
    return [new CipherState(k1), new CipherState(k2)];
  }
}

/** Result of a completed handshake. */
export interface TransportKeys {
  send: CipherState;
  recv: CipherState;
  /** SymmetricState `h` after message 2 (used for the SAS). */
  handshakeHash: Uint8Array;
}

export interface InitiatorOptions {
  staticKey: KeyPair;
  remoteStatic: Uint8Array;
  prologue: Uint8Array;
  /** Fixed ephemeral key, for test vectors only. */
  ephemeral?: KeyPair;
}

/** IK initiator: `writeMessage1()` then `readMessage2()`. */
export class NoiseInitiator {
  private readonly ss = new SymmetricState();
  private readonly e: KeyPair;
  private stage: 'msg1' | 'msg2' | 'done' = 'msg1';

  constructor(private readonly options: InitiatorOptions) {
    if (options.remoteStatic.length !== DH_LEN) throw new NoiseError('remote static key must be 32 bytes');
    this.e = options.ephemeral ?? generateKeyPair();
    this.ss.mixHash(options.prologue);
    this.ss.mixHash(options.remoteStatic);
  }

  writeMessage1(payload: Uint8Array = new Uint8Array(0)): Uint8Array {
    if (this.stage !== 'msg1') throw new NoiseError('unexpected handshake step');
    const { staticKey, remoteStatic } = this.options;
    this.ss.mixHash(this.e.publicKey);
    this.ss.mixKey(dh(this.e.privateKey, remoteStatic));
    const encryptedStatic = this.ss.encryptAndHash(staticKey.publicKey);
    this.ss.mixKey(dh(staticKey.privateKey, remoteStatic));
    const encryptedPayload = this.ss.encryptAndHash(payload);
    this.stage = 'msg2';
    return concatBytes(this.e.publicKey, encryptedStatic, encryptedPayload);
  }

  /** Returns the transport keys; the (ignored) payload is checked for integrity only. */
  readMessage2(message: Uint8Array): TransportKeys {
    if (this.stage !== 'msg2') throw new NoiseError('unexpected handshake step');
    if (message.length < MSG2_LEN) throw new NoiseError('handshake message too short');
    const re = message.slice(0, DH_LEN);
    this.ss.mixHash(re);
    this.ss.mixKey(dh(this.e.privateKey, re));
    this.ss.mixKey(dh(this.options.staticKey.privateKey, re));
    this.ss.decryptAndHash(message.slice(DH_LEN));
    this.stage = 'done';
    const [c1, c2] = this.ss.split();
    return { send: c1, recv: c2, handshakeHash: this.ss.h };
  }
}

export interface ResponderOptions {
  staticKey: KeyPair;
  prologue: Uint8Array;
  ephemeral?: KeyPair;
}

/** IK responder (tests only): `readMessage1()` then `writeMessage2()`. */
export class NoiseResponder {
  private readonly ss = new SymmetricState();
  private readonly e: KeyPair;
  private re: Uint8Array | null = null;
  private rs: Uint8Array | null = null;

  constructor(private readonly options: ResponderOptions) {
    this.e = options.ephemeral ?? generateKeyPair();
    this.ss.mixHash(options.prologue);
    this.ss.mixHash(options.staticKey.publicKey);
  }

  /** Returns the initiator's static public key. */
  readMessage1(message: Uint8Array): Uint8Array {
    if (this.re) throw new NoiseError('unexpected handshake step');
    if (message.length < MSG1_LEN) throw new NoiseError('handshake message too short');
    const s = this.options.staticKey;
    const re = message.slice(0, DH_LEN);
    this.ss.mixHash(re);
    this.ss.mixKey(dh(s.privateKey, re));
    const rs = this.ss.decryptAndHash(message.slice(DH_LEN, DH_LEN * 2 + TAG_LEN));
    this.ss.mixKey(dh(s.privateKey, rs));
    this.ss.decryptAndHash(message.slice(DH_LEN * 2 + TAG_LEN));
    this.re = re;
    this.rs = rs;
    return rs;
  }

  writeMessage2(payload: Uint8Array = new Uint8Array(0)): { message: Uint8Array; keys: TransportKeys } {
    if (!this.re || !this.rs) throw new NoiseError('unexpected handshake step');
    this.ss.mixHash(this.e.publicKey);
    this.ss.mixKey(dh(this.e.privateKey, this.re));
    this.ss.mixKey(dh(this.e.privateKey, this.rs));
    const encryptedPayload = this.ss.encryptAndHash(payload);
    const [c1, c2] = this.ss.split();
    return {
      message: concatBytes(this.e.publicKey, encryptedPayload),
      keys: { send: c2, recv: c1, handshakeHash: this.ss.h },
    };
  }
}

/** Device fingerprint: BLAKE2s(public key)[0..6], uppercase hex, `XXXX-XXXX-XXXX`. */
export function fingerprint(publicKey: Uint8Array): string {
  const hex = toHex(hash(publicKey).slice(0, 6)).toUpperCase();
  return `${hex.slice(0, 4)}-${hex.slice(4, 8)}-${hex.slice(8, 12)}`;
}

/** Six-digit short authentication string derived from the handshake hash (§7.3). */
export function sas(handshakeHash: Uint8Array): string {
  const digest = hash(concatBytes(utf8('mahcode-sas-v1'), handshakeHash));
  const value = new DataView(digest.buffer, digest.byteOffset, 4).getUint32(0, false);
  return String(value % 1_000_000).padStart(6, '0');
}

/** `123456` → `123 456` for display. */
export function formatSas(code: string): string {
  return `${code.slice(0, 3)} ${code.slice(3)}`;
}
