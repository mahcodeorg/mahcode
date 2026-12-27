// A list of the folders on the computer running mahcode, to pick one from.

import { ArrowUp, Folder, FolderGit2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { listFolders, type FolderListing } from '../../api/onboarding';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { Button, Spinner } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

export function FolderBrowser({
  client,
  start,
  onPick,
  onClose,
}: {
  client: WorkspaceHttpClient;
  start: string;
  onPick: (path: string) => void;
  onClose: () => void;
}) {
  const [path, setPath] = useState<string | undefined>(start || undefined);
  const [listing, setListing] = useState<FolderListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fellBackRef = useRef(false);

  useEffect(() => {
    let alive = true;
    setError(null);
    listFolders(client, path)
      .then((next) => alive && setListing(next))
      .catch((e: Error) => {
        if (!alive) return;
        // A half-typed path opens at the home folder once instead of failing.
        if (path && !fellBackRef.current) {
          fellBackRef.current = true;
          setPath(undefined);
        } else {
          setError(e.message.replace(/^\d+ (bad request: )?/, ''));
        }
      });
    return () => {
      alive = false;
    };
  }, [client, path]);

  return (
    <Sheet
      title="Choose a folder"
      onClose={onClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" disabled={!listing?.path} onClick={() => listing?.path && onPick(listing.path)}>
            Use this folder
          </Button>
        </div>
      }
    >
      {!listing && !error && <Spinner className="mx-auto h-5 w-5" />}
      {listing && (
        <>
          <p className="mb-2 break-all font-mono text-xs text-muted" aria-live="polite">
            {listing.path}
          </p>
          <ul className="space-y-0.5">
            {listing.parent !== null && (
              <li>
                <button type="button" onClick={() => setPath(listing.parent!)} className="flex min-h-[40px] w-full items-center gap-2 rounded-lg px-2 text-left text-sm text-muted hover:bg-raised">
                  <ArrowUp className="h-4 w-4" aria-hidden /> Up one folder
                </button>
              </li>
            )}
            {listing.folders.map((folder) => (
              <li key={folder.path}>
                <button type="button" onClick={() => setPath(folder.path)} className="flex min-h-[40px] w-full items-center gap-2 rounded-lg px-2 text-left text-sm hover:bg-raised">
                  {folder.git ? <FolderGit2 className="h-4 w-4 shrink-0 text-accent" aria-hidden /> : <Folder className="h-4 w-4 shrink-0 text-muted" aria-hidden />}
                  <span className="truncate">{folder.name}</span>
                  {folder.git && <span className="sr-only">(git repository)</span>}
                </button>
              </li>
            ))}
          </ul>
          {listing.truncated && <p className="mt-2 text-xs text-muted">Only the first 500 folders are shown. Type the path instead.</p>}
        </>
      )}
      {error && <p role="alert" className="mt-2 text-sm text-danger">{error}</p>}
    </Sheet>
  );
}
