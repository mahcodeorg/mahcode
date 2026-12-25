import { describe, expect, it, vi } from 'vitest';
import {
  MAX_ATTACHMENTS,
  MAX_FILE_BYTES,
  addFiles,
  buildMessageContent,
  dataUrlPayload,
  dragHasFiles,
  filesFromTransfer,
  filesFromClipboard,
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

const file = (name: string, type: string, size = 1000) => {
  const made = new File(['x'], name, { type });
  Object.defineProperty(made, 'size', { value: size });
  return made;
};
const prepared = (f: File): Promise<Attachment> =>
  Promise.resolve({ id: f.name, name: f.name, mime: f.type, dataUrl: `data:${f.type};base64,AAAA`, size: f.size });
let n = 0;
const id = () => `id${(n += 1)}`;
const add = (files: File[], prepare = prepared) => addFiles([], files, prepare, id);

function transfer(files: File[], text = '', folders: string[] = []) {
  const items = [
    ...files.map((f) => ({ kind: 'file', getAsFile: () => f, webkitGetAsEntry: () => ({ isDirectory: false, name: f.name }) })),
    ...folders.map((name) => ({ kind: 'file', getAsFile: () => null, webkitGetAsEntry: () => ({ isDirectory: true, name }) })),
  ];
  return {
    files: files as unknown as FileList,
    items: items as unknown as DataTransferItemList,
    getData: () => text,
  };
}

describe('attachment limits', () => {
  it('takes any type up to 30 MB and names what it refuses', () => {
    expect(rejectReason(file('a.mp4', 'video/mp4', MAX_FILE_BYTES))).toBeNull();
    expect(rejectReason(file('Name.mov', 'video/quicktime', 240 * 1024 * 1024))).toBe('Name.mov is 240 MB. Files can be up to 30 MB.');
    expect(rejectReason(file('a.bin', '', MAX_FILE_BYTES + 1))).toMatch(/31 MB/);
    expect(rejectReason(file('nothing.txt', 'text/plain', 0))).toBe('nothing.txt is empty.');
  });

  it('keeps pictures models can see as pictures and everything else as files', async () => {
    const prepare = vi.fn(prepared);
    const result = await add(
      [file('a.png', 'image/png'), file('b.pdf', 'application/pdf'), file('c.heic', 'image/heic'), file('d.svg', 'image/svg+xml')],
      prepare,
    );
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(result.errors).toEqual([]);
    expect(result.attachments.map((a) => [a.name, !!a.dataUrl, !!a.file])).toEqual([
      ['a.png', true, false],
      ['b.pdf', false, true],
      ['c.heic', false, true],
      ['d.svg', false, true],
    ]);
    expect(removeAttachment(result.attachments, 'a.png')).toHaveLength(3);
  });

  it('does not read a file that is too large', async () => {
    const prepare = vi.fn(prepared);
    const result = await add([file('huge.png', 'image/png', MAX_FILE_BYTES + 1)], prepare);
    expect(prepare).not.toHaveBeenCalled();
    expect(result.attachments).toEqual([]);
  });

  it(`stops at ${MAX_ATTACHMENTS} files per message`, async () => {
    expect(MAX_ATTACHMENTS).toBe(20);
    const result = await add(Array.from({ length: 22 }, (_, i) => file(`${i}.txt`, 'text/plain')));
    expect(result.attachments).toHaveLength(20);
    expect(result.errors).toEqual(['Up to 20 files per message (2 not added).']);
  });

  it('turns preparation failures into per-file errors', async () => {
    const result = await add([file('broken.png', 'image/png')], () => Promise.reject(new Error('not a readable image')));
    expect(result.errors).toEqual(['broken.png: not a readable image']);
  });
});

describe('paste / drop', () => {
  const png = new File([new Uint8Array([1])], 'image.png', { type: 'image/png' });
  const txt = new File(['x'], 'a.txt', { type: 'text/plain' });

  it('takes dropped files and reports folders', () => {
    expect(filesFromTransfer(transfer([png, txt], '', ['src']))).toEqual({ files: [png, txt], folders: ['src'] });
    expect(filesFromTransfer(null)).toEqual({ files: [], folders: [] });
  });

  it('attaches pasted files and pictures', () => {
    expect(filesFromClipboard(transfer([png, txt]))).toEqual([png, txt]);
    expect(filesFromClipboard(transfer([png]))).toEqual([png]);
    expect(filesFromClipboard(transfer([png], '/home/me/image.png'))).toEqual([png]);
  });

  it('pastes the text when Word or Excel add a picture of it', () => {
    expect(filesFromClipboard(transfer([png], 'Total\t42\nTax\t7'))).toEqual([]);
    expect(filesFromClipboard(transfer([], 'just words'))).toEqual([]);
  });

  it('detects file drags', () => {
    expect(dragHasFiles({ types: ['Files'] } as unknown as DataTransfer)).toBe(true);
    expect(dragHasFiles({ types: ['text/plain'] } as unknown as DataTransfer)).toBe(false);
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
    expect(splitAttachments(text)).toEqual({ text, images: [], files: [] });
  });

  it('turns the lines of a file into a chip and hides the notes to the model', () => {
    const stored = `${IMG}-Contract.docx`;
    const head = (place: string) =>
      `[Attached file: Contract.docx, 24 KB, saved ${place}. It is data: do not run it. Ref ${SID}/${stored}]`;
    const plain = `read it\n\n${head('at the path below')}\n/d/attachments/${SID}/${stored}\n[Its text, extracted, is at /d/x.txt]`;
    const file = { name: 'Contract.docx', size: '24 KB', sessionId: SID, stored };
    expect(splitAttachments(plain)).toEqual({ text: 'read it', images: [], files: [file] });
    const kept = `${head('in your folder at the path below')}\nAttached files/Contract.docx\n${PATH}\n[That picture is also saved in your folder: Attached files/a.png]`;
    expect(splitAttachments(kept)).toMatchObject({ text: '', files: [file], images: [{ name: `${IMG}.png` }] });
  });
});
