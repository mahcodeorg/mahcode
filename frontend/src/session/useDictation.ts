// Speech-to-text for the composer. The Android/iOS app uses the system speech
// recognizer through a Capacitor plugin (live partial results, no server);
// browsers use the Web Speech API where it exists (Chrome, Safari). Elsewhere
// `supported` is false and the mic button stays hidden.

import { SpeechRecognition as NativeSpeech } from '@capacitor-community/speech-recognition';
import { useCallback, useEffect, useRef, useState } from 'react';
import { isCapacitorNative } from '../lib/platform';
import { ContinuousDictation, type SpeechEngine } from './continuousDictation';

/** Text with the spoken `transcript` inserted at `caret`, padded with spaces where words would touch. */
export function spliceDictation(base: string, caret: number, transcript: string): { text: string; caret: number } {
  const spoken = transcript.trim();
  const at = Math.min(Math.max(caret, 0), base.length);
  if (!spoken) return { text: base, caret: at };
  const before = base.slice(0, at);
  const after = base.slice(at);
  const lead = before && !/\s$/.test(before) ? ' ' : '';
  const trail = after && !/^\s/.test(after) ? ' ' : '';
  const insert = `${lead}${spoken}${trail}`;
  return { text: before + insert + after, caret: before.length + lead.length + spoken.length };
}

interface WebRecognitionResult {
  isFinal: boolean;
  0: { transcript: string };
}
interface WebRecognition {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((event: { resultIndex: number; results: ArrayLike<WebRecognitionResult> }) => void) | null;
  onend: (() => void) | null;
  onerror: ((event: { error: string }) => void) | null;
  start: () => void;
  stop: () => void;
}
type WebRecognitionCtor = new () => WebRecognition;

function webRecognition(): WebRecognitionCtor | null {
  if (typeof window === 'undefined') return null;
  const w = window as unknown as { SpeechRecognition?: WebRecognitionCtor; webkitSpeechRecognition?: WebRecognitionCtor };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

export interface Dictation {
  supported: boolean;
  /** A dictation is running (it keeps going through pauses until stop or cancel). */
  listening: boolean;
  /** The recognizer hears speech right now (false during a pause). */
  hearing: boolean;
  /** Everything dictated so far in the running dictation. */
  transcript: string;
  /** When the running dictation started (ms since epoch). */
  startedAt: number | null;
  error: string | null;
  /** Starts listening; `onText` receives the whole dictation so far each time it changes. */
  start: (onText: (transcript: string) => void) => void;
  /** Ends the dictation and keeps the text. */
  stop: () => void;
  /** Ends the dictation; the caller drops the text. */
  cancel: () => void;
}

function nativeEngine(): SpeechEngine {
  return {
    start: () => NativeSpeech.start({ partialResults: true, popup: false, maxResults: 1 }).then(() => undefined),
    // The plugin never resolves stop(); fire and forget.
    stop: () => void NativeSpeech.stop().catch(() => undefined),
    isListening: () => NativeSpeech.isListening().then((r) => r.listening),
  };
}

function webEngine(Ctor: WebRecognitionCtor, ctl: () => ContinuousDictation | null): SpeechEngine {
  let rec: WebRecognition | null = null;
  let live = false;
  return {
    start: async () => {
      const r = new Ctor();
      r.continuous = true;
      r.interimResults = true;
      r.lang = navigator.language || 'en-US';
      let finalText = '';
      r.onresult = (event) => {
        let interim = '';
        for (let i = event.resultIndex; i < event.results.length; i++) {
          const result = event.results[i]!;
          if (result.isFinal) finalText += result[0].transcript;
          else interim += result[0].transcript;
        }
        ctl()?.partial(finalText + interim);
      };
      r.onerror = (event) => {
        if (event.error === 'not-allowed' || event.error === 'service-not-allowed') ctl()?.fail('Microphone permission was not granted');
      };
      r.onend = () => {
        live = false;
        if (rec === r) ctl()?.hearing(false);
      };
      rec = r;
      live = true;
      r.start();
    },
    stop: () => rec?.stop(),
    isListening: async () => live,
  };
}

export function useDictation(): Dictation {
  const native = isCapacitorNative();
  const [supported, setSupported] = useState(() => !native && webRecognition() !== null);
  const [listening, setListening] = useState(false);
  const [hearing, setHearing] = useState(false);
  const [transcript, setTranscript] = useState('');
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const ctlRef = useRef<ContinuousDictation | null>(null);
  // Bumped by every start/stop/cancel, so a start still awaiting permissions knows it was superseded.
  const seqRef = useRef(0);

  useEffect(() => {
    if (!native) return;
    let live = true;
    NativeSpeech.available()
      .then(({ available }) => live && setSupported(available))
      .catch(() => live && setSupported(false));
    return () => {
      live = false;
    };
  }, [native]);

  const stop = useCallback(() => {
    seqRef.current += 1;
    ctlRef.current?.stop();
    setListening(false);
  }, []);

  const cancel = useCallback(() => {
    seqRef.current += 1;
    ctlRef.current?.cancel();
    setListening(false);
  }, []);

  useEffect(
    () => () => {
      seqRef.current += 1;
      ctlRef.current?.cancel();
    },
    [],
  );

  const start = useCallback(
    (onText: (transcript: string) => void) => {
      setError(null);
      const Ctor = native ? null : webRecognition();
      if (!native && !Ctor) return;
      ctlRef.current?.cancel();
      const seq = ++seqRef.current;
      setTranscript('');
      setHearing(false);
      setStartedAt(Date.now());
      setListening(true);
      void (async () => {
        let engine: SpeechEngine;
        if (native) {
          try {
            const perm = await NativeSpeech.checkPermissions();
            if (seq !== seqRef.current) return;
            if (perm.speechRecognition !== 'granted') {
              const asked = await NativeSpeech.requestPermissions();
              if (seq !== seqRef.current) return;
              if (asked.speechRecognition !== 'granted') {
                setListening(false);
                setError('Microphone permission was not granted');
                return;
              }
            }
            await NativeSpeech.removeAllListeners();
            if (seq !== seqRef.current) return;
            await NativeSpeech.addListener('partialResults', (data) => {
              const best = data.matches?.[0];
              if (best !== undefined) ctlRef.current?.partial(best);
            });
            if (seq !== seqRef.current) return;
            await NativeSpeech.addListener('listeningState', (data) => ctlRef.current?.hearing(data.status === 'started'));
            if (seq !== seqRef.current) return;
          } catch (err) {
            if (seq !== seqRef.current) return;
            setListening(false);
            setError((err as Error).message || 'Dictation failed');
            return;
          }
          if (seq !== seqRef.current) return;
          engine = nativeEngine();
        } else {
          engine = webEngine(Ctor!, () => ctlRef.current);
        }
        const ctl: ContinuousDictation = new ContinuousDictation(engine, {
          onText: (t) => {
            setTranscript(t);
            onText(t);
          },
          onHearing: setHearing,
          onError: setError,
          onEnd: () => {
            if (ctlRef.current === ctl) ctlRef.current = null;
            setListening(false);
            setStartedAt(null);
          },
        });
        ctlRef.current = ctl;
        ctl.begin();
      })();
    },
    [native],
  );

  return { supported, listening, hearing, transcript, startedAt, error, start, stop, cancel };
}
