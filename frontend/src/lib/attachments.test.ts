import { describe, expect, it } from 'vitest';
import {
  MAX_ATTACHMENTS,
  MAX_SOURCE_BYTES,
  addFiles,
  buildMessageContent,
  dataUrlPayload,
  dragHasFiles,
  filesFromTransfer,
  imageFilesFromClipboard,
  rejectReason,
  removeAttachment,
  splitAttachments,
  type Attachment,
} from './attachments';

const SID = '0f8fad5b-d9cb-469f-a165-70867728950e';
const IMG = '7c9e6679-7425-40de-944b-e07fc1f90ae7';
const IMG2 = '16fd2706-8baf-433b-82eb-8c7fada847da';
const PATH = `/Users/me/.local/share/mahcode/transcripts/attachments/${SID}/${IMG}.png`;
const PATH2 = `/Users/me/.local/share/mahcode/transcripts/attachments/${SID}/${IMG2}.jpg`;

const file = (name: string, type: string, size = 1000) => ({ name, type, size });
const prepared = (f: { name: string; type: string; size: number }): Promise<Attachment> =>
  Promise.resolve({ id: f.name, name: f.name, mime: f.type, dataUrl: `data:${f.type};base64,AAAA`, size: f.size });

function transfer(files: File[], kinds: string[] = files.map(() => 'file')) {
  const items = files.map((f, i) => ({ kind: kinds[i]!, getAsFile: () => f }));
  return { files: files as unknown as FileList, items: items as unknown as DataTransferItemList };
}

describe('attachment validation', () => {
  it('accepts png/jpeg/gif/webp and rejects other types or oversized files', () => {
    for (const type of ['image/png', 'image/jpeg', 'image/gif', 'image/webp']) expect(rejectReason(file('a', type))).toBeNull();
    expect(rejectReason(file('a.svg', 'image/svg+xml'))).toMatch(/a\.svg: unsupported/);
    expect(rejectReason(file('notes.txt', 'text/plain'))).toMatch(/unsupported/);
    expect(rejectReason(file('big.png', 'image/png', MAX_SOURCE_BYTES + 1))).toMatch(/big\.png: larger than 10 MB/);
  });
});

describe('addFiles / removeAttachment', () => {
  it('adds prepared images and reports bad files inline', async () => {
    const result = await addFiles([], [file('a.png', 'image/png'), file('b.pdf', 'application/pdf'), file('c.webp', 'image/webp')], prepared);
    expect(result.attachments.map((a) => a.name)).toEqual(['a.png', 'c.webp']);
    expect(result.errors).toEqual([expect.stringMatching(/b\.pdf: unsupported/)]);
    expect(removeAttachment(result.attachments, 'a.png').map((a) => a.name)).toEqual(['c.webp']);
  });

  it(`stops at ${MAX_ATTACHMENTS} images per message`, async () => {
    const files = Array.from({ length: MAX_ATTACHMENTS + 2 }, (_, i) => file(`${i}.png`, 'image/png'));
    const result = await addFiles([], files, prepared);
    expect(result.attachments).toHaveLength(MAX_ATTACHMENTS);
    expect(result.errors).toEqual([`Up to ${MAX_ATTACHMENTS} images per message (2 not added)`]);
  });

  it('turns preparation failures into per-file errors', async () => {
    const result = await addFiles([], [file('broken.png', 'image/png')], () => Promise.reject(new Error('not a readable image')));
    expect(result.attachments).toEqual([]);
    expect(result.errors).toEqual(['broken.png: not a readable image']);
  });
});

describe('paste / drop handlers', () => {
  const png = new File([new Uint8Array([1])], 'shot.png', { type: 'image/png' });
  const txt = new File(['x'], 'a.txt', { type: 'text/plain' });

  it('extracts dropped files from items, falling back to files', () => {
    expect(filesFromTransfer(transfer([png, txt]))).toEqual([png, txt]);
    expect(filesFromTransfer({ files: [png] as unknown as FileList, items: [] as unknown as DataTransferItemList })).toEqual([png]);
    expect(filesFromTransfer(null)).toEqual([]);
  });

  it('pastes only image files and leaves text pastes alone', () => {
    expect(imageFilesFromClipboard(transfer([png, txt]))).toEqual([png]);
    expect(imageFilesFromClipboard(transfer([txt]))).toEqual([]);
    expect(imageFilesFromClipboard(transfer([png], ['string']))).toEqual([png]);
  });

  it('detects file drags', () => {
    expect(dragHasFiles({ types: ['Files'] } as unknown as DataTransfer)).toBe(true);
    expect(dragHasFiles({ types: ['text/plain'] } as unknown as DataTransfer)).toBe(false);
  });

  it('end to end: dropped files become attachments', async () => {
    const result = await addFiles([], filesFromTransfer(transfer([png, txt])), prepared);
    expect(result.attachments.map((a) => a.name)).toEqual(['shot.png']);
    expect(result.errors).toHaveLength(1);
  });
});

describe('wire format', () => {
  it('splits data URLs into upload payloads', () => {
    expect(dataUrlPayload('data:image/png;base64,iVBORw0=')).toEqual({ mime: 'image/png', data: 'iVBORw0=' });
    expect(() => dataUrlPayload('data:image/png,raw')).toThrow();
  });

  it('appends daemon paths to the message text, one per line', () => {
    expect(buildMessageContent('  look at this ', [PATH, PATH2])).toBe(`look at this\n\n${PATH}\n${PATH2}`);
    expect(buildMessageContent('', [PATH])).toBe(PATH);
    expect(buildMessageContent('hi', [])).toBe('hi');
  });

  it('round-trips: history text splits back into text and image refs', () => {
    const parsed = splitAttachments(buildMessageContent('look', [PATH, PATH2]));
    expect(parsed.text).toBe('look');
    expect(parsed.images).toEqual([
      { path: PATH, sessionId: SID, name: `${IMG}.png` },
      { path: PATH2, sessionId: SID, name: `${IMG2}.jpg` },
    ]);
  });

  it('leaves ordinary text and inline paths untouched', () => {
    const text = `see ${PATH} please\n/tmp/attachments/x/y.png`;
    expect(splitAttachments(text)).toEqual({ text, images: [] });
  });
});
