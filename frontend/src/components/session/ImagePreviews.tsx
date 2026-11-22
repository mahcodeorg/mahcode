import { createContext, useContext, useEffect, useState } from 'react';
import { peekSessionImageUrl, sessionImageUrl, type SessionImageFetcher } from '../../lib/attachmentCache';
import { Spinner } from '../ui/primitives';
import { Lightbox } from './Attachments';

/** Downloads image files a session referenced (provided by SessionView). */
export const SessionImageFetcherContext = createContext<SessionImageFetcher | null>(null);
/** Id of the session whose transcript is rendering (parent or subagent child). */
export const TranscriptSessionContext = createContext<string | null>(null);

type ImageState = { url: string | null; failed: boolean };

function useSessionImageUrl(sessionId: string, path: string): ImageState {
  const fetcher = useContext(SessionImageFetcherContext);
  const initial = (): ImageState => {
    const known = peekSessionImageUrl(sessionId, path);
    if (known === undefined) return { url: null, failed: !fetcher };
    return { url: known, failed: known === null };
  };
  const [state, setState] = useState<ImageState>(initial);
  useEffect(() => {
    const known = peekSessionImageUrl(sessionId, path);
    if (known !== undefined || !fetcher) {
      setState({ url: known ?? null, failed: !known });
      return;
    }
    let live = true;
    setState({ url: null, failed: false });
    sessionImageUrl(fetcher, sessionId, path).then(
      (url) => live && setState({ url, failed: false }),
      () => live && setState({ url: null, failed: true }),
    );
    return () => {
      live = false;
    };
  }, [fetcher, sessionId, path]);
  return state;
}

type SessionImageProps = { sessionId: string; path: string; alt?: string; className?: string };

/**
 * Inline (phrasing-content safe: span/button only) thumbnail of a local image
 * served by the daemon. Spinner while loading; on permanent failure renders
 * the alt text (if any) as muted text so surrounding prose still reads.
 */
export function SessionImage({ sessionId, path, alt, className }: SessionImageProps) {
  const { url, failed } = useSessionImageUrl(sessionId, path);
  const [open, setOpen] = useState(false);
  const caption = alt?.trim() ?? '';
  if (failed) return caption ? <span className="text-sm text-muted">{caption}</span> : null;
  if (!url) {
    return (
      <span
        className="inline-flex h-16 w-16 items-center justify-center rounded-lg border border-border bg-raised align-middle text-faint"
        role="img"
        aria-label="Loading image"
      >
        <Spinner />
      </span>
    );
  }
  const name = path.split(/[/\\]/).pop() ?? path;
  return (
    <span className={className ?? 'inline-flex max-w-full flex-col items-start gap-1 align-top'}>
      <button
        type="button"
        onClick={() => setOpen(true)}
        aria-label={`Open image ${caption || name}`}
        title={path}
        className="block max-w-full cursor-zoom-in overflow-hidden rounded-lg border border-border bg-raised"
      >
        <img src={url} alt={caption || name} className="max-h-64 max-w-full object-contain" draggable={false} />
      </button>
      {caption && <span className="text-xs text-muted">{caption}</span>}
      {open && <Lightbox url={url} onClose={() => setOpen(false)} />}
    </span>
  );
}

/** Thumbnail for the single image an image-producing tool reported. */
export function ToolImagePreview({ path, className }: { path: string; className?: string }) {
  const sessionId = useContext(TranscriptSessionContext);
  if (!sessionId || peekSessionImageUrl(sessionId, path) === null) return null;
  return (
    <div className={className} aria-label="Images">
      <SessionImage sessionId={sessionId} path={path} />
    </div>
  );
}
