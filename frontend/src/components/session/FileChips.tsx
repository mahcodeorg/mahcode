import { clsx } from 'clsx';
import { Download, File, FileArchive, FileAudio, FileCode, FileSpreadsheet, FileText, FileVideo, Image, Presentation, RotateCcw, X } from 'lucide-react';
import { useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { formatSize, type Attachment, type SentFileRef } from '../../lib/attachments';
import { saveBlob } from '../../lib/saveBlob';
import type { UploadState, UploadTracker } from '../../lib/uploadTracker';
import { Spinner } from '../ui/primitives';
import { toast } from '../ui/Toast';
import { FileDownloadContext } from './fileDownload';

const ICONS: [RegExp, typeof File][] = [
  [/\.(pdf|docx?|docm|odt|rtf|txt|md|pages)$/i, FileText],
  [/\.(xlsx?|xlsm|ods|csv|tsv|numbers)$/i, FileSpreadsheet],
  [/\.(pptx?|pptm|odp|key)$/i, Presentation],
  [/\.(zip|tar|gz|tgz|bz2|xz|7z|rar)$/i, FileArchive],
  [/\.(mp3|wav|m4a|ogg|flac|aac)$/i, FileAudio],
  [/\.(mp4|mov|webm|mkv|avi|m4v)$/i, FileVideo],
  [/\.(heic|heif|svg|bmp|tiff?|ico|png|jpe?g|gif|webp)(\.bin)?$/i, Image],
  [/\.(rs|ts|tsx|js|jsx|py|go|java|kt|swift|c|h|cpp|hpp|cs|rb|php|sh|sql|html|css|json|ya?ml|toml|xml)$/i, FileCode],
];

export function fileIcon(name: string): typeof File {
  return ICONS.find(([pattern]) => pattern.test(name))?.[1] ?? File;
}

/** Truncated in the middle: the end, with the extension, always shows. */
function FileName({ name }: { name: string }) {
  const tail = name.length > 14 ? name.slice(-9) : '';
  return (
    <span className="flex min-w-0 text-xs font-medium text-fg" title={name} aria-hidden>
      <span className="truncate">{tail ? name.slice(0, -tail.length) : name}</span>
      <span className="shrink-0 whitespace-pre">{tail}</span>
    </span>
  );
}

const CHIP = 'flex h-12 max-w-full items-center gap-2 overflow-hidden rounded-lg border bg-raised pl-2.5 touch:h-14';
const ACTION = 'flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-muted hover:bg-fg/[0.07] hover:text-fg touch:h-11 touch:w-11';

const IDLE: UploadState = { phase: 'ready', progress: 0 };
const noSubscribe = () => () => {};
const idle = () => IDLE;

export function useUpload(tracker: UploadTracker | undefined): UploadState {
  return useSyncExternalStore(tracker?.subscribe ?? noSubscribe, tracker?.snapshot ?? idle, tracker?.snapshot ?? idle);
}

export function ProgressBar({ name, progress }: { name: string; progress: number }) {
  const percent = Math.round(progress * 100);
  return (
    <span
      role="progressbar"
      aria-label={`Uploading ${name}`}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
      className="absolute inset-x-0 bottom-0 h-1 bg-fg/15"
    >
      <span className="block h-full bg-accent transition-[width] duration-200" style={{ width: `${percent}%` }} />
    </span>
  );
}

/** A file waiting in the composer. */
export function FileChip({
  attachment,
  onRemove,
  onRetry,
}: {
  attachment: Attachment;
  onRemove: (id: string) => void;
  onRetry?: () => void;
}) {
  const { phase, progress } = useUpload(attachment.upload);
  const Icon = fileIcon(attachment.name);
  const failed = phase === 'failed';
  const ref = useRef<HTMLLIElement>(null);
  // The strip scrolls: keep the file that is going up, or failed, in sight.
  useEffect(() => {
    if (phase === 'uploading' || phase === 'failed') ref.current?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [phase]);
  return (
    <li ref={ref} className={clsx(CHIP, 'relative w-52 shrink-0 pr-0.5 sm:w-56', failed ? 'border-danger/60' : 'border-border')}>
      <Icon className={clsx('h-4 w-4 shrink-0', failed ? 'text-danger' : 'text-muted')} aria-hidden />
      <span className="min-w-0 flex-1">
        <FileName name={attachment.name} />
        <span className="sr-only">{attachment.name}, </span>
        <span className={clsx('block truncate text-[11px] tabular-nums', failed ? 'text-danger' : 'text-faint')}>
          {failed
            ? 'Upload failed'
            : phase === 'uploading'
              ? `Uploading ${Math.round(progress * 100)}%`
              : formatSize(attachment.size)}
        </span>
      </span>
      {failed && onRetry && (
        <button type="button" onClick={onRetry} aria-label={`Retry ${attachment.name}`} title="Retry" className={ACTION}>
          <RotateCcw className="h-3.5 w-3.5" aria-hidden />
        </button>
      )}
      <button type="button" onClick={() => onRemove(attachment.id)} aria-label={`Remove ${attachment.name}`} title="Remove" className={ACTION}>
        <X className="h-3.5 w-3.5" aria-hidden />
      </button>
      {phase === 'uploading' && <ProgressBar name={attachment.name} progress={progress} />}
    </li>
  );
}

function SentFile({ file }: { file: SentFileRef }) {
  const download = useContext(FileDownloadContext);
  const [busy, setBusy] = useState(false);
  const Icon = fileIcon(file.name);
  const save = () => {
    if (!download || busy) return;
    setBusy(true);
    download(file.sessionId, file.stored)
      .then((blob) => saveBlob(blob, file.name))
      .catch((error: Error) => toast(`Could not download ${file.name}: ${error.message}`, 'error'))
      .finally(() => setBusy(false));
  };
  return (
    <li className="min-w-0 max-w-full">
      <button
        type="button"
        onClick={save}
        disabled={!download}
        aria-label={`Download ${file.name}, ${file.size}`}
        className={clsx(CHIP, 'w-56 border-border pr-2.5 text-left hover:bg-fg/[0.07]')}
      >
        <Icon className="h-4 w-4 shrink-0 text-muted" aria-hidden />
        <span className="min-w-0 flex-1">
          <FileName name={file.name} />
          <span className="block text-[11px] tabular-nums text-faint">{file.size}</span>
        </span>
        {busy ? <Spinner className="h-3.5 w-3.5" /> : <Download className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden />}
      </button>
    </li>
  );
}

/** The files of a sent message; each can be downloaded. */
export function SentFiles({ files }: { files: SentFileRef[] }) {
  return (
    <ul className="flex min-w-0 flex-wrap justify-end gap-1.5" aria-label="Attached files">
      {files.map((file) => (
        <SentFile key={file.stored} file={file} />
      ))}
    </ul>
  );
}
