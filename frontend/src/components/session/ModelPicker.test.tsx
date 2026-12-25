import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { buildPickerRows } from '../../lib/modelPickerNav';
import { buildProviderEntries } from '../../lib/modelProviders';
import { groupModels, isNativeModel, ModelPicker, pickerModels, shortModelName } from './ModelPicker';
import { ModelPickerView, type ModelPickerViewProps } from './ModelPickerView';
import { LOCKED_BOT_MODEL_REASON, lockedBotDisabledReason } from '../bots/permissionState';

const TEST_MODELS: ModelInfo[] = [
  { id: 'antigravity/gemini-3.8-flash-high', name: 'Gemini 3.8 Flash (High)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'antigravity/gemini-3.8-flash-low', name: 'Gemini 3.8 Flash (Low)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'opencode-go/glm-5.2', name: 'GLM-5.2', provider: 'opencode-go', status: 'discovered', isActive: false },
  { id: 'opencode-go/deepseek-v4.1-flash', name: 'DeepSeek V4.1 Flash', provider: 'opencode-go', status: 'discovered', isActive: false },
  { id: 'wirellm/smart', name: 'WireLLM Smart (550B Ultra Head)', provider: 'wirellm', status: 'configured', isActive: true },
];

describe('ModelPicker helpers', () => {
  it('deduplicates and groups models by provider', () => {
    const groups = groupModels(TEST_MODELS, '');
    expect(groups.length).toBe(3);
    expect(groups[0]?.[0]).toBe('antigravity');
    expect(groups[1]?.[0]).toBe('opencode-go');
    expect(groups[2]?.[0]).toBe('wirellm');
  });

  it('filters models by fuzzy query and ranks best match first', () => {
    const groups = groupModels(TEST_MODELS, 'wirellm');
    expect(groups.length).toBe(1);
    expect(groups[0]?.[0]).toBe('wirellm');

    const glmGroups = groupModels(TEST_MODELS, 'glm52');
    expect(glmGroups[0]?.[1][0]?.id).toBe('opencode-go/glm-5.2');

    const flashGroups = groupModels(TEST_MODELS, 'ds flash');
    expect(flashGroups[0]?.[1][0]?.id).toBe('opencode-go/deepseek-v4.1-flash');

    const smartGroups = groupModels(TEST_MODELS, 'smart');
    expect(smartGroups[0]?.[0]).toBe('wirellm');
    expect(smartGroups[0]?.[1][0]?.id).toBe('wirellm/smart');
  });

  it('formats short model names', () => {
    expect(shortModelName('antigravity/gemini-3.8-flash-high', TEST_MODELS)).toBe('Gemini 3.8 Flash');
    expect(shortModelName('wirellm/smart', TEST_MODELS)).toBe('WireLLM Smart (550B Ultra Head)');
    expect(shortModelName(null, TEST_MODELS)).toBe('Default model');
  });

  it('renders trigger button with current model name and antigravity icon', () => {
    const onChange = vi.fn();
    const html = renderToStaticMarkup(
      <ModelPicker
        models={TEST_MODELS}
        value="antigravity/gemini-3.8-flash-high"
        onChange={onChange}
      />,
    );
    expect(html).toContain('Gemini 3.8 Flash');
    expect(html).toContain('aria-haspopup="listbox"');
  });

  it('shows the selected effort in the trigger now that there is no separate effort button', () => {
    const html = renderToStaticMarkup(<ModelPicker models={TEST_MODELS} value="antigravity/gemini-3.8-flash-high" onChange={() => {}} />);
    expect(html).toContain('· High');
  });

  it('filters out external engine models in isNativeModel while keeping free native models', () => {
    expect(isNativeModel({ id: 'antigravity/gemini-4-hydrogen-medium' })).toBe(false);
    expect(isNativeModel({ id: 'agy/gemini-4-hydrogen-medium' })).toBe(false);
    expect(isNativeModel({ id: 'claude-code/sonnet' })).toBe(false);
    expect(isNativeModel({ id: 'codex/gpt-5' })).toBe(false);
    expect(isNativeModel({ id: 'opencode-free/glm-5-free' })).toBe(true);
    expect(isNativeModel({ id: 'opencode-go/glm-5.2' })).toBe(true);
    expect(isNativeModel({ id: 'wirellm/smart' })).toBe(true);
  });
});

describe('ModelPicker two-panel view', () => {
  const MODELS: ModelInfo[] = [
    ...TEST_MODELS,
    { id: 'claude-code/opus', name: 'Claude Opus', provider: 'claude-code', status: 'discovered', isActive: false, contextWindowTokens: 1_000_000, reasoning: true },
    { id: 'claude-code/claude-opus-4-1', name: 'Claude Opus 4.1', provider: 'claude-code', status: 'discovered', isActive: false, secondary: true },
  ];

  function view(overrides: Partial<ModelPickerViewProps> & { favorites?: string[] | null; olderOpen?: boolean } = {}) {
    const { favorites = ['opencode-go/glm-5.2'], olderOpen = false, ...rest } = overrides;
    const { deduped } = pickerModels(MODELS, false);
    const entries = buildProviderEntries(deduped, favorites);
    const query = rest.query ?? '';
    const panel = rest.panel ?? 'claude-code';
    const rows = buildPickerRows({ models: deduped, query, panel, favoriteIds: favorites, olderOpen });
    const props: ModelPickerViewProps = {
      listboxId: 'mp',
      query,
      onQueryChange: vi.fn(),
      entries,
      panel,
      pane: 'models',
      onSelectPanel: vi.fn(),
      rows,
      activeIndex: 0,
      onHoverRow: vi.fn(),
      value: 'claude-code/opus',
      favoriteIds: favorites ? new Set(favorites) : null,
      onToggleFavorite: vi.fn(),
      hasReasoning: (m) => Boolean(m.reasoning),
      onChoose: vi.fn(),
      onToggleOlder: vi.fn(),
      ...rest,
    };
    return renderToStaticMarkup(<ModelPickerView {...props} />);
  }

  const providerOrder = (html: string) => [...html.matchAll(/id="mp-prov-([^"]+)"/g)].map((match) => match[1]);

  it('lists Favorites first, then providers with counts', () => {
    const html = view();
    expect(providerOrder(html)).toEqual(['favorites', 'claude-code', 'antigravity', 'opencode-go', 'wirellm']);
    expect(html).toContain('Claude Code');
    expect(html).toContain('OpenCode Go');
    expect(html).toContain('role="tablist"');
  });

  it('shows the selected provider models with check, meta and older versions toggle', () => {
    const html = view();
    expect(html).toContain('Claude Opus');
    expect(html).not.toContain('GLM-5.2');
    expect(html).toContain('· 1M');
    expect(html).toContain('Reasoning');
    expect(html).toContain('aria-label="Older versions (1)"');
    expect(html).not.toContain('Claude Opus 4.1');
    expect(html.match(/lucide-check/g)?.length).toBe(1);
    expect(view({ olderOpen: true })).toContain('Claude Opus 4.1');
  });

  it('searches across providers with provider headings and dims the provider list', () => {
    const html = view({ query: 'flash' });
    expect(html).toContain('Gemini 3.8 Flash');
    expect(html).toContain('DeepSeek V4.1 Flash');
    expect(html).toContain('Antigravity');
    expect(html).toContain('Results');
    expect(html).toContain('opacity-50');
    expect(html).toContain('Clear search');
  });

  it('shows an empty favorites hint and hides stars without favorites support', () => {
    expect(view({ favorites: [], panel: 'favorites' })).toContain('Star models to pin them here');
    const noFavorites = view({ favorites: null });
    expect(providerOrder(noFavorites)[0]).toBe('claude-code');
    expect(noFavorites).not.toContain('to favorites');
    expect(view()).toContain('Pin Claude Opus to favorites');
  });

  it('hides external engines when nativeOnly', () => {
    const { deduped } = pickerModels(MODELS, true);
    const keys = buildProviderEntries(deduped, []).map((entry) => entry.key);
    expect(keys).toEqual(['favorites', 'opencode-go', 'wirellm']);
  });

  it('disables Antigravity and Codex models for locked personal bots while keeping API and Claude Code enabled', () => {
    const allModels: ModelInfo[] = [
      ...MODELS,
      { id: 'codex/gpt-5', name: 'GPT-5', provider: 'codex', status: 'discovered', isActive: false },
    ];
    const renderSearch = (disabledModelReason?: (m: ModelInfo) => string | null) => {
      const { deduped } = pickerModels(allModels, false);
      const entries = buildProviderEntries(deduped, []);
      return renderToStaticMarkup(
        <ModelPickerView
          listboxId="mp"
          query="a"
          onQueryChange={vi.fn()}
          entries={entries}
          panel="antigravity"
          pane="models"
          onSelectPanel={vi.fn()}
          rows={buildPickerRows({ models: deduped, query: 'm', panel: 'antigravity', favoriteIds: [], olderOpen: false })}
          activeIndex={-1}
          onHoverRow={vi.fn()}
          value="wirellm/smart"
          favoriteIds={null}
          onToggleFavorite={vi.fn()}
          hasReasoning={() => false}
          disabledModelReason={disabledModelReason}
          onChoose={vi.fn()}
          onToggleOlder={vi.fn()}
        />,
      );
    };

    // Locked personal bot: Antigravity disabled with reason; API/Claude Code enabled
    const lockedAgy = view({ panel: 'antigravity', disabledModelReason: lockedBotDisabledReason });
    expect(lockedAgy).toContain('aria-disabled="true"');
    expect(lockedAgy).toContain(LOCKED_BOT_MODEL_REASON);

    const lockedClaude = view({ panel: 'claude-code', disabledModelReason: lockedBotDisabledReason });
    expect(lockedClaude).not.toContain('aria-disabled="true"');
    expect(lockedClaude).not.toContain(LOCKED_BOT_MODEL_REASON);

    const lockedApi = view({ panel: 'opencode-go', disabledModelReason: lockedBotDisabledReason });
    expect(lockedApi).not.toContain('aria-disabled="true"');
    expect(lockedApi).not.toContain(LOCKED_BOT_MODEL_REASON);

    // Search results across locked bot keep Codex/Antigravity disabled while API models stay enabled
    const lockedSearch = renderSearch(lockedBotDisabledReason);
    expect(lockedSearch).toContain(LOCKED_BOT_MODEL_REASON);

    // Unlocked personal bot / project bot: no disabled models
    const unlockedAgy = view({ panel: 'antigravity' });
    expect(unlockedAgy).not.toContain('aria-disabled="true"');
    expect(unlockedAgy).not.toContain(LOCKED_BOT_MODEL_REASON);

    const codexRows = buildPickerRows({
      models: pickerModels(allModels, false).deduped,
      query: '',
      panel: 'codex',
      favoriteIds: [],
      olderOpen: false,
    });
    const lockedCodex = renderToStaticMarkup(
      <ModelPickerView
        listboxId="mp"
        query=""
        onQueryChange={vi.fn()}
        entries={buildProviderEntries(pickerModels(allModels, false).deduped, [])}
        panel="codex"
        pane="models"
        onSelectPanel={vi.fn()}
        rows={codexRows}
        activeIndex={-1}
        onHoverRow={vi.fn()}
        value="wirellm/smart"
        favoriteIds={null}
        onToggleFavorite={vi.fn()}
        hasReasoning={() => false}
        disabledModelReason={lockedBotDisabledReason}
        onChoose={vi.fn()}
        onToggleOlder={vi.fn()}
      />,
    );
    expect(lockedCodex).toContain('aria-disabled="true"');
    expect(lockedCodex).toContain(LOCKED_BOT_MODEL_REASON);
  });
});

describe('ModelPicker effort label', () => {
  const models: ModelInfo[] = [
    { id: 'codex/gpt-5.6', name: 'GPT 5.6', provider: 'codex', status: 'discovered', isActive: false, reasoning: true },
  ];
  const trigger = (value: string) => {
    const onChange = vi.fn();
    const html = renderToStaticMarkup(<ModelPicker models={models} value={value} onChange={onChange} />);
    expect(onChange).not.toHaveBeenCalled();
    return html;
  };

  it('shows Default, not the lowest effort, when the model has none', () => {
    expect(trigger('codex/gpt-5.6')).toContain('· Default');
    expect(trigger('codex/gpt-5.6')).not.toContain('Low');
  });

  it('shows the effort that is set', () => {
    expect(trigger('codex/gpt-5.6#medium')).toContain('Medium');
  });
});
