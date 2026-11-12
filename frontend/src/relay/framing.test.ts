import { describe, expect, it } from 'vitest';
import { fromBase64, fromHex, toBase64, toBase64Url, toHex, utf8 } from './b64';
import { CHUNK_SIZE, FramingError, MAX_ASSEMBLED, Reassembler, chunkMessage, encodeMessage } from './framing';

describe('chunkMessage', () => {
  it('emits one final chunk for small and empty messages', () => {
    expect(chunkMessage(new Uint8Array(0))).toEqual([Uint8Array.of(0)]);
    const [only] = chunkMessage(utf8('{}'));
    expect(Array.from(only!)).toEqual([0, 123, 125]);
  });

  it('uses full 65518-byte chunks with the more flag except the last', () => {
    const chunks = chunkMessage(new Uint8Array(70_000).fill(0x61));
    expect(chunks.map((c) => c.length)).toEqual([65_519, 4_483]);
    expect(chunks.map((c) => c[0])).toEqual([1, 0]);
    expect(chunkMessage(new Uint8Array(CHUNK_SIZE)).map((c) => c[0])).toEqual([0]);
  });
});

describe('Reassembler', () => {
  it('round-trips a multi-chunk JSON message', () => {
    const message = { t: 'http_response', id: 7, status: 200, headers: [], body: 'é'.repeat(80_000) };
    const reassembler = new Reassembler();
    const chunks = encodeMessage(message);
    expect(chunks.length).toBe(3);
    const results = chunks.map((chunk) => reassembler.push(chunk));
    expect(results.slice(0, -1)).toEqual([null, null]);
    expect(results.at(-1)).toEqual(message);
  });

  it('rejects reserved flag bits, empty plaintexts and non-object JSON with 4400', () => {
    const code = (fn: () => unknown) => {
      try {
        fn();
      } catch (error) {
        return (error as FramingError).code;
      }
      return null;
    };
    expect(code(() => new Reassembler().push(Uint8Array.of(2, 123, 125)))).toBe(4400);
    expect(code(() => new Reassembler().push(new Uint8Array(0)))).toBe(4400);
    expect(code(() => new Reassembler().push(Uint8Array.of(0, ...utf8('[1]'))))).toBe(4400);
    expect(code(() => new Reassembler().push(Uint8Array.of(0, 0xff)))).toBe(4400);
  });

  it('closes 4413 when the assembled message exceeds 32 MiB', () => {
    const reassembler = new Reassembler();
    const chunk = new Uint8Array(CHUNK_SIZE + 1);
    chunk[0] = 1;
    let error: unknown = null;
    try {
      for (let i = 0; i * CHUNK_SIZE <= MAX_ASSEMBLED + CHUNK_SIZE; i += 1) reassembler.push(chunk);
    } catch (caught) {
      error = caught;
    }
    expect((error as FramingError).code).toBe(4413);
  });
});

describe('b64', () => {
  it('encodes and decodes base64, base64url and hex', () => {
    const bytes = Uint8Array.from([0xfb, 0xff, 0x00, 0x10, 0x3e]);
    expect(toBase64(bytes)).toBe('+/8AED4=');
    expect(toBase64Url(bytes)).toBe('-_8AED4');
    expect(Array.from(fromBase64('+/8AED4='))).toEqual(Array.from(bytes));
    expect(Array.from(fromBase64('-_8AED4'))).toEqual(Array.from(bytes));
    expect(toBase64Url(new Uint8Array(32).fill(7))).toHaveLength(43);
    expect(toHex(fromHex('00ff10'))).toBe('00ff10');
    expect(() => fromBase64('a$')).toThrow();
    expect(() => fromHex('0g')).toThrow();
  });
});
