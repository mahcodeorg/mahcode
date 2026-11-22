import { createContext, useContext, useEffect, useMemo, useState } from 'react';
import { peekSessionImageUrl, sessionImageUrl, type SessionImageFetcher } from '../../lib/attachmentCache';
import { findImagePaths } from '../../lib/imagePaths';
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

function PreviewImage({ sessionId, path }: { sessionId: string; path: string }) {
  const { url, failed } = useSessionImageUrl(sessionId, path);
  const [open, setOpen] = useState(false);
  // Not an image the server will serve: render nothing rather than a broken icon.
  if (failed) return null;
  if (!url) {
    return (
      <li className="flex h-16 w-16 items-center justify-center rounded-lg border border-border bg-raised text-faint" aria-label="Loading image">
        <Spinner />
      </li>
    );
  }
  const name = path.split(/[/\\]/).pop() ?? path;
  return (
    <li>
      <button
        type="button"
        onClick={() => setOpen(true)}
        aria-label={`Open image ${name}`}
        title={path}
        className="block cursor-zoom-in overflow-hidden rounded-lg border border-border bg-raised"
      >
        <img src={url} alt={name} className="max-h-48 max-w-full object-contain" draggable={false} />
      </button>
      {open && <Lightbox url={url} onClose={() => setOpen(false)} />}
    </li>
  );
}

/** Thumbnails for absolute image paths mentioned in `text` (tool output, replies). */
export function ImagePreviews({ text, className }: { text: string; className?: string }) {
  const sessionId = useContext(TranscriptSessionContext);
  const paths = useMemo(() => findImagePaths(text), [text]);
  if (!sessionId) return null;
  // Known failures (404) drop out entirely so no empty row keeps its margins.
  const live = paths.filter((path) => peekSessionImageUrl(sessionId, path) !== null);
  if (live.length === 0) return null;
  return (
    <ul className={className ?? 'mt-2 flex flex-wrap gap-2'} aria-label="Images">
      {live.map((path) => (
        <PreviewImage key={path} sessionId={sessionId} path={path} />
      ))}
    </ul>
  );
}
