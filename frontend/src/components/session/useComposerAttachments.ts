import { useCallback, useEffect, useRef, useState, type ClipboardEvent } from 'react';
import { addFiles, dragHasFiles, filesFromTransfer, imageFilesFromClipboard, removeAttachment, type Attachment } from '../../lib/attachments';
import { prepareImage } from '../../lib/imageResize';

const NATIVE_DROP_PENDING_EVENT = 'mahcode:drop-pending';
const NATIVE_DROP_SETTLED_EVENT = 'mahcode:drop-settled';
const NATIVE_DROP_TIMEOUT_MS = 30_000;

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
 * (downscale) and inline errors. `enabled=false` ignores drops and pastes.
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
    (files: File[]) => {
      if (files.length === 0) return;
      const batchCount = files.length;
      setPreparingCount((n) => n + batchCount);
      // Serialized so concurrent drops respect the per-message limit.
      queue.current = queue.current.then(async () => {
        try {
          await yieldForPaint();
          const result = await addFiles(latest.current, files, prepare);
          latest.current = result.attachments;
          setAttachments(result.attachments);
          setErrors(result.errors);
        } finally {
          setPreparingCount((n) => Math.max(0, n - batchCount));
        }
      });
    },
    [prepare],
  );

  const remove = useCallback((id: string) => {
    setAttachments((current) => removeAttachment(current, id));
    setErrors([]);
  }, []);

  const clear = useCallback(() => {
    latest.current = [];
    setAttachments([]);
    setErrors([]);
  }, []);

  const onPaste = useCallback(
    (event: ClipboardEvent<HTMLTextAreaElement>) => {
      if (!enabled) return;
      const files = imageFilesFromClipboard(event.clipboardData);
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
      add(filesFromTransfer(event.dataTransfer));
    };
    window.addEventListener(NATIVE_DROP_PENDING_EVENT, onNativePending);
    window.addEventListener(NATIVE_DROP_SETTLED_EVENT, onNativeSettled);
    window.addEventListener('dragover', onDragOver);
    window.addEventListener('drop', onDrop);
    return () => {
      clearTimeout(timer);
      for (const entry of nativePending.values()) clearTimeout(entry.timeout);
      nativePending.clear();
      setNativePendingCount(0);
      window.removeEventListener(NATIVE_DROP_PENDING_EVENT, onNativePending);
      window.removeEventListener(NATIVE_DROP_SETTLED_EVENT, onNativeSettled);
      window.removeEventListener('dragover', onDragOver);
      window.removeEventListener('drop', onDrop);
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
