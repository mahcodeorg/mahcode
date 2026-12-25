// @vitest-environment happy-dom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { swipe, touch } from '../../testutil/touch';
import { WorkspaceView } from './WorkspaceView';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

let root: Root | null = null;
const opened = vi.fn();
const picked = vi.fn();

function Harness() {
  const [open, setOpen] = useState(false);
  return (
    <WorkspaceView
      desktop={false}
      sidebarOpen
      sidebarWidth={300}
      onResizeSidebar={() => undefined}
      drawerOpen={open}
      onOpenDrawer={() => {
        opened();
        setOpen(true);
      }}
      onCloseDrawer={() => setOpen(false)}
      rightPanelOpen={false}
      rightPanelWidth={0}
      statusBarVisible={false}
      title="t"
      connection="open"
      serverName="s"
      version="0"
      sessions={[]}
      activeWorkspace={null}
      sidebar={
        <div>
          <button type="button" draggable data-testid="row" onClick={picked}>
            Row
          </button>
        </div>
      }
      main={
        <div>
          <p data-testid="text">Transcript</p>
          <pre data-testid="code" style={{ overflowX: 'auto' }}>
            wide
          </pre>
          <textarea />
          <div data-no-drawer-swipe>
            <span data-testid="composer">composer</span>
          </div>
          <div role="tablist">
            <span data-testid="tab">tab</span>
          </div>
          <div style={{ touchAction: 'none' }}>
            <span data-testid="terminal">terminal</span>
          </div>
          <div role="slider" tabIndex={0} data-testid="slider" />
          <div role="dialog">
            <span data-testid="dialog">dialog</span>
          </div>
        </div>
      }
      rightPanel={null}
      onToggleSidebar={() => undefined}
      onToggleRightPanel={() => undefined}
      onOpenPalette={() => undefined}
    />
  );
}

beforeEach(() => {
  opened.mockClear();
  picked.mockClear();
  const container = document.body.appendChild(document.createElement('div'));
  root = createRoot(container);
  act(() => root!.render(<Harness />));
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
  window.getSelection()?.removeAllRanges();
  vi.useRealTimers();
});

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const id = (name: string) => q(`[data-testid="${name}"]`);
const panel = () => q('aside');
const isOpen = () => !panel().hasAttribute('inert');
const openIt = () => swipe(id('text'), [60, 300], [300, 305]);

describe('sidebar swipe', () => {
  it('follows the finger with real content, then opens', () => {
    expect(id('row')).toBeNull();
    touch(id('text'), 'touchstart', 60, 300, 0);
    touch(id('text'), 'touchmove', 90, 302, 60);
    expect(id('row')).not.toBeNull();
    expect(panel().style.transform).toBe('translateX(-90%)');
    touch(id('text'), 'touchmove', 300, 302, 120);
    touch(id('text'), 'touchend', 300, 302, 600);
    expect(isOpen()).toBe(true);
    expect(panel().style.transform).toBe('');
  });

  it('keeps the content until it has slid out', () => {
    vi.useFakeTimers();
    openIt();
    swipe(q('button[aria-label="Close menu"]'), [350, 300], [80, 300]);
    expect(isOpen()).toBe(false);
    expect(id('row')).not.toBeNull();
    act(() => void vi.advanceTimersByTime(300));
    expect(id('row')).toBeNull();
  });

  it('closes from a row without also choosing it', () => {
    openIt();
    swipe(id('row'), [280, 200], [40, 205]);
    expect(isOpen()).toBe(false);
    act(() => id('row').click());
    expect(picked).not.toHaveBeenCalled();
    // The next real tap works.
    openIt();
    touch(id('row'), 'touchstart', 200, 200);
    touch(id('row'), 'touchend', 200, 200);
    act(() => id('row').click());
    expect(picked).toHaveBeenCalledOnce();
  });

  it('leaves a tap and a vertical scroll to the list', () => {
    openIt();
    touch(id('row'), 'touchstart', 200, 400, 0);
    const move = touch(id('row'), 'touchmove', 196, 340, 60);
    touch(id('row'), 'touchmove', 100, 200, 120);
    touch(id('row'), 'touchend', 100, 200, 180);
    expect(move.defaultPrevented).toBe(false);
    expect(isOpen()).toBe(true);
    act(() => id('row').click());
    expect(picked).toHaveBeenCalledOnce();
  });

  it('gives a held finger to long press and drag and drop', () => {
    openIt();
    touch(id('row'), 'touchstart', 280, 200, 0);
    touch(id('row'), 'touchmove', 100, 200, 700);
    touch(id('row'), 'touchend', 100, 200, 800);
    expect(isOpen()).toBe(true);
    for (const taken of ['contextmenu', 'dragstart']) {
      touch(id('row'), 'touchstart', 280, 200, 0);
      touch(id('row'), 'touchmove', 200, 200, 60);
      act(() => void id('row').dispatchEvent(new Event(taken, { bubbles: true })));
      touch(id('row'), 'touchmove', 40, 200, 120);
      touch(id('row'), 'touchend', 40, 200, 180);
      expect(isOpen()).toBe(true);
      expect(panel().style.transform).toBe('');
    }
  });

  it('puts the drawer back when a second finger lands', () => {
    touch(id('text'), 'touchstart', 60, 300, 0);
    touch(id('text'), 'touchmove', 200, 300, 60);
    touch(id('text'), 'touchstart', 200, 300, 90, 2);
    expect(panel().style.transform).toBe('');
    expect(isOpen()).toBe(false);
  });

  it('only starts in the left half', () => {
    swipe(id('text'), [window.innerWidth * 0.7, 300], [window.innerWidth, 300]);
    expect(opened).not.toHaveBeenCalled();
  });

  it.each(['composer', 'tab', 'terminal', 'slider', 'dialog', 'textarea'])('does not start on the %s', (name) => {
    swipe(name === 'textarea' ? q('textarea') : id(name), [60, 300], [300, 300]);
    expect(opened).not.toHaveBeenCalled();
  });

  it('does not start on sideways-scrolling content, even at its start', () => {
    Object.defineProperties(id('code'), { scrollWidth: { value: 900 }, clientWidth: { value: 300 } });
    swipe(id('code'), [60, 300], [300, 300]);
    expect(opened).not.toHaveBeenCalled();
  });

  it('does not start while text is selected', () => {
    const range = document.createRange();
    range.selectNodeContents(id('text'));
    window.getSelection()!.addRange(range);
    openIt();
    expect(opened).not.toHaveBeenCalled();
  });
});
