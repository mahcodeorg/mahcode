import { afterEach, describe, expect, it, vi } from 'vitest';
import { attachmentUrl, clearAttachmentCache } from '../lib/attachmentCache';
import type { Attachment } from '../lib/attachments';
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

describe('composeWithAttachments', () => {
  it('uploads each image as {data, mime_type} and appends the returned paths in order', async () => {
    const uploadAttachment = vi.fn(async (_sid: string, body: { data: string; mime_type?: string }) => ({
      name: `${body.data}.png`,
      path: `/data/attachments/${SID}/${body.data}.png`,
      mime_type: body.mime_type ?? '',
      size: 3,
    }));
    const content = await composeWithAttachments({ uploadAttachment }, SID, ' caption ', [
      attachment('a', 'image/png', 'AAAA'),
      attachment('b', 'image/jpeg', 'BBBB'),
    ]);
    expect(uploadAttachment.mock.calls).toEqual([
      [SID, { data: 'AAAA', mime_type: 'image/png' }],
      [SID, { data: 'BBBB', mime_type: 'image/jpeg' }],
    ]);
    expect(content).toBe(`caption\n\n/data/attachments/${SID}/AAAA.png\n/data/attachments/${SID}/BBBB.png`);
    // The local preview is reused for the transcript thumbnail (no download).
    const fetcher = vi.fn();
    await expect(attachmentUrl(fetcher, SID, 'AAAA.png')).resolves.toBe('data:image/png;base64,AAAA');
    expect(fetcher).not.toHaveBeenCalled();
  });

  it('sends plain text unchanged and propagates upload failures', async () => {
    const uploadAttachment = vi.fn().mockRejectedValue(new Error('413'));
    await expect(composeWithAttachments({ uploadAttachment }, SID, ' hi ', [])).resolves.toBe('hi');
    await expect(composeWithAttachments({ uploadAttachment }, SID, 'x', [attachment('a', 'image/png', 'AA')])).rejects.toThrow('413');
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
