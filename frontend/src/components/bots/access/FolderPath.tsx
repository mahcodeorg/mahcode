// A folder path that stays readable in a narrow column: the folder's name
// first, then where it is, wrapping at the slashes (inside a name only when the
// name alone is too long). The full path is never cut.
import { Fragment } from 'react';

export function folderName(path: string): { name: string; parent: string } {
  const at = path.replace(/\/+$/, '').lastIndexOf('/');
  return at < 0 ? { name: path, parent: '' } : { name: path.slice(at + 1) || '/', parent: path.slice(0, at) || '/' };
}

export function FolderPath({ path }: { path: string }) {
  const { name, parent } = folderName(path);
  const full = parent === '/' || !parent ? `/${name}` : `${parent}/${name}`;
  return (
    <span className="block min-w-0" title={path}>
      <span className="block text-[13px] font-semibold leading-snug text-fg [overflow-wrap:anywhere]">{name}</span>
      <span className="block font-mono text-[11px] leading-snug text-muted [overflow-wrap:anywhere]">
        <span className="sr-only">Full path: </span>
        {full.split('/').map((part, index) => (
          <Fragment key={index}>
            {index > 0 && (
              <>
                /<wbr />
              </>
            )}
            {part}
          </Fragment>
        ))}
      </span>
    </span>
  );
}
