import { clsx } from 'clsx';
import { ImageOff, X } from 'lucide-react';
import { createContext, useContext, useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { attachmentUrl, type AttachmentFetcher } from '../../lib/attachmentCache';
import type { Attachment, AttachmentRef } from '../../lib/attachments';
import { Spinner } from '../ui/primitives';

/** Downloads stored attachments for transcript thumbnails (provided by SessionView). */
export const AttachmentFetcherContext = createContext<AttachmentFetcher | null>(null);

const THUMB = 'h-12 w-12 shrink-0 overflow-hidden rounded-lg border border-border bg-raised';

/** Composer strip: 48px thumbnails with a remove button (hover on desktop, always on touch). */
export function AttachmentStrip({
  attachments,
  preparing,
  onRemove,
}: {
  attachments: Attachment[];
  preparing: boolean;
  onRemove: (id: string) => void;
}) {
  if (attachments.length === 0 && !preparing) return null;
  return (
    <ul className="flex flex-wrap gap-2 px-3 pt-3" aria-label="Attached images">
      {attachments.map((a) => (
        <li key={a.id} className="group/thumb relative">
          <img src={a.dataUrl} alt={a.name || 'Attached image'} className={clsx(THUMB, 'object-cover')} draggable={false} />
          <button
            type="button"
            onClick={() => onRemove(a.id)}
            aria-label={`Remove ${a.name || 'image'}`}
            title="Remove"
            className={clsx(
              'absolute -right-1.5 -top-1.5 flex h-5 w-5 items-center justify-center rounded-full border border-border bg-surface text-muted shadow-sm hover:text-fg',
              'can-hover:opacity-0 can-hover:group-hover/thumb:opacity-100 can-hover:focus-visible:opacity-100',
            )}
          >
            <X className="h-3 w-3" />
          </button>
        </li>
      ))}
      {preparing && (
        <li className={clsx(THUMB, 'flex items-center justify-center text-muted')} aria-label="Preparing image">
          <Spinner />
        </li>
      )}
    </ul>
  );
}

function useAttachmentUrl(ref: AttachmentRef): { url: string | null; failed: boolean } {
  const fetcher = useContext(AttachmentFetcherContext);
  const [state, setState] = useState<{ url: string | null; failed: boolean }>({ url: null, failed: false });
  useEffect(() => {
    if (!fetcher) {
      setState({ url: null, failed: true });
      return;
    }
    let live = true;
    attachmentUrl(fetcher, ref.sessionId, ref.name).then(
      (url) => live && setState({ url, failed: false }),
      () => live && setState({ url: null, failed: true }),
    );
    return () => {
      live = false;
    };
  }, [fetcher, ref.sessionId, ref.name]);
  return state;
}

export function Lightbox({ url, onClose }: { url: string; onClose: () => void }) {
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);
  return createPortal(
    <div className="fixed inset-0 z-modal flex items-center justify-center p-4" role="dialog" aria-modal="true" aria-label="Image">
      <button type="button" aria-label="Close image" className="absolute inset-0 cursor-zoom-out bg-black/70" onClick={onClose} />
      <img src={url} alt="" className="relative max-h-full max-w-full rounded-lg object-contain shadow-xl" />
    </div>,
    document.body,
  );
}

/** Transcript thumbnail of a sent image; click opens it larger. */
export function SentImage({ image }: { image: AttachmentRef }) {
  const { url, failed } = useAttachmentUrl(image);
  const [open, setOpen] = useState(false);
  if (!url) {
    return (
      <div
        className={clsx(THUMB, 'flex h-16 w-16 items-center justify-center text-faint')}
        role="img"
        aria-label={failed ? 'Image unavailable' : 'Loading image'}
      >
        {failed ? <ImageOff className="h-4 w-4" /> : <Spinner />}
      </div>
    );
  }
  return (
    <>
      <button type="button" onClick={() => setOpen(true)} aria-label="Open image" className={clsx(THUMB, 'h-16 w-16 cursor-zoom-in')}>
        <img src={url} alt="" className="h-full w-full object-cover" draggable={false} />
      </button>
      {open && <Lightbox url={url} onClose={() => setOpen(false)} />}
    </>
  );
}
