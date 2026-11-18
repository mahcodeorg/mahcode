const MAX_HISTORY = 100;

export interface HistoryNavState {
  index: number | null;
  draft: string;
}

export function loadDraft(draftKey: string): string {
  try {
    return localStorage.getItem(draftKey) ?? sessionStorage.getItem(draftKey) ?? '';
  } catch {
    return '';
  }
}

export function saveDraft(draftKey: string, text: string): void {
  try {
    if (text) localStorage.setItem(draftKey, text);
    else localStorage.removeItem(draftKey);
    sessionStorage.removeItem(draftKey);
  } catch {
    /* ignore */
  }
}

export function loadPromptHistory(historyKey: string): string[] {
  try {
    const raw = localStorage.getItem(historyKey);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

export function pushPromptHistory(historyKey: string, prompt: string): string[] {
  const trimmed = prompt.trim();
  const prev = loadPromptHistory(historyKey);
  if (!trimmed) return prev;
  const next = prev[prev.length - 1] === trimmed ? prev : [...prev, trimmed].slice(-MAX_HISTORY);
  try {
    localStorage.setItem(historyKey, JSON.stringify(next));
  } catch {
    /* ignore */
  }
  return next;
}

export function stepHistoryUp(
  history: readonly string[],
  nav: HistoryNavState,
  currentText: string,
): { nextText: string; nextNav: HistoryNavState } | null {
  if (history.length === 0) return null;
  const draft = nav.index === null ? currentText : nav.draft;
  const idx = nav.index === null ? history.length - 1 : Math.max(0, nav.index - 1);
  return {
    nextText: history[idx] ?? '',
    nextNav: { index: idx, draft },
  };
}

export function stepHistoryDown(
  history: readonly string[],
  nav: HistoryNavState,
): { nextText: string; nextNav: HistoryNavState } | null {
  if (nav.index === null) return null;
  if (nav.index + 1 < history.length) {
    const idx = nav.index + 1;
    return {
      nextText: history[idx] ?? '',
      nextNav: { index: idx, draft: nav.draft },
    };
  }
  return {
    nextText: nav.draft,
    nextNav: { index: null, draft: '' },
  };
}
