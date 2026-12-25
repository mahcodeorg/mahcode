import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { VoiceMessagesView } from './VoiceMessagesLine';

describe('VoiceMessagesView', () => {
  it('links to speech recognition only when it is not set up', () => {
    expect(renderToStaticMarkup(<VoiceMessagesView state="off" />)).toContain('href="#/settings/speech"');
    expect(renderToStaticMarkup(<VoiceMessagesView state="ready" />)).not.toContain('href=');
  });
});
