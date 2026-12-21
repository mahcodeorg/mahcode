// Debounced persistence and conflict-rebase sync client for workspace layouts (§5.3).

import { UI_SYNC_DEBOUNCE_MS } from '../api/uiState';
import type {
  LayoutDocument,
  RevisionConflictBody,
  WorkspaceLayout,
} from '../api/uiState';
import type { WorkspaceId } from '../api/workspaces';
import { putWorkspaceLayout } from '../api/workspacesHttp';
import type { WorkspaceHttpClient } from '../api/workspacesHttp';

const MAX_FLUSH_RETRIES = 5;

export type LayoutRebaseOp = (base: WorkspaceLayout | null) => WorkspaceLayout;

export interface LayoutSyncClientOptions {
  workspaceId: WorkspaceId;
  client: WorkspaceHttpClient;
  initialRevision?: number;
  initialLayout?: WorkspaceLayout | null;
  debounceMs?: number;
  onChange?: (layout: WorkspaceLayout | null, revision: number) => void;
}

function isLayoutDocument(value: unknown): value is LayoutDocument {
  if (typeof value !== 'object' || value === null) return false;
  const doc = value as Record<string, unknown>;
  return (
    typeof doc.workspace_id === 'string' &&
    typeof doc.revision === 'number' &&
    'layout' in doc
  );
}

function extractConflict(err: unknown): RevisionConflictBody<LayoutDocument> | null {
  if (typeof err !== 'object' || err === null) return null;
  const obj = err as Record<string, unknown>;
  if (obj.error === 'revision_conflict' && isLayoutDocument(obj.current)) {
    return obj as unknown as RevisionConflictBody<LayoutDocument>;
  }
  if (typeof obj.body === 'object' && obj.body !== null) {
    const body = obj.body as Record<string, unknown>;
    if (body.error === 'revision_conflict' && isLayoutDocument(body.current)) {
      return body as unknown as RevisionConflictBody<LayoutDocument>;
    }
  }
  return null;
}

export class LayoutSyncClient {
  readonly workspaceId: WorkspaceId;
  private readonly client: WorkspaceHttpClient;
  private readonly debounceMs: number;
  private readonly onChange?: (layout: WorkspaceLayout | null, revision: number) => void;

  private currentRevision: number;
  private currentLayout: WorkspaceLayout | null;
  private pendingOp: LayoutRebaseOp | null = null;
  private dirty = false;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private failures = 0;

  constructor(options: LayoutSyncClientOptions) {
    this.workspaceId = options.workspaceId;
    this.client = options.client;
    this.currentRevision = options.initialRevision ?? 0;
    this.currentLayout = options.initialLayout ?? null;
    this.debounceMs = options.debounceMs ?? UI_SYNC_DEBOUNCE_MS;
    this.onChange = options.onChange;
  }

  get revision(): number {
    return this.currentRevision;
  }

  get layout(): WorkspaceLayout | null {
    return this.currentLayout;
  }

  get isDirty(): boolean {
    return this.dirty;
  }

  /** Update local state immediately and schedule a debounced PUT. */
  update(nextLayout: WorkspaceLayout, op?: LayoutRebaseOp): void {
    this.currentLayout = nextLayout;
    if (op) {
      const prev = this.pendingOp;
      this.pendingOp = prev ? (base) => op(prev(base)) : op;
    } else {
      this.pendingOp = null;
    }
    this.dirty = true;
    this.scheduleFlush();
  }

  /** Persist pending changes immediately, rebasing and retrying once on 409 conflict. */
  async flushNow(): Promise<LayoutDocument | null> {
    this.clearTimer();
    if (!this.dirty || this.currentLayout === null) {
      return null;
    }

    const payloadLayout = this.currentLayout;
    const payloadOp = this.pendingOp;
    const baseRevision = this.currentRevision;
    this.dirty = false;
    this.pendingOp = null;

    try {
      const saved = await putWorkspaceLayout(this.client, this.workspaceId, {
        base_revision: baseRevision,
        layout: payloadLayout,
      });
      if (saved.revision >= this.currentRevision) {
        this.currentRevision = saved.revision;
        // Keep edits made while the write was in flight; the next flush sends them.
        if (!this.dirty) this.currentLayout = saved.layout;
      }
      this.failures = 0;
      return saved;
    } catch (err) {
      const conflict = extractConflict(err);
      if (!conflict) {
        this.restore(payloadOp);
        throw err;
      }

      const serverDoc = conflict.current;
      const rebased = payloadOp ? payloadOp(serverDoc.layout) : payloadLayout;
      try {
        const saved = await putWorkspaceLayout(this.client, this.workspaceId, {
          base_revision: serverDoc.revision,
          layout: rebased,
        });
        this.currentRevision = saved.revision;
        const newerOp = this.pendingOp as LayoutRebaseOp | null; // set by edits during the await
        if (!this.dirty) {
          this.currentLayout = saved.layout;
        } else if (newerOp) {
          this.currentLayout = newerOp(saved.layout);
        }
        this.failures = 0;
        this.onChange?.(this.currentLayout, this.currentRevision);
        return saved;
      } catch (retryErr) {
        this.restore(payloadOp);
        throw retryErr;
      }
    }
  }

  /** Apply a remote layout event only if its revision is strictly newer. */
  applyRemote(revision: number, layout: WorkspaceLayout | null): boolean {
    if (revision <= this.currentRevision) {
      return false;
    }
    this.currentRevision = revision;
    if (this.dirty) {
      // Rebase unsent local edits onto the remote layout.
      if (this.pendingOp) this.currentLayout = this.pendingOp(layout);
    } else {
      this.currentLayout = layout;
    }
    this.onChange?.(this.currentLayout, revision);
    return true;
  }

  /** Cancel any pending debounced write timer. */
  dispose(): void {
    this.clearTimer();
  }

  /** Mark a failed in-flight write as unsent again, keeping its rebase op. */
  private restore(payloadOp: LayoutRebaseOp | null): void {
    if (!this.dirty) {
      this.pendingOp = payloadOp;
    } else if (this.pendingOp && payloadOp) {
      const newer = this.pendingOp;
      this.pendingOp = (base) => newer(payloadOp(base));
    } else {
      this.pendingOp = null;
    }
    this.dirty = true;
  }

  private scheduleFlush(delayMs: number = this.debounceMs): void {
    this.clearTimer();
    this.timer = setTimeout(() => {
      this.timer = null;
      this.flushNow().catch(() => {
        // flushNow restored the unsent change; retry with bounded backoff.
        this.failures += 1;
        if (this.failures <= MAX_FLUSH_RETRIES && this.dirty) {
          this.scheduleFlush(this.debounceMs * 2 ** this.failures);
        }
      });
    }, delayMs);
  }

  private clearTimer(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
  }
}
