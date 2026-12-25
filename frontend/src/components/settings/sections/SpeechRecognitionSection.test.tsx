import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { SpeechStatus } from '../../../api/speechRecognition';
import { SpeechView } from './SpeechRecognitionSection';

function status(extra: Partial<SpeechStatus> = {}): SpeechStatus {
  return {
    engine: 'parakeet',
    file: null,
    server_url: '',
    server_model: '',
    state: 'off',
    can_manage: true,
    size_bytes: 485_425_504,
    downloaded_bytes: 0,
    disk_bytes: 0,
    can_download: true,
    found: [],
    ...extra,
  };
}

const view = (value: SpeechStatus, test: { text: string; millis: number } | null = null) =>
  renderToStaticMarkup(<SpeechView status={value} busy={false} failure={null} test={test} onAction={vi.fn()} />);

describe('SpeechView', () => {
  it('off: offers the download and any file already here', () => {
    const html = view(status({ found: [{ path: '/models/parakeet.gguf', size_bytes: 485_000_000 }] }));
    expect(html).toContain('485 MB, from Hugging Face');
    expect(html).toContain('/models/parakeet.gguf');
    expect(html).toContain('Use this file');
    expect(html).not.toContain('>Test<');
    expect(html).not.toContain('Delete');
  });

  it('downloading: progress and cancel', () => {
    const html = view(status({ state: 'downloading', downloaded_bytes: 242_000_000 }));
    expect(html).toContain('242 MB of 485 MB');
    expect(html).toContain('<progress');
    expect(html).toContain('Cancel');
  });

  it('ready: size on disk, delete and test with its result', () => {
    const html = view(status({ state: 'ready', disk_bytes: 485_425_504, can_download: false }), { text: 'Привет', millis: 1234 });
    expect(html).toContain('485 MB on disk');
    expect(html).toContain('Delete');
    expect(html).toContain('“Привет” in 1.2 s');
  });

  it('a missing file and a failed download are said', () => {
    expect(view(status({ state: 'missing', file: '/gone.gguf' }))).toContain('The model file is missing');
    expect(view(status({ state: 'failed', error: 'the file failed its checksum' }))).toContain('failed its checksum');
  });

  it('local server: address and model name', () => {
    const html = view(status({ engine: 'server', server_url: 'http://127.0.0.1:9', server_model: 'm', state: 'ready' }));
    expect(html).toContain('value="http://127.0.0.1:9"');
    expect(html).toContain('value="m"');
  });

  it('over the relay nothing can be changed', () => {
    const html = view(status({ can_manage: false, found: [{ path: '/m.gguf', size_bytes: 1 }] }));
    expect(html).not.toContain('Use this file');
    expect(html).not.toContain('Path of a model file');
    expect(html).toContain('direct connection');
  });
});
