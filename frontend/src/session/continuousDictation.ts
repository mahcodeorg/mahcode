// Keeps one dictation going across pauses. System recognizers (Android's
// SpeechRecognizer above all) end a recognition after a second or two of
// silence, or error out after ~5s without speech. This controller notices the
// end, keeps what was said as a committed segment, and starts a new
// recognition — until the user presses Stop or Cancel.

/** One recognition engine: starts a segment, stops it, reports whether it is still live. */
export interface SpeechEngine {
  start: () => Promise<void>;
  stop: () => void;
  isListening: () => Promise<boolean>;
}

export interface DictationCallbacks {
  /** The whole dictation so far (all segments), each time it changes. */
  onText: (transcript: string) => void;
  /** True while the recognizer hears speech, false in a pause. */
  onHearing: (hearing: boolean) => void;
  onError: (message: string) => void;
  /** The dictation is over (Stop, Cancel or a fatal error). */
  onEnd: () => void;
}

/** After the recognizer ends a segment, how long to wait for its final result. */
export const FINAL_WAIT_MS = 900;
/** How often to ask the engine whether it is still listening (catches silent errors). */
export const POLL_MS = 700;
/** A just-started segment is not polled for this long (the engine starts asynchronously). */
export const GRACE_MS = 1200;
/** An empty segment shorter than this counts as a failure, not a pause. */
export const QUICK_MS = 1500;
const MAX_QUICK_FAILURES = 5;
/** Empty segments in a row before giving up (~5s each, so several minutes of silence). */
const MAX_SILENT_SEGMENTS = 60;

export function joinSegments(a: string, b: string): string {
  const x = a.trim();
  const y = b.trim();
  return x && y ? `${x} ${y}` : x || y;
}

export class ContinuousDictation {
  private active = false;
  private ended = false;
  private committed = '';
  private current = '';
  private finishing: ReturnType<typeof setTimeout> | null = null;
  private poll: ReturnType<typeof setInterval> | null = null;
  private segmentStart = 0;
  private quickFailures = 0;
  private silentSegments = 0;

  constructor(
    private readonly engine: SpeechEngine,
    private readonly cb: DictationCallbacks,
  ) {}

  get transcript(): string {
    return joinSegments(this.committed, this.current);
  }

  get isActive(): boolean {
    return this.active;
  }

  begin(): void {
    this.active = true;
    this.poll = setInterval(() => void this.check(), POLL_MS);
    void this.startSegment();
  }

  /** The current segment's text so far (a partial or the final result). */
  partial(text: string): void {
    if (this.ended) return;
    this.current = text;
    this.cb.onText(this.transcript);
    if (this.finishing) this.closeSegment();
  }

  /** The engine reports speech starting or stopping. */
  hearing(on: boolean): void {
    if (this.ended) return;
    this.cb.onHearing(on);
    if (!on) this.segmentEnded();
  }

  /** The engine failed in a way restarting will not fix. */
  fail(message: string): void {
    if (this.ended) return;
    this.cb.onError(message);
    this.finish();
  }

  /** User pressed Stop: keep the text, wait briefly for the final result. */
  stop(): void {
    if (!this.active) return;
    this.active = false;
    this.engine.stop();
    this.cb.onHearing(false);
    if (!this.finishing) this.finishing = setTimeout(() => this.closeSegment(), FINAL_WAIT_MS);
  }

  /** User pressed Cancel: end now; late results are ignored. */
  cancel(): void {
    if (this.ended) return;
    this.engine.stop();
    this.finish();
  }

  private segmentEnded(): void {
    if (!this.active || this.finishing) return;
    this.finishing = setTimeout(() => this.closeSegment(), FINAL_WAIT_MS);
  }

  private async check(): Promise<void> {
    if (!this.active || this.finishing || Date.now() - this.segmentStart < GRACE_MS) return;
    let live = true;
    try {
      live = await this.engine.isListening();
    } catch {
      live = false;
    }
    if (!live) this.segmentEnded();
  }

  private closeSegment(): void {
    if (this.finishing) clearTimeout(this.finishing);
    this.finishing = null;
    const spoke = this.current.trim() !== '';
    const quick = Date.now() - this.segmentStart < QUICK_MS;
    this.committed = this.transcript;
    this.current = '';
    if (!this.active) {
      this.finish();
      return;
    }
    if (spoke) {
      this.quickFailures = 0;
      this.silentSegments = 0;
    } else {
      this.silentSegments += 1;
      this.quickFailures = quick ? this.quickFailures + 1 : 0;
    }
    if (this.quickFailures >= MAX_QUICK_FAILURES) {
      this.fail('Speech recognition keeps stopping. Try again in a moment.');
      return;
    }
    if (this.silentSegments >= MAX_SILENT_SEGMENTS) {
      this.finish();
      return;
    }
    void this.startSegment();
  }

  private async startSegment(): Promise<void> {
    this.segmentStart = Date.now();
    this.current = '';
    try {
      await this.engine.start();
    } catch (err) {
      if (this.active) this.fail((err as Error)?.message || 'Dictation failed');
    }
  }

  private finish(): void {
    if (this.ended) return;
    this.ended = true;
    this.active = false;
    if (this.finishing) clearTimeout(this.finishing);
    if (this.poll) clearInterval(this.poll);
    this.finishing = null;
    this.poll = null;
    this.cb.onHearing(false);
    this.cb.onEnd();
  }
}
