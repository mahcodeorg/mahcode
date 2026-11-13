import { useCallback, useEffect, useRef, useState, type ClipboardEvent } from 'react';
import { addFiles, dragHasFiles, filesFromTransfer, imageFilesFromClipboard, removeAttachment, type Attachment } from '../../lib/attachments';
import { prepareImage } from '../../lib/imageResize';

/**
 * Composer attachment state: picker / paste / window-wide drop, preparation
 * (downscale) and inline errors. `enabled=false` ignores drops and pastes.
 */
export function useComposerAttachments(enabled: boolean, prepare: (file: File) => Promise<Attachment> = prepareImage) {
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [errors, setErrors] = useState<string[]>([]);
  const [preparing, setPreparing] = useState(0);
  const [dragging, setDragging] = useState(false);
  const latest = useRef<Attachment[]>(attachments);
  latest.current = attachments;
  const queue = useRef<Promise<void>>(Promise.resolve());

  const add = useCallback(
    (files: File[]) => {
      if (files.length === 0) return;
      setPreparing((n) => n + 1);
      // Serialized so concurrent drops respect the per-message limit.
      queue.current = queue.current.then(async () => {
        const result = await addFiles(latest.current, files, prepare);
        latest.current = result.attachments;
        setAttachments(result.attachments);
        setErrors(result.errors);
        setPreparing((n) => n - 1);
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
    window.addEventListener('dragover', onDragOver);
    window.addEventListener('drop', onDrop);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('dragover', onDragOver);
      window.removeEventListener('drop', onDrop);
    };
  }, [add, enabled]);

  return {
    attachments,
    errors,
    preparing: preparing > 0,
    dragging,
    add,
    remove,
    clear,
    onPaste,
    dismissErrors: () => setErrors([]),
  };
}
