import { useCallback, useEffect, useRef, useState, type ClipboardEvent } from 'react';
import {
  addFiles,
  dragHasFiles,
  filesFromClipboard,
  filesFromTransfer,
  folderReason,
  rejectReason,
  removeAttachment,
  type Attachment,
} from '../../lib/attachments';
import { newId } from '../../lib/id';
import { UploadTracker } from '../../lib/uploadTracker';
import { prepareImage } from '../../lib/imageResize';

const NATIVE_DROP_PENDING_EVENT = 'mahcode:drop-pending';
const NATIVE_DROP_SETTLED_EVENT = 'mahcode:drop-settled';
/** The Linux app reports what it did not pass on: folders and oversize files. */
const NATIVE_DROP_REJECTED_EVENT = 'mahcode:drop-rejected';
const NATIVE_DROP_TIMEOUT_MS = 30_000;

interface NativeDropRejectedDetail {
  files?: { name: string; size: number; folder: boolean }[];
}

interface NativeDropPendingDetail {
  id?: number;
  count?: number;
}

interface NativeDropSettledDetail {
  id?: number;
}

/** Yield a task so React can paint the spinner before heavy image preparation runs. */
const yieldForPaint = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

/**
 * Composer attachment state: picker / paste / window-wide drop, preparation
 * (pictures are downscaled) and inline errors. `enabled=false` ignores drops
 * and pastes.
 */
export function useComposerAttachments(enabled: boolean, prepare: (file: File) => Promise<Attachment> = prepareImage) {
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [errors, setErrors] = useState<string[]>([]);
  const [preparingCount, setPreparingCount] = useState(0);
  const [nativePendingCount, setNativePendingCount] = useState(0);
  const [dragging, setDragging] = useState(false);
  const latest = useRef<Attachment[]>(attachments);
  latest.current = attachments;
  const queue = useRef<Promise<void>>(Promise.resolve());

  const add = useCallback(
    (files: File[], notes: string[] = []) => {
      if (files.length === 0) {
        if (notes.length > 0) setErrors(notes);
        return;
      }
      const batchCount = files.length;
      setPreparingCount((n) => n + batchCount);
      // Serialized so concurrent drops respect the per-message limit.
      queue.current = queue.current.then(async () => {
        try {
          await yieldForPaint();
          const before = new Set(latest.current.map((a) => a.id));
          const result = await addFiles(latest.current, files, prepare, newId);
          // Removals made while a picture was being prepared stay made.
          const kept = new Set(latest.current.map((a) => a.id));
          const next = result.attachments
            .filter((a) => kept.has(a.id) || !before.has(a.id))
            .map((a) => (a.upload ? a : { ...a, upload: new UploadTracker() }));
          latest.current = next;
          setAttachments(next);
          setErrors([...notes, ...result.errors]);
        } finally {
          setPreparingCount((n) => Math.max(0, n - batchCount));
        }
      });
    },
    [prepare],
  );

  const remove = useCallback((id: string) => {
    latest.current.find((a) => a.id === id)?.upload?.cancel();
    latest.current = removeAttachment(latest.current, id);
    setAttachments(latest.current);
    setErrors([]);
  }, []);

  /** Forget everything, or only what was just sent. Uploads are not cancelled. */
  const clear = useCallback((sent?: Attachment[]) => {
    const gone = sent && new Set(sent.map((a) => a.id));
    latest.current = gone ? latest.current.filter((a) => !gone.has(a.id)) : [];
    setAttachments(latest.current);
    setErrors([]);
  }, []);

  const onPaste = useCallback(
    (event: ClipboardEvent<HTMLTextAreaElement>) => {
      if (!enabled) return;
      const files = filesFromClipboard(event.clipboardData);
      if (files.length === 0) return;
      event.preventDefault();
      add(files);
    },
    [add, enabled],
  );

  // Files dropped anywhere on the session view land in the composer.
  useEffect(() => {
    if (!enabled) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const nativePending = new Map<number, { count: number; timeout: ReturnType<typeof setTimeout> }>();
    const syncNativePending = () => {
      let total = 0;
      for (const entry of nativePending.values()) total += entry.count;
      setNativePendingCount(total);
    };
    const settleNative = (id: number) => {
      const entry = nativePending.get(id);
      if (!entry) return;
      clearTimeout(entry.timeout);
      nativePending.delete(id);
      syncNativePending();
    };
    const onNativePending = (event: Event) => {
      const detail = (event as CustomEvent<NativeDropPendingDetail>).detail;
      const id = typeof detail?.id === 'number' ? detail.id : Date.now();
      const count = typeof detail?.count === 'number' && detail.count > 0 ? Math.floor(detail.count) : 1;
      clearTimeout(timer);
      setDragging(false);
      const existing = nativePending.get(id);
      if (existing) clearTimeout(existing.timeout);
      const timeout = setTimeout(() => settleNative(id), NATIVE_DROP_TIMEOUT_MS);
      nativePending.set(id, { count, timeout });
      syncNativePending();
    };
    const onNativeSettled = (event: Event) => {
      const detail = (event as CustomEvent<NativeDropSettledDetail>).detail;
      if (typeof detail?.id === 'number') {
        settleNative(detail.id);
      } else {
        for (const entry of nativePending.values()) clearTimeout(entry.timeout);
        nativePending.clear();
        setNativePendingCount(0);
      }
    };
    const onDragOver = (event: DragEvent) => {
      if (!dragHasFiles(event.dataTransfer)) return;
      event.preventDefault();
      if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy';
      setDragging(true);
      clearTimeout(timer);
      timer = setTimeout(() => setDragging(false), 200);
    };
    const onDrop = (event: DragEvent) => {
      clearTimeout(timer);
      setDragging(false);
      if (!dragHasFiles(event.dataTransfer)) return;
      event.preventDefault();
      const { files, folders } = filesFromTransfer(event.dataTransfer);
      add(files, folders.map(folderReason));
    };
    const onNativeRejected = (event: Event) => {
      const rejected = (event as CustomEvent<NativeDropRejectedDetail>).detail?.files ?? [];
      const reasons = rejected.map((file) =>
        file.folder ? folderReason(file.name) : (rejectReason(file) ?? `${file.name} was not added: drop fewer files at once.`),
      );
      if (reasons.length > 0) setErrors(reasons);
    };
    window.addEventListener(NATIVE_DROP_PENDING_EVENT, onNativePending);
    window.addEventListener(NATIVE_DROP_SETTLED_EVENT, onNativeSettled);
    window.addEventListener('dragover', onDragOver);
    window.addEventListener('drop', onDrop);
    window.addEventListener(NATIVE_DROP_REJECTED_EVENT, onNativeRejected);
    return () => {
      clearTimeout(timer);
      for (const entry of nativePending.values()) clearTimeout(entry.timeout);
      nativePending.clear();
      setNativePendingCount(0);
      window.removeEventListener(NATIVE_DROP_PENDING_EVENT, onNativePending);
      window.removeEventListener(NATIVE_DROP_SETTLED_EVENT, onNativeSettled);
      window.removeEventListener('dragover', onDragOver);
      window.removeEventListener('drop', onDrop);
      window.removeEventListener(NATIVE_DROP_REJECTED_EVENT, onNativeRejected);
    };
  }, [add, enabled]);

  const totalPreparing = preparingCount + nativePendingCount;

  return {
    attachments,
    errors,
    preparing: totalPreparing > 0,
    preparingCount: totalPreparing,
    dragging,
    add,
    remove,
    clear,
    onPaste,
    dismissErrors: () => setErrors([]),
  };
}
