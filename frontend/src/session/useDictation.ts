// Speech-to-text for the composer. The Android/iOS app uses the system speech
// recognizer through a Capacitor plugin (live partial results, no server);
// browsers use the Web Speech API where it exists (Chrome, Safari). Elsewhere
// `supported` is false and the mic button stays hidden.

import { SpeechRecognition as NativeSpeech } from '@capacitor-community/speech-recognition';
import { useCallback, useEffect, useRef, useState } from 'react';
import { isCapacitorNative } from '../lib/platform';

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
  listening: boolean;
  error: string | null;
  /** Starts listening; `onText` receives the whole utterance so far each time it changes. */
  start: (onText: (transcript: string) => void) => void;
  stop: () => void;
}

export function useDictation(): Dictation {
  const native = isCapacitorNative();
  const [supported, setSupported] = useState(() => !native && webRecognition() !== null);
  const [listening, setListening] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const webRef = useRef<WebRecognition | null>(null);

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
    if (native) void NativeSpeech.stop().catch(() => undefined);
    else webRef.current?.stop();
  }, [native]);

  useEffect(() => () => stop(), [stop]);

  const start = useCallback(
    (onText: (transcript: string) => void) => {
      setError(null);
      if (native) {
        void (async () => {
          try {
            const perm = await NativeSpeech.checkPermissions();
            if (perm.speechRecognition !== 'granted') {
              const asked = await NativeSpeech.requestPermissions();
              if (asked.speechRecognition !== 'granted') {
                setError('Microphone permission was not granted');
                return;
              }
            }
            await NativeSpeech.removeAllListeners();
            await NativeSpeech.addListener('partialResults', (data) => {
              const best = data.matches?.[0];
              if (best !== undefined) onText(best);
            });
            await NativeSpeech.addListener('listeningState', (data) => setListening(data.status === 'started'));
            setListening(true);
            await NativeSpeech.start({ partialResults: true, popup: false, maxResults: 1 });
          } catch (err) {
            setListening(false);
            setError((err as Error).message || 'Dictation failed');
          }
        })();
        return;
      }
      const Ctor = webRecognition();
      if (!Ctor) return;
      const rec = new Ctor();
      rec.continuous = true;
      rec.interimResults = true;
      rec.lang = navigator.language || 'en-US';
      let finalText = '';
      rec.onresult = (event) => {
        let interim = '';
        for (let i = event.resultIndex; i < event.results.length; i++) {
          const result = event.results[i]!;
          if (result.isFinal) finalText += result[0].transcript;
          else interim += result[0].transcript;
        }
        onText(finalText + interim);
      };
      rec.onerror = (event) => {
        if (event.error !== 'no-speech' && event.error !== 'aborted') setError(`Dictation failed (${event.error})`);
      };
      rec.onend = () => {
        setListening(false);
        webRef.current = null;
      };
      webRef.current = rec;
      setListening(true);
      rec.start();
    },
    [native],
  );

  return { supported, listening, error, start, stop };
}
