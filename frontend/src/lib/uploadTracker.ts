// The state of one attachment's upload: what its chip shows, the signal that
// cancels it and the result kept for a resend.

export type UploadPhase = 'ready' | 'uploading' | 'done' | 'failed';

export interface UploadState {
  phase: UploadPhase;
  /** 0 to 1 while uploading. */
  progress: number;
}

export interface StoredUpload {
  sessionId: string;
  name: string;
  lines: string[];
}

export class UploadTracker {
  private state: UploadState = { phase: 'ready', progress: 0 };
  private listeners = new Set<() => void>();
  private controller = new AbortController();
  /** Set once the daemon has the whole file. */
  stored: StoredUpload | null = null;

  get signal(): AbortSignal {
    return this.controller.signal;
  }

  snapshot = (): UploadState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  set(phase: UploadPhase, progress = this.state.progress): void {
    this.state = { phase, progress };
    for (const listener of this.listeners) listener();
  }

  cancel(): void {
    this.controller.abort();
  }
}

export class UploadCancelled extends Error {
  constructor() {
    super('Upload cancelled');
    this.name = 'UploadCancelled';
  }
}
