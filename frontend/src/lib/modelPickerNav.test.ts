import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../api/types';
import { FAVORITES_PANEL } from './modelProviders';
import { buildPickerRows, pickerKey, selectedRowIndex, type PickerNav, type PickerRow } from './modelPickerNav';

const m = (id: string, secondary = false): ModelInfo => ({
  id,
  name: id.split('/')[1] ?? id,
  provider: id.split('/')[0] ?? '',
  status: 'discovered',
  isActive: false,
  ...(secondary ? { secondary: true } : {}),
});

const MODELS = [m('claude-code/opus'), m('claude-code/sonnet'), m('claude-code/opus-4-1', true), m('wirellm/smart')];
const PROVIDERS = [FAVORITES_PANEL, 'claude-code', 'wirellm'];

const rows = (panel: string, olderOpen = false, query = '') =>
  buildPickerRows({ models: MODELS, query, panel, favoriteIds: ['wirellm/smart'], olderOpen });

describe('buildPickerRows', () => {
  it('puts older versions behind a toggle row, expanded on demand', () => {
    expect(rows('claude-code').map((r) => r.kind)).toEqual(['model', 'model', 'older']);
    const open = rows('claude-code', true);
    expect(open.map((r) => r.kind)).toEqual(['model', 'model', 'older', 'model']);
    expect(open[3]).toMatchObject({ nested: true });
  });

  it('lists favorites and search results with provider headers', () => {
    expect(rows(FAVORITES_PANEL).map((r) => (r.kind === 'model' ? r.model.id : r.kind))).toEqual(['wirellm/smart']);
    const found = rows('wirellm', false, 'o');
    expect(found.every((r) => r.kind === 'model')).toBe(true);
    expect(found.filter((r) => r.kind === 'model' && r.header).length).toBeGreaterThan(0);
  });

  it('finds the selected row by base id', () => {
    expect(selectedRowIndex(rows('claude-code'), 'claude-code/sonnet-high')).toBe(1);
    expect(selectedRowIndex(rows('claude-code'), null)).toBe(-1);
  });
});

describe('pickerKey', () => {
  const ctx = (panel: string, list: PickerRow[], searching = false) => ({ searching, rows: list, providers: PROVIDERS, panel });
  const models: PickerNav = { pane: 'models', activeIndex: 0 };

  it('moves within the model list and selects the active row with Enter', () => {
    const list = rows('claude-code');
    const down = pickerKey(models, { key: 'ArrowDown' }, ctx('claude-code', list));
    expect(down.nav.activeIndex).toBe(1);
    expect(pickerKey(down.nav, { key: 'Enter' }, ctx('claude-code', list)).action).toEqual({ type: 'choose', id: 'claude-code/sonnet' });
    expect(pickerKey({ pane: 'models', activeIndex: 0 }, { key: 'ArrowUp' }, ctx('claude-code', list)).nav.activeIndex).toBe(2);
  });

  it('toggles the older versions section with Enter on its row', () => {
    const list = rows('claude-code');
    expect(pickerKey({ pane: 'models', activeIndex: 2 }, { key: 'Enter' }, ctx('claude-code', list)).action).toEqual({ type: 'toggleOlder' });
  });

  it('switches panes with arrows and Tab, and moves providers with up/down', () => {
    const list = rows('claude-code');
    const left = pickerKey(models, { key: 'ArrowLeft' }, ctx('claude-code', list));
    expect(left.nav.pane).toBe('providers');
    const next = pickerKey(left.nav, { key: 'ArrowDown' }, ctx('claude-code', list));
    expect(next.action).toEqual({ type: 'panel', key: 'wirellm' });
    expect(pickerKey(left.nav, { key: 'ArrowUp' }, ctx('claude-code', list)).action).toEqual({ type: 'panel', key: FAVORITES_PANEL });
    expect(pickerKey(left.nav, { key: 'Tab' }, ctx('claude-code', list)).nav.pane).toBe('models');
    expect(pickerKey(models, { key: 'Tab' }, ctx('claude-code', list)).nav.pane).toBe('providers');
    expect(pickerKey(models, { key: 'Tab', shiftKey: true }, ctx('claude-code', list)).nav.pane).toBe('providers');
    const enter = pickerKey({ pane: 'providers', activeIndex: -1 }, { key: 'Enter' }, ctx('claude-code', list));
    expect(enter.nav).toEqual({ pane: 'models', activeIndex: 0 });
    expect(enter.action).toBeUndefined();
  });

  it('leaves left/right to the caret while searching and selects the top match on Enter', () => {
    const list = rows('claude-code', false, 'smart');
    expect(pickerKey(models, { key: 'ArrowLeft' }, ctx('claude-code', list, true)).handled).toBe(false);
    expect(pickerKey(models, { key: 'ArrowRight' }, ctx('claude-code', list, true)).handled).toBe(false);
    expect(pickerKey({ pane: 'providers', activeIndex: -1 }, { key: 'Enter' }, ctx('claude-code', list, true)).action).toEqual({
      type: 'choose',
      id: 'wirellm/smart',
    });
  });

  it('Escape clears a query first, then closes', () => {
    expect(pickerKey(models, { key: 'Escape' }, ctx('wirellm', rows('wirellm', false, 'x'), true)).action).toEqual({ type: 'clearQuery' });
    expect(pickerKey(models, { key: 'Escape' }, ctx('wirellm', rows('wirellm'))).action).toEqual({ type: 'close' });
  });

  it('ignores ordinary typing', () => {
    expect(pickerKey(models, { key: 'a' }, ctx('wirellm', rows('wirellm'))).handled).toBe(false);
  });
});
