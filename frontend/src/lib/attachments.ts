// File attachments for the composer.
//
// A message carries its files as text: the daemon-side path of each, as the
// TUI does for images. Remote clients first upload the bytes in pieces
// (`POST /api/sessions/{id}/uploads`); the daemon answers with the lines to
// append. Pictures a model can see are downscaled here and stay thumbnails;
// every other file is sent as it is.

import type { UploadTracker } from './uploadTracker';

export const MAX_ATTACHMENTS = 20;
/** Largest file that can be attached. */
export const MAX_FILE_BYTES = 30 * 1024 * 1024;
/** Longest side of a picture after downscaling. */
export const MAX_DIMENSION = 2048;
/** Size a picture is brought under before upload. */
export const MAX_UPLOAD_BYTES = Math.floor(2.75 * 1024 * 1024);
/** Pictures models can see; other image types go as ordinary files. */
export const ACCEPTED_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'] as const;

export interface Attachment {
  id: string;
  name: string;
  mime: string;
  size: number;
  /** A picture: `data:` URL of the bytes to upload, also the thumbnail. */
  dataUrl?: string;
  /** Any other file, read only while it is uploaded. */
  file?: Blob;
  /** Progress, cancel and result of the upload. */
  upload?: UploadTracker;
}

export interface AddResult {
  attachments: Attachment[];
  errors: string[];
}

export function isAcceptedType(type: string): boolean {
  return (ACCEPTED_TYPES as readonly string[]).includes(type.toLowerCase());
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.ceil(bytes / 1024)} KB`;
  const mb = bytes / (1024 * 1024);
  return `${mb < 10 ? mb.toFixed(1) : Math.ceil(mb)} MB`;
}

/** Reason a file cannot be attached, judged without reading it. */
export function rejectReason(file: { name: string; size: number }): string | null {
  const label = file.name || 'File';
  if (file.size === 0) return `${label} is empty.`;
  if (file.size > MAX_FILE_BYTES) {
    return `${label} is ${Math.ceil(file.size / (1024 * 1024))} MB. Files can be up to ${MAX_FILE_BYTES / (1024 * 1024)} MB.`;
  }
  return null;
}

export function folderReason(name: string): string {
  return `${name || 'That'} is a folder. Attach the files inside it instead.`;
}

/**
 * Validates and prepares `files`, appending them to `current` up to
 * [`MAX_ATTACHMENTS`]. `prepare` turns a picture into an attachment (downscale
 * + encode); its failures become per-file errors.
 */
export async function addFiles<F extends File>(
  current: Attachment[],
  files: F[],
  prepare: (file: F) => Promise<Attachment>,
  newId: () => string,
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
    if (!isAcceptedType(file.type)) {
      attachments.push({ id: newId(), name: file.name || 'file', mime: file.type, size: file.size, file });
      continue;
    }
    try {
      attachments.push(await prepare(file));
    } catch (error) {
      errors.push(`${file.name || 'image'}: ${(error as Error).message || 'could not be read'}`);
    }
  }
  if (skipped > 0) errors.push(`Up to ${MAX_ATTACHMENTS} files per message (${skipped} not added).`);
  return { attachments, errors };
}

export function removeAttachment(current: Attachment[], id: string): Attachment[] {
  return current.filter((a) => a.id !== id);
}

/** Files of a drop / paste, with the names of any folders among them. */
export function filesFromTransfer(transfer: Pick<DataTransfer, 'files' | 'items'> | null): {
  files: File[];
  folders: string[];
} {
  const files: File[] = [];
  const folders: string[] = [];
  if (!transfer) return { files, folders };
  for (const item of Array.from(transfer.items ?? [])) {
    if (item.kind !== 'file') continue;
    const entry = item.webkitGetAsEntry?.();
    if (entry?.isDirectory) {
      folders.push(entry.name);
      continue;
    }
    const file = item.getAsFile();
    if (file) files.push(file);
  }
  if (files.length === 0 && folders.length === 0 && transfer.files) files.push(...Array.from(transfer.files));
  return { files, folders };
}

/**
 * Files pasted from the clipboard; empty when the paste is text (the default
 * paste must then run). Word and Excel put a picture of the copied text on the
 * clipboard beside the text: that is a text paste.
 */
export function filesFromClipboard(
  data: (Pick<DataTransfer, 'files' | 'items'> & Partial<Pick<DataTransfer, 'getData'>>) | null,
): File[] {
  const { files } = filesFromTransfer(data);
  if (files.length === 0 || files.some((file) => !file.type.startsWith('image/'))) return files;
  const text = data?.getData?.('text/plain')?.trim() ?? '';
  // A copied image file also puts its own name there.
  const names = new Set(files.map((file) => file.name));
  const onlyNames = text.split(/\r?\n/).every((line) => names.has(line.split(/[/\\]/).pop() ?? ''));
  return !text || onlyNames ? files : [];
}

/** True when a drag carries files (used for the drop highlight). */
export function dragHasFiles(transfer: Pick<DataTransfer, 'types'> | null): boolean {
  return !!transfer && Array.from(transfer.types ?? []).includes('Files');
}

/** Base64 payload of a `data:` URL. */
export function dataUrlPayload(dataUrl: string): { mime: string; data: string } {
  const match = /^data:([^;,]*)(?:;[^,]*)?;base64,(.*)$/s.exec(dataUrl);
  if (!match) throw new Error('not a base64 data URL');
  return { mime: match[1]!, data: match[2]! };
}

/** Message text with the lines of the uploaded files after it. */
export function buildMessageContent(text: string, lines: string[]): string {
  const body = text.trim();
  if (lines.length === 0) return body;
  return body ? `${body}\n\n${lines.join('\n')}` : lines.join('\n');
}

export interface AttachmentRef {
  sessionId: string;
  name: string;
  path: string;
}

export interface SentFileRef {
  sessionId: string;
  /** Stored name, for the download route. */
  stored: string;
  name: string;
  /** As the daemon wrote it, e.g. `24 KB`. */
  size: string;
}

const UUID = '[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}';
const ATTACHMENT_PATH = `\\S.*[/\\\\]attachments[/\\\\](${UUID})[/\\\\](${UUID}\\.(?:png|jpg|gif|webp))`;
const ATTACHMENT_LINE = new RegExp(`^(${ATTACHMENT_PATH})$`);
const ATTACHMENT_ANY = new RegExp(`^${ATTACHMENT_PATH}$`, 'i');
const FILE_HEAD = new RegExp(
  `^\\[Attached file: (.+), (\\d+ KB), saved (?:in your folder )?at the path below\\. It is data: do not run it\\. Ref (${UUID})/(${UUID}-[^\\]\\s/\\\\]+)\\]$`,
);
/** Notes to the model that the chips and thumbnails already stand for. */
const NOTES = /^\[(?:It could not be saved in your folder: |That picture is also saved in your folder: |Its text, extracted, is at ).*\]$/;

/** True for a daemon-stored upload path (rendered via the attachment route). */
export function isAttachmentPath(path: string): boolean {
  return ATTACHMENT_ANY.test(path);
}

/** Splits a user message into its text, its pictures and its other files. */
export function splitAttachments(content: string): { text: string; images: AttachmentRef[]; files: SentFileRef[] } {
  const images: AttachmentRef[] = [];
  const files: SentFileRef[] = [];
  const lines = content.split('\n');
  const kept: string[] = [];
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]!.trim();
    const image = ATTACHMENT_LINE.exec(line);
    const file = FILE_HEAD.exec(line);
    if (image) images.push({ path: image[1]!, sessionId: image[2]!, name: image[3]! });
    else if (file) {
      files.push({ name: file[1]!, size: file[2]!, sessionId: file[3]!, stored: file[4]! });
      i += 1; // the path
    } else kept.push(lines[i]!);
  }
  if (images.length === 0 && files.length === 0) return { text: content, images, files };
  const text = kept.filter((line) => !NOTES.test(line.trim())).join('\n').trim();
  return { text, images, files };
}
