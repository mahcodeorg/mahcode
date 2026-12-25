import { useEffect, useState } from 'react';
import type { ApiClient } from '../../api/http';
import { speechRecognitionApi, type SpeechStatus } from '../../api/speechRecognition';
import { SettingRow, SettingsGroup } from '../settings/SettingsParts';
import { settingsHash } from '../settings/settingsNav';

export function VoiceMessagesView({ state }: { state: SpeechStatus['state'] }) {
  const works = state === 'ready';
  return (
    <SettingsGroup title="Voice messages">
      <SettingRow title="Telegram bots" hint={works ? 'Bots understand them.' : 'Not working: speech recognition is not set up.'}>
        {works ? (
          <span className="text-xs text-muted">On</span>
        ) : (
          <a href={settingsHash('speech')} className="text-[13px] font-medium text-accent hover:underline">
            Set up speech recognition
          </a>
        )}
      </SettingRow>
    </SettingsGroup>
  );
}

/** Whether voice messages work, for both Telegram bots. */
export function VoiceMessagesLine({ api }: { api: ApiClient }) {
  const [state, setState] = useState<SpeechStatus['state'] | null>(null);
  useEffect(() => {
    let current = true;
    speechRecognitionApi(api)
      .status()
      .then((status) => current && setState(status.state ?? null))
      // An older daemon has no such route: the line stays hidden.
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [api]);
  return state ? <VoiceMessagesView state={state} /> : null;
}
