// TypeScript contract for §4.6 Files for `@` mentions.
// Pure types, constants, and route path builders (no fetch code).

export type FileMatchKind = 'file' | 'dir';

/** `GET /api/workspaces/{id}/files` element. */
export interface FileMatch {
  path: string;
  kind: FileMatchKind;
}

/** Query params for `GET /api/workspaces/{id}/files`. */
export interface FileSearchQuery {
  q?: string;
  /** Result count limit (default 50, max 200). */
  limit?: number;
}

export const FILE_SEARCH_DEFAULT_LIMIT = 50;
export const FILE_SEARCH_MAX_LIMIT = 200;

export const filesRoutes = {
  search: (workspaceId: string, query?: FileSearchQuery): string => {
    const base = `/api/workspaces/${encodeURIComponent(workspaceId)}/files`;
    if (!query) return base;
    const params = new URLSearchParams();
    if (query.q !== undefined) params.set('q', query.q);
    if (query.limit !== undefined) params.set('limit', String(query.limit));
    const qs = params.toString();
    return qs ? `${base}?${qs}` : base;
  },
} as const;
