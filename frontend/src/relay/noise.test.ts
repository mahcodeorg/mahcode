/// <reference types="node" />
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { fromHex, fromUtf8, toHex, utf8 } from './b64';
import { CHUNK_SIZE, Reassembler, chunkMessage } from './framing';
import { gateHash, tokenHash } from './pairing';
import {
  MSG1_LEN,
  MSG2_LEN,
  NoiseError,
  NoiseInitiator,
  NoiseResponder,
  fingerprint,
  formatSas,
  keyPairFromPrivate,
  prologueFor,
  sas,
  type TransportKeys,
} from './noise';

const fill = (byte: number) => new Uint8Array(32).fill(byte);

/**
 * Known answers produced with Rust `snow` 0.9.6 (default resolver) for
 * keys filled with 0x01 (initiator static), 0x02 (initiator ephemeral),
 * 0x03 (responder static), 0x04 (responder ephemeral) and the connect prologue
 * of machine 00112233445566778899aabbccddeeff; empty handshake payloads.
 */
const SNOW = {
  initiatorPublic: 'a4e09292b651c278b9772c569f5fa9bb13d906b46ab68c9df9dc2b4409f8a209',
  responderPublic: '5dfedd3b6bd47f6fa28ee15d969d5bb0ea53774d488bdaf9df1c6e0124b3ef22',
  msg1:
    'ce8d3ad1ccb633ec7b70c17814a5c76ecd029685050d344745ba05870e587d594391bcfef3f1b0f051873c2103356110' +
    'f8056ef928c4354783347c74dc7b71b70c8f6d73964023ddd0bc583c6a4b7e7fe8d1c1a0397e551b26210979e8fdc119',
  msg2: 'ac01b2209e86354fb853237b5de0f4fab13c7fcbf433a61c019369617fecf10bbc5bba5df6d1c8f0394424c84566eb23',
  handshakeHash: 'eb487acaf42d91f44293c99c725f516d6cf421bad83156e61a13b2d47fe0c3cd',
  transport: [
    { from: 'initiator', plaintext: '\u0000{"t":"ping","nonce":"1"}', ciphertext: '485430a75ea4f9c2e654241e3531c28e3a8e0fef8f654e17b4951732fc81bce60d224fbe7319d0fbe9' },
    { from: 'responder', plaintext: '\u0000hello', ciphertext: 'f0444f8f341ee92796d0fafe13ecd54ae20bec86a885' },
    { from: 'initiator', plaintext: '\u0000second', ciphertext: '298d818d0d6bf4fcd55f8c52a204519ce1bf8c1049172c' },
  ],
};

interface HandshakeVector {
  name: string;
  prologue_utf8: string;
  initiator_static_private: string;
  initiator_static_public: string;
  initiator_ephemeral_private: string;
  responder_static_private: string;
  responder_static_public: string;
  responder_ephemeral_private: string;
  msg1: string;
  msg2: string;
  handshake_hash: string;
  sas: string;
  initiator_fingerprint: string;
  transport: { from: 'initiator' | 'responder'; plaintext: string; ciphertext: string }[];
}

interface VectorFile {
  protocol: string;
  version: number;
  handshakes: HandshakeVector[];
  chunking: { name: string; message_len: number; message_byte: string; chunk_plaintext_lens: number[]; chunk_flags: number[] }[];
  derived: { name: string; machine_id?: string; code?: string; gate_hash?: string; token?: string; token_hash?: string }[];
}

const VECTOR_URL = new URL('../../../crates/mahcode-server/tests/fixtures/noise_ik_vectors.json', import.meta.url);
const VECTOR_PATH = fileURLToPath(VECTOR_URL);

function handshake(v: {
  is: string;
  ie: string;
  rs: string;
  re: string;
  prologue: string;
}): { msg1: Uint8Array; msg2: Uint8Array; init: TransportKeys; resp: TransportKeys; seenStatic: Uint8Array } {
  const initiatorStatic = keyPairFromPrivate(fromHex(v.is));
  const responderStatic = keyPairFromPrivate(fromHex(v.rs));
  const initiator = new NoiseInitiator({
    staticKey: initiatorStatic,
    remoteStatic: responderStatic.publicKey,
    prologue: utf8(v.prologue),
    ephemeral: keyPairFromPrivate(fromHex(v.ie)),
  });
  const responder = new NoiseResponder({
    staticKey: responderStatic,
    prologue: utf8(v.prologue),
    ephemeral: keyPairFromPrivate(fromHex(v.re)),
  });
  const msg1 = initiator.writeMessage1();
  const seenStatic = responder.readMessage1(msg1);
  const { message: msg2, keys: resp } = responder.writeMessage2();
  const init = initiator.readMessage2(msg2);
  return { msg1, msg2, init, resp, seenStatic };
}

describe('Noise IK known answers (snow 0.9.6)', () => {
  const run = () =>
    handshake({ is: '01'.repeat(32), ie: '02'.repeat(32), rs: '03'.repeat(32), re: '04'.repeat(32), prologue: 'mahcode-relay-v1|00112233445566778899aabbccddeeff|connect' });

  it('reproduces both handshake messages and the handshake hash', () => {
    const { msg1, msg2, init, resp, seenStatic } = run();
    expect(toHex(keyPairFromPrivate(fill(1)).publicKey)).toBe(SNOW.initiatorPublic);
    expect(toHex(keyPairFromPrivate(fill(3)).publicKey)).toBe(SNOW.responderPublic);
    expect(msg1.length).toBe(MSG1_LEN);
    expect(msg2.length).toBe(MSG2_LEN);
    expect(toHex(msg1)).toBe(SNOW.msg1);
    expect(toHex(msg2)).toBe(SNOW.msg2);
    expect(toHex(init.handshakeHash)).toBe(SNOW.handshakeHash);
    expect(toHex(resp.handshakeHash)).toBe(SNOW.handshakeHash);
    expect(toHex(seenStatic)).toBe(SNOW.initiatorPublic);
  });

  it('matches every transport ciphertext in both directions', () => {
    const { init, resp } = run();
    for (const step of SNOW.transport) {
      const [sender, receiver] = step.from === 'initiator' ? [init, resp] : [resp, init];
      const ciphertext = sender.send.encrypt(utf8(step.plaintext));
      expect(toHex(ciphertext)).toBe(step.ciphertext);
      expect(fromUtf8(receiver.recv.decrypt(ciphertext))).toBe(step.plaintext);
    }
  });
});

describe('Noise IK behaviour', () => {
  it('binds the prologue: a pair handshake cannot be read as connect', () => {
    const responderStatic = keyPairFromPrivate(fill(9));
    const initiator = new NoiseInitiator({
      staticKey: keyPairFromPrivate(fill(8)),
      remoteStatic: responderStatic.publicKey,
      prologue: prologueFor('ab'.repeat(16), 'pair'),
    });
    const responder = new NoiseResponder({ staticKey: responderStatic, prologue: prologueFor('ab'.repeat(16), 'connect') });
    expect(() => responder.readMessage1(initiator.writeMessage1())).toThrow(NoiseError);
  });

  it('rejects a tampered transport message and a wrong responder key', () => {
    const { init, resp } = handshake({ is: '05'.repeat(32), ie: '06'.repeat(32), rs: '07'.repeat(32), re: '08'.repeat(32), prologue: 'p' });
    const ciphertext = init.send.encrypt(utf8('\u0000{}'));
    ciphertext[0] = ciphertext[0]! ^ 1;
    expect(() => resp.recv.decrypt(ciphertext)).toThrow(NoiseError);

    const initiator = new NoiseInitiator({ staticKey: keyPairFromPrivate(fill(1)), remoteStatic: keyPairFromPrivate(fill(2)).publicKey, prologue: utf8('p') });
    const impostor = new NoiseResponder({ staticKey: keyPairFromPrivate(fill(3)), prologue: utf8('p') });
    expect(() => impostor.readMessage1(initiator.writeMessage1())).toThrow(NoiseError);
  });

  it('formats fingerprints and SAS codes', () => {
    expect(fingerprint(fill(1))).toMatch(/^[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}$/);
    const code = sas(fromHex(SNOW.handshakeHash));
    expect(code).toMatch(/^\d{6}$/);
    expect(formatSas('123456')).toBe('123 456');
  });
});

describe.skipIf(!existsSync(VECTOR_PATH))('cross-language vectors (crates/mahcode-server/tests/fixtures)', () => {
  const file = (): VectorFile => JSON.parse(readFileSync(VECTOR_URL, 'utf8')) as VectorFile;

  it('declares the protocol and version', () => {
    expect(file().protocol).toBe('Noise_IK_25519_ChaChaPoly_BLAKE2s');
    expect(file().version).toBe(1);
    expect(file().handshakes.length).toBeGreaterThanOrEqual(2);
  });

  it('reproduces every handshake, SAS, fingerprint and transport message', () => {
    for (const v of file().handshakes) {
      expect(toHex(keyPairFromPrivate(fromHex(v.initiator_static_private)).publicKey), v.name).toBe(v.initiator_static_public);
      expect(toHex(keyPairFromPrivate(fromHex(v.responder_static_private)).publicKey), v.name).toBe(v.responder_static_public);
      const run = handshake({
        is: v.initiator_static_private,
        ie: v.initiator_ephemeral_private,
        rs: v.responder_static_private,
        re: v.responder_ephemeral_private,
        prologue: v.prologue_utf8,
      });
      expect(toHex(run.msg1), v.name).toBe(v.msg1);
      expect(toHex(run.msg2), v.name).toBe(v.msg2);
      expect(toHex(run.init.handshakeHash), v.name).toBe(v.handshake_hash);
      expect(sas(run.init.handshakeHash), v.name).toBe(v.sas);
      expect(fingerprint(fromHex(v.initiator_static_public)), v.name).toBe(v.initiator_fingerprint);
      for (const step of v.transport) {
        const [sender, receiver] = step.from === 'initiator' ? [run.init, run.resp] : [run.resp, run.init];
        const ciphertext = sender.send.encrypt(fromHex(step.plaintext));
        expect(toHex(ciphertext), v.name).toBe(step.ciphertext);
        expect(toHex(receiver.recv.decrypt(ciphertext)), v.name).toBe(step.plaintext);
      }
      const framed = v.transport.filter((step) => step.plaintext.startsWith('00') && step.plaintext.length > 2);
      for (const step of framed) {
        const parsed = new Reassembler().push(fromHex(step.plaintext));
        expect(parsed, v.name).toBeTypeOf('object');
      }
    }
  });

  it('reproduces chunking and derived values', () => {
    const data = file();
    for (const c of data.chunking) {
      const chunks = chunkMessage(new Uint8Array(c.message_len).fill(parseInt(c.message_byte, 16)));
      expect(chunks.map((chunk) => chunk.length), c.name).toEqual(c.chunk_plaintext_lens);
      expect(chunks.map((chunk) => chunk[0]), c.name).toEqual(c.chunk_flags);
      expect(chunks.slice(0, -1).every((chunk) => chunk.length === CHUNK_SIZE + 1)).toBe(true);
    }
    for (const d of data.derived) {
      if (d.gate_hash !== undefined) expect(gateHash(d.machine_id!, d.code!), d.name).toBe(d.gate_hash);
      if (d.token_hash !== undefined) expect(tokenHash(d.token!), d.name).toBe(d.token_hash);
    }
  });
});
