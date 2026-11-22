// Image attachments for the composer.
//
// Wire format (same as the TUI): an image reaches the model as the absolute
// path of an image file on the daemon host inside the user message text. The
// TUI gets that path by pasting / dropping a file path into the terminal; the
// OpenAI-compatible provider inlines every existing image path of the latest
// user turn as a base64 `image_url` part. Remote clients first upload the
// bytes (`POST /api/sessions/{id}/attachments`), then append the returned
// paths to the message, one per line.

export const MAX_ATTACHMENTS = 8;
/** Largest file accepted from the user before client-side downscaling. */
export const MAX_SOURCE_BYTES = 10 * 1024 * 1024;
/** Longest side after downscaling. */
export const MAX_DIMENSION = 2048;
/**
 * Upload budget per image: base64 of this stays under the relay's 4 MiB
 * request-body cap (crates/mahcode-server/src/relay_client/proxy_http.rs).
 */
export const MAX_UPLOAD_BYTES = Math.floor(2.75 * 1024 * 1024);
export const ACCEPTED_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'] as const;

export interface Attachment {
  id: string;
  name: string;
  mime: string;
  /** `data:` URL of the bytes to upload; also the thumbnail source. */
  dataUrl: string;
  size: number;
}

export interface AddResult {
  attachments: Attachment[];
  errors: string[];
}

export function isAcceptedType(type: string): boolean {
  return (ACCEPTED_TYPES as readonly string[]).includes(type.toLowerCase());
}

/** Reason a file cannot be attached, or null when it is fine to prepare. */
export function rejectReason(file: { name: string; type: string; size: number }): string | null {
  const label = file.name || 'image';
  if (!isAcceptedType(file.type)) return `${label}: unsupported file type (PNG, JPEG, GIF or WebP only)`;
  if (file.size > MAX_SOURCE_BYTES) return `${label}: larger than ${MAX_SOURCE_BYTES / (1024 * 1024)} MB`;
  return null;
}

/**
 * Validates and prepares `files`, appending them to `current` up to
 * [`MAX_ATTACHMENTS`]. `prepare` turns a file into an attachment (downscale +
 * encode); its failures become per-file errors.
 */
export async function addFiles<F extends { name: string; type: string; size: number }>(
  current: Attachment[],
  files: F[],
  prepare: (file: F) => Promise<Attachment>,
): Promise<AddResult> {
  const attachments = [...current];
  const errors: string[] = [];
  let skipped = 0;
  for (const file of files) {
    const reason = rejectReason(file);
    if (reason) {
      errors.push(reason);
      continue;
    }
    if (attachments.length >= MAX_ATTACHMENTS) {
      skipped += 1;
      continue;
    }
    try {
      attachments.push(await prepare(file));
    } catch (error) {
      errors.push(`${file.name || 'image'}: ${(error as Error).message || 'could not be read'}`);
    }
  }
  if (skipped > 0) errors.push(`Up to ${MAX_ATTACHMENTS} images per message (${skipped} not added)`);
  return { attachments, errors };
}

export function removeAttachment(current: Attachment[], id: string): Attachment[] {
  return current.filter((a) => a.id !== id);
}

/** Image files from a drop / paste `DataTransfer` (non-images are reported by `addFiles`). */
export function filesFromTransfer(transfer: Pick<DataTransfer, 'files' | 'items'> | null): File[] {
  if (!transfer) return [];
  const files: File[] = [];
  if (transfer.items && transfer.items.length > 0) {
    for (const item of Array.from(transfer.items)) {
      if (item.kind !== 'file') continue;
      const file = item.getAsFile();
      if (file) files.push(file);
    }
    if (files.length > 0) return files;
  }
  return transfer.files ? Array.from(transfer.files) : [];
}

/**
 * Image files pasted from the clipboard; empty when the paste is plain text
 * (the default paste must then run).
 */
export function imageFilesFromClipboard(data: Pick<DataTransfer, 'files' | 'items'> | null): File[] {
  return filesFromTransfer(data).filter((file) => file.type.startsWith('image/'));
}

/** True when a drag carries files (used for the drop highlight). */
export function dragHasFiles(transfer: Pick<DataTransfer, 'types'> | null): boolean {
  return !!transfer && Array.from(transfer.types ?? []).includes('Files');
}

/** Base64 payload of a `data:` URL. */
export function dataUrlPayload(dataUrl: string): { mime: string; data: string } {
  const match = /^data:([^;,]+)(?:;[^,]*)?;base64,(.*)$/s.exec(dataUrl);
  if (!match) throw new Error('not a base64 data URL');
  return { mime: match[1]!, data: match[2]! };
}

/** Message text carrying uploaded image paths (TUI wire format: paths in the text). */
export function buildMessageContent(text: string, paths: string[]): string {
  const body = text.trim();
  if (paths.length === 0) return body;
  return body ? `${body}\n\n${paths.join('\n')}` : paths.join('\n');
}

export interface AttachmentRef {
  sessionId: string;
  name: string;
  path: string;
}

const UUID = '[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}';
const ATTACHMENT_PATH = `\\S.*[/\\\\]attachments[/\\\\](${UUID})[/\\\\](${UUID}\\.(?:png|jpg|gif|webp))`;
const ATTACHMENT_LINE = new RegExp(`^(${ATTACHMENT_PATH})$`);
const ATTACHMENT_ANY = new RegExp(`^${ATTACHMENT_PATH}$`, 'i');

/** True for a daemon-stored upload path (rendered via the attachment route). */
export function isAttachmentPath(path: string): boolean {
  return ATTACHMENT_ANY.test(path);
}


/**
 * Splits a user message into display text and uploaded-attachment references
 * (lines that are exactly a daemon attachment path).
 */
export function splitAttachments(content: string): { text: string; images: AttachmentRef[] } {
  const images: AttachmentRef[] = [];
  const kept: string[] = [];
  for (const line of content.split('\n')) {
    const match = ATTACHMENT_LINE.exec(line.trim());
    if (match) images.push({ path: match[1]!, sessionId: match[2]!, name: match[3]! });
    else kept.push(line);
  }
  if (images.length === 0) return { text: content, images };
  return { text: kept.join('\n').trim(), images };
}
