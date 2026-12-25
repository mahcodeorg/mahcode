import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { callComponent } from '../../testutil/callComponent';
import { ModelRow, OlderVersionsRow, pressProps } from './ModelPickerPanels';

const MODEL: ModelInfo = { id: 'codex/gpt-5-high', name: 'GPT-5', provider: 'codex', status: 'discovered', isActive: false, contextWindowTokens: 400_000 };

type Props = { children?: ReactNode; [key: string]: unknown };

/** Depth-first search of a host element tree returned by a hook-free component. */
function find(node: ReactNode, match: (el: ReactElement<Props>) => boolean): ReactElement<Props> | null {
  if (Array.isArray(node)) {
    for (const child of node) {
      const hit = find(child, match);
      if (hit) return hit;
    }
    return null;
  }
  if (!isValidElement<Props>(node)) return null;
  if (match(node)) return node;
  return find(node.props.children, match);
}

const fakeEvent = () => ({ stopPropagation: vi.fn(), preventDefault: vi.fn(), pointerType: 'mouse', button: 0 });

function row(overrides: Partial<Parameters<typeof ModelRow>[0]> = {}) {
  const props = { model: MODEL, active: false, selected: false, favorite: false, reasoning: false, onChoose: vi.fn(), onToggleFavorite: vi.fn(), ...overrides };
  return { props, tree: callComponent(ModelRow, props) };
}

describe('ModelRow', () => {
  it('toggles the favorite without choosing the model', () => {
    const { props, tree } = row();
    const star = find(tree, (el) => typeof el.props['aria-pressed'] === 'boolean');
    expect(star).not.toBeNull();
    const click = fakeEvent();
    (star!.props.onClick as (e: unknown) => void)(click);
    const down = fakeEvent();
    (star!.props.onPointerDown as (e: unknown) => void)(down);
    expect(props.onToggleFavorite).toHaveBeenCalledWith('codex/gpt-5-high');
    expect(click.stopPropagation).toHaveBeenCalled();
    expect(down.stopPropagation).toHaveBeenCalled();
    expect(props.onChoose).not.toHaveBeenCalled();
  });

  it('chooses the model when the row is clicked', () => {
    const { props, tree } = row();
    (tree.props.onClick as () => void)();
    expect(props.onChoose).toHaveBeenCalledWith('codex/gpt-5-high');
  });

  it('disables selection and displays the reason when disabledReason is set', () => {
    const { props, tree } = row({ disabledReason: 'Unlock folder to use' });
    (tree.props.onClick as () => void)();
    (tree.props.onPointerDown as (e: unknown) => void)(fakeEvent());
    expect(props.onChoose).not.toHaveBeenCalled();
    const html = renderToStaticMarkup(tree);
    expect(html).toContain('aria-disabled="true"');
    expect(html).toContain('data-disabled="true"');
    expect(html).toContain('Unlock folder to use');
    expect(html).toContain('cursor-not-allowed');
  });

  it('renders a filled star for favorites and none when favorites are unavailable', () => {
    expect(renderToStaticMarkup(row({ favorite: true }).tree)).toContain('fill-current');
    expect(renderToStaticMarkup(row({ favorite: true }).tree)).toContain('Unpin GPT-5 from favorites');
    expect(renderToStaticMarkup(row({ favorite: null }).tree)).not.toContain('lucide-star');
  });

  it('shows provider, short id and context in the meta line', () => {
    const html = renderToStaticMarkup(row({ showProvider: true, selected: true, reasoning: true }).tree);
    expect(html).toContain('Codex');
    expect(html).toContain('gpt-5-high');
    expect(html).toContain('400k');
    expect(html).toContain('Reasoning');
    expect(html).toContain('aria-selected="true"');
    expect(html).toContain('lucide-check');
  });
});

describe('OlderVersionsRow', () => {
  it('names the selected older model while collapsed and rotates when expanded', () => {
    const collapsed = renderToStaticMarkup(<OlderVersionsRow count={3} expanded={false} active={false} selectedLabel="Claude Opus 4.1" onToggle={vi.fn()} />);
    expect(collapsed).toContain('Older versions');
    expect(collapsed).toContain('Claude Opus 4.1');
    expect(collapsed).toContain('aria-expanded="false"');
    const expanded = renderToStaticMarkup(<OlderVersionsRow count={3} expanded active onToggle={vi.fn()} />);
    expect(expanded).toContain('rotate-90');
  });
});

describe('pressProps', () => {
  const ev = (pointerType?: string, button = 0) => ({ pointerType, button, preventDefault: () => {}, stopPropagation: () => {} });

  it('runs once on a mouse press and ignores the click that follows', () => {
    let calls = 0;
    const props = pressProps(() => (calls += 1));
    props.onPointerDown(ev('mouse'));
    props.onClick(ev());
    expect(calls).toBe(1);
  });

  it('runs on click for touch and keyboard activation', () => {
    let calls = 0;
    const props = pressProps(() => (calls += 1));
    props.onPointerDown(ev('touch'));
    expect(calls).toBe(0);
    vi.useFakeTimers();
    vi.setSystemTime(Date.now() + 5_000);
    props.onClick(ev());
    vi.useRealTimers();
    expect(calls).toBe(1);
  });

  it('ignores non-primary mouse buttons', () => {
    let calls = 0;
    pressProps(() => (calls += 1)).onPointerDown(ev('mouse', 2));
    expect(calls).toBe(0);
  });
});
