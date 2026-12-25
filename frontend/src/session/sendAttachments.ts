import { ApiError } from '../api/errors';
import type { AttachmentRecord, UploadAttachmentRequest, UploadPieceResponse, UploadStartResponse } from '../api/types';
import { buildMessageContent, dataUrlPayload, type Attachment } from '../lib/attachments';
import { seedAttachmentUrl } from '../lib/attachmentCache';
import { UploadCancelled, UploadTracker } from '../lib/uploadTracker';

export interface AttachmentUploader {
  startUpload(sessionId: string, body: { name: string; size: number }): Promise<UploadStartResponse>;
  uploadPiece(sessionId: string, uploadId: string, body: { offset: number; data: string }): Promise<UploadPieceResponse>;
  cancelUpload(sessionId: string, uploadId: string): Promise<void>;
  /** The single-request image upload of daemons that predate pieces. */
  uploadAttachment(sessionId: string, body: UploadAttachmentRequest): Promise<AttachmentRecord>;
}

/** Tries per piece when the connection drops. */
const ATTEMPTS = 3;

function blobOf(attachment: Attachment): Blob {
  if (attachment.file) return attachment.file;
  const { mime, data } = dataUrlPayload(attachment.dataUrl ?? '');
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return new Blob([bytes], { type: mime });
}

async function base64Of(blob: Blob): Promise<string> {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let binary = '';
  // In runs: one call per byte is slow, one for all overflows the stack.
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

/** A piece is safe to repeat, so a dropped connection or a server hiccup retries it. */
async function withRetry<T>(run: () => Promise<T>, signal: AbortSignal): Promise<T> {
  for (let attempt = 1; ; attempt += 1) {
    try {
      return await run();
    } catch (error) {
      const passing = error instanceof ApiError && (error.status === 0 || error.status >= 502);
      if (!passing || attempt >= ATTEMPTS || signal.aborted) throw error;
      await new Promise((resolve) => setTimeout(resolve, 500 * attempt));
    }
  }
}

async function uploadOne(
  api: AttachmentUploader,
  sessionId: string,
  attachment: Attachment,
  tracker: UploadTracker,
): Promise<string[]> {
  if (tracker.stored?.sessionId === sessionId) return tracker.stored.lines;
  const signal = tracker.signal;
  const check = () => {
    if (signal.aborted) throw new UploadCancelled();
  };
  check();
  tracker.set('uploading', 0);
  const blob = blobOf(attachment);
  let started: UploadStartResponse;
  try {
    started = await api.startUpload(sessionId, { name: attachment.name, size: blob.size });
  } catch (error) {
    if (!(error instanceof ApiError && (error.status === 404 || error.status === 405))) throw error;
    if (!attachment.dataUrl) throw new Error('Update mahcode on your computer to attach files.');
    const { mime, data } = dataUrlPayload(attachment.dataUrl);
    const record = await api.uploadAttachment(sessionId, { data, mime_type: mime });
    return finish(sessionId, attachment, tracker, record);
  }
  const id = started.upload_id;
  // Also removes what was stored, when a finished chip is removed before sending.
  signal.addEventListener('abort', () => void api.cancelUpload(sessionId, id).catch(() => undefined), { once: true });
  let offset = 0;
  for (;;) {
    check();
    const data = await base64Of(blob.slice(offset, offset + started.chunk_size));
    const answer = await withRetry(() => api.uploadPiece(sessionId, id, { offset, data }), signal);
    check();
    if (answer.attachment) return finish(sessionId, attachment, tracker, answer.attachment);
    if (answer.received <= offset) throw new Error('the upload stalled');
    offset = answer.received;
    tracker.set('uploading', offset / blob.size);
  }
}

function finish(
  sessionId: string,
  attachment: Attachment,
  tracker: UploadTracker,
  record: AttachmentRecord,
): string[] {
  const lines = record.lines?.length ? record.lines : [record.path];
  tracker.stored = { sessionId, name: record.name, lines };
  tracker.set('done', 1);
  if (attachment.dataUrl) seedAttachmentUrl(sessionId, record.name, attachment.dataUrl);
  return lines;
}

/**
 * Uploads every attachment (one after another) and returns the message content
 * with their lines appended. Files already uploaded are not sent again.
 */
export async function composeWithAttachments(
  api: AttachmentUploader,
  sessionId: string,
  text: string,
  attachments: Attachment[],
): Promise<string> {
  if (attachments.length === 0) return text.trim();
  const lines: string[] = [];
  for (const attachment of attachments) {
    const tracker = attachment.upload ?? new UploadTracker();
    try {
      lines.push(...(await uploadOne(api, sessionId, attachment, tracker)));
    } catch (error) {
      if (tracker.signal.aborted) throw new UploadCancelled();
      tracker.set('failed');
      const message = (error as Error).message.replace(/^\d{3} /, '');
      throw new Error(message.includes(attachment.name) ? message : `${attachment.name}: ${message}`);
    }
  }
  // One removed while a later one was going up: the person no longer means to send this.
  if (attachments.some((a) => a.upload?.signal.aborted)) throw new UploadCancelled();
  return buildMessageContent(text, lines);
}
