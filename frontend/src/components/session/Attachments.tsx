import { clsx } from 'clsx';
import { ImageOff, X, ZoomIn } from 'lucide-react';
import { createContext, useContext, useEffect, useState } from 'react';
import { attachmentUrl, type AttachmentFetcher } from '../../lib/attachmentCache';
import { MAX_ATTACHMENTS, type Attachment, type AttachmentRef } from '../../lib/attachments';
import { Spinner } from '../ui/primitives';
import { ZoomLightbox } from './ZoomLightbox';

/** Downloads stored attachments for transcript thumbnails (provided by SessionView). */
export const AttachmentFetcherContext = createContext<AttachmentFetcher | null>(null);

const THUMB = 'h-12 w-12 shrink-0 overflow-hidden rounded-lg border border-border bg-raised';

/** Composer strip: 48px thumbnails with a remove button (hover on desktop, always on touch). */
export function AttachmentStrip({
  attachments,
  preparing,
  preparingCount,
  onRemove,
}: {
  attachments: Attachment[];
  preparing: boolean;
  preparingCount?: number;
  onRemove: (id: string) => void;
}) {
  const slots = preparing
    ? Math.max(1, Math.min(preparingCount ?? 1, Math.max(1, MAX_ATTACHMENTS - attachments.length)))
    : 0;
  if (attachments.length === 0 && slots === 0) return null;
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
      {Array.from({ length: slots }, (_, idx) => (
        <li key={`preparing-${idx}`} className={clsx(THUMB, 'flex items-center justify-center text-muted')} aria-label="Preparing image">
          <Spinner />
        </li>
      ))}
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

/** Full-screen viewer with pinch / wheel zoom (see `ZoomLightbox`). */
export function Lightbox({ url, onClose, alt }: { url: string; onClose: () => void; alt?: string }) {
  return <ZoomLightbox url={url} alt={alt} onClose={onClose} />;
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
      <button
        type="button"
        onClick={() => setOpen(true)}
        aria-label="Open image"
        title="Zoom image"
        className={clsx(
          THUMB,
          'group/sent-img relative h-16 w-16 cursor-zoom-in focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent',
        )}
      >
        <img
          src={url}
          alt=""
          className="h-full w-full object-cover transition-transform duration-150 group-hover/sent-img:scale-105"
          draggable={false}
        />
        <span
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/35 text-white opacity-0 transition-opacity duration-150 group-hover/sent-img:opacity-100 group-focus-visible/sent-img:opacity-100"
        >
          <ZoomIn className="h-4 w-4" />
        </span>
      </button>
      {open && <Lightbox url={url} onClose={() => setOpen(false)} />}
    </>
  );
}
