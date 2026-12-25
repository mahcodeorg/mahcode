import { afterEach, describe, expect, it, vi } from 'vitest';
import { attachmentUrl, clearAttachmentCache } from '../lib/attachmentCache';
import { ApiError } from '../api/errors';
import type { Attachment } from '../lib/attachments';
import { UploadCancelled, UploadTracker } from '../lib/uploadTracker';
import { composeWithAttachments } from './sendAttachments';

const SID = '0f8fad5b-d9cb-469f-a165-70867728950e';
const attachment = (id: string, mime: string, data: string): Attachment => ({
  id,
  name: `${id}.img`,
  mime,
  dataUrl: `data:${mime};base64,${data}`,
  size: 3,
});

afterEach(() => clearAttachmentCache());

const record = (name: string, lines: string[]) => ({ name, path: `/d/${name}`, mime_type: '', size: 1, lines });

/** A daemon taking pieces of 3 bytes. */
function daemon() {
  const got = new Map<string, { name: string; size: number; data: string }>();
  let next = 0;
  const api = {
    startUpload: vi.fn(async (_sid: string, body: { name: string; size: number }) => {
      const id = `u${(next += 1)}`;
      got.set(id, { ...body, data: '' });
      return { upload_id: id, chunk_size: 3 };
    }),
    uploadPiece: vi.fn(async (_sid: string, id: string, body: { offset: number; data: string }) => {
      const upload = got.get(id)!;
      upload.data += atob(body.data);
      const received = upload.data.length;
      return { received, attachment: received === upload.size ? record(upload.name, [`/d/${upload.name}`]) : null };
    }),
    cancelUpload: vi.fn(async (_sid: string, _id: string) => undefined),
    uploadAttachment: vi.fn(async (_sid: string, _body: { data: string }) => record('old.png', [])),
  };
  return { api, got };
}

const textFile = (name: string, content: string): Attachment => ({
  id: name,
  name,
  mime: 'text/plain',
  file: new Blob([content]),
  size: content.length,
  upload: new UploadTracker(),
});

describe('composeWithAttachments', () => {
  it('sends each file in order, in pieces, and appends the lines', async () => {
    const { api, got } = daemon();
    const one = textFile('a.txt', 'abcdefgh');
    const content = await composeWithAttachments(api, SID, ' caption ', [one, attachment('b.png', 'image/png', 'QUJD')]);
    expect(content).toBe('caption\n\n/d/a.txt\n/d/b.png.img');
    expect([...got.values()].map((u) => u.data)).toEqual(['abcdefgh', 'ABC']);
    expect(api.uploadPiece.mock.calls.slice(0, 3).map((c) => c[2].offset)).toEqual([0, 3, 6]);
    expect(one.upload!.snapshot()).toEqual({ phase: 'done', progress: 1 });
  });

  it('keeps what was uploaded for a retry after a failure', async () => {
    const { api } = daemon();
    const files = [textFile('a.txt', 'aa'), textFile('b.txt', 'bb')];
    const real = api.uploadPiece.getMockImplementation()!;
    api.uploadPiece.mockImplementationOnce(real).mockRejectedValueOnce(new ApiError('413 too big', 413));
    await expect(composeWithAttachments(api, SID, 'x', files)).rejects.toThrow('b.txt: too big');
    expect(files[1]!.upload!.snapshot().phase).toBe('failed');
    await expect(composeWithAttachments(api, SID, 'x', files)).resolves.toBe('x\n\n/d/a.txt\n/d/b.txt');
    expect(api.startUpload.mock.calls.map((c) => c[1].name)).toEqual(['a.txt', 'b.txt', 'b.txt']);
  });

  it('repeats a piece the connection dropped', async () => {
    const { api } = daemon();
    api.uploadPiece.mockRejectedValueOnce(new ApiError('Cannot reach server', 0));
    await expect(composeWithAttachments(api, SID, '', [textFile('a.txt', 'aa')])).resolves.toBe('/d/a.txt');
    expect(api.uploadPiece).toHaveBeenCalledTimes(2);
  });

  it('stops and cancels when a chip is removed during the upload', async () => {
    const { api } = daemon();
    const file = textFile('a.txt', 'abcdefgh');
    const real = api.uploadPiece.getMockImplementation()!;
    api.uploadPiece.mockImplementationOnce(async (...args) => {
      file.upload!.cancel();
      return real(...args);
    });
    await expect(composeWithAttachments(api, SID, 'x', [file])).rejects.toBeInstanceOf(UploadCancelled);
    expect(api.uploadPiece).toHaveBeenCalledTimes(1);
    expect(api.cancelUpload).toHaveBeenCalledWith(SID, 'u1');
  });

  it('uses the old image request on a daemon without pieces, and says so for files', async () => {
    const { api } = daemon();
    api.startUpload.mockRejectedValue(new ApiError('404', 404));
    await expect(composeWithAttachments(api, SID, '', [attachment('a', 'image/png', 'AAAA')])).resolves.toBe('/d/old.png');
    await expect(composeWithAttachments(api, SID, '', [textFile('a.txt', 'a')])).rejects.toThrow('Update mahcode');
  });

  it('sends plain text unchanged', async () => {
    await expect(composeWithAttachments(daemon().api, SID, ' hi ', [])).resolves.toBe('hi');
  });
});

describe('attachmentUrl', () => {
  it('downloads once, and retries after a failure', async () => {
    vi.stubGlobal('URL', { ...URL, createObjectURL: () => 'blob:1' });
    const fetcher = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValue(new Blob(['x']));
    await expect(attachmentUrl(fetcher, SID, 'n.png')).rejects.toThrow('offline');
    await expect(attachmentUrl(fetcher, SID, 'n.png')).resolves.toBe('blob:1');
    await expect(attachmentUrl(fetcher, SID, 'n.png')).resolves.toBe('blob:1');
    expect(fetcher).toHaveBeenCalledTimes(2);
    vi.unstubAllGlobals();
  });
});
