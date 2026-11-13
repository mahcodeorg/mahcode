import type { AttachmentRecord, UploadAttachmentRequest } from '../api/types';
import { buildMessageContent, dataUrlPayload, type Attachment } from '../lib/attachments';
import { seedAttachmentUrl } from '../lib/attachmentCache';

export interface AttachmentUploader {
  uploadAttachment(sessionId: string, body: UploadAttachmentRequest): Promise<AttachmentRecord>;
}

/**
 * Uploads every attachment (in order) and returns the message content with
 * their daemon paths appended — the TUI's wire format for images.
 */
export async function composeWithAttachments(
  api: AttachmentUploader,
  sessionId: string,
  text: string,
  attachments: Attachment[],
): Promise<string> {
  if (attachments.length === 0) return text.trim();
  const records = await Promise.all(
    attachments.map(async (attachment) => {
      const { mime, data } = dataUrlPayload(attachment.dataUrl);
      const record = await api.uploadAttachment(sessionId, { data, mime_type: mime });
      seedAttachmentUrl(sessionId, record.name, attachment.dataUrl);
      return record;
    }),
  );
  return buildMessageContent(text, records.map((r) => r.path));
}
