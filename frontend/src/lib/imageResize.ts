// Browser-side image preparation for attachments: downscale to
// MAX_DIMENSION, re-encode lossy (JPEG / WebP 0.85) unless the image has
// transparency (kept PNG), and stay under MAX_UPLOAD_BYTES.

import { MAX_DIMENSION, MAX_UPLOAD_BYTES, type Attachment } from './attachments';
import { newId } from './id';

const QUALITY = 0.85;

export function readAsDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error('could not be read'));
    reader.readAsDataURL(blob);
  });
}

async function decode(file: Blob): Promise<{ source: CanvasImageSource; width: number; height: number; close: () => void }> {
  if (typeof createImageBitmap === 'function') {
    try {
      const bitmap = await createImageBitmap(file);
      return { source: bitmap, width: bitmap.width, height: bitmap.height, close: () => bitmap.close() };
    } catch {
      /* fall back to <img> (older WebKit) */
    }
  }
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.decoding = 'async';
    img.src = url;
    await img.decode();
    return { source: img, width: img.naturalWidth, height: img.naturalHeight, close: () => URL.revokeObjectURL(url) };
  } catch {
    URL.revokeObjectURL(url);
    throw new Error('not a readable image');
  }
}

/** Target size keeping aspect ratio with the longest side ≤ `max`. */
export function fitWithin(width: number, height: number, max: number): { width: number; height: number } {
  const longest = Math.max(width, height);
  if (longest <= max) return { width, height };
  const scale = max / longest;
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

function hasTransparency(ctx: CanvasRenderingContext2D, width: number, height: number): boolean {
  const data = ctx.getImageData(0, 0, width, height).data;
  for (let i = 3; i < data.length; i += 4) if (data[i]! < 255) return true;
  return false;
}

function toBlob(canvas: HTMLCanvasElement, type: string, quality: number): Promise<Blob | null> {
  return new Promise((resolve) => canvas.toBlob(resolve, type, quality));
}

async function encode(canvas: HTMLCanvasElement, preferred: string, quality: number): Promise<Blob> {
  const blob = await toBlob(canvas, preferred, quality);
  // Engines without a WebP encoder silently return PNG; use JPEG instead.
  if (blob && blob.type === preferred) return blob;
  const jpeg = await toBlob(canvas, 'image/jpeg', quality);
  if (!jpeg) throw new Error('could not be encoded');
  return jpeg;
}

/** Turns a user-picked image file into an upload-ready attachment. */
export async function prepareImage(file: File): Promise<Attachment> {
  const image = await decode(file);
  try {
    const fits = Math.max(image.width, image.height) <= MAX_DIMENSION && file.size <= MAX_UPLOAD_BYTES;
    if (fits) return { id: newId(), name: file.name, mime: file.type, dataUrl: await readAsDataUrl(file), size: file.size };

    let { width, height } = fitWithin(image.width, image.height, MAX_DIMENSION);
    let quality = QUALITY;
    let keepPng: boolean | null = null;
    for (let attempt = 0; attempt < 6; attempt += 1) {
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext('2d');
      if (!ctx) throw new Error('could not be resized');
      ctx.drawImage(image.source, 0, 0, width, height);
      if (keepPng === null) {
        keepPng = file.type !== 'image/jpeg' && hasTransparency(ctx, width, height);
      }
      const type = keepPng ? 'image/png' : file.type === 'image/webp' ? 'image/webp' : 'image/jpeg';
      const blob = await encode(canvas, type, quality);
      if (blob.size <= MAX_UPLOAD_BYTES) {
        return { id: newId(), name: file.name, mime: blob.type, dataUrl: await readAsDataUrl(blob), size: blob.size };
      }
      // Lossless PNG ignores quality; fall back to JPEG instead of repeating slow PNG encodes.
      if (keepPng) {
        keepPng = false;
        continue;
      }
      width = Math.max(1, Math.round(width * 0.75));
      height = Math.max(1, Math.round(height * 0.75));
      quality = Math.max(0.6, quality - 0.1);
    }
    throw new Error('too large even after compression');
  } finally {
    image.close();
  }
}
