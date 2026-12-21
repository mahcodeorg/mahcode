import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import checksFixture from '../../test/fixtures/gitReview/checks.json';
import diffFixture from '../../test/fixtures/gitReview/diff.json';
import notesFixture from '../../test/fixtures/gitReview/notes.json';
import prFixture from '../../test/fixtures/gitReview/pr.json';
import statusFixture from '../../test/fixtures/gitReview/status.json';
import type { ReviewNote } from '../../api/gitReview';
import { ChangesTab } from './ChangesTab';
import { ChecksTab, classifyCheckOutcome, formatFixChecksPrompt } from './ChecksTab';
import { NotesTab, formatNoteLineRange, formatNotesForAgent } from './NotesTab';

const NOTES = notesFixture as ReviewNote[];

describe('ChecksTab', () => {
  it('classifies check outcomes and formats Fix with agent prompt', () => {
    expect(classifyCheckOutcome(checksFixture[0]!)).toBe('pass');
    expect(classifyCheckOutcome(checksFixture[1]!)).toBe('fail');
    expect(classifyCheckOutcome(checksFixture[2]!)).toBe('pending');

    const prompt = formatFixChecksPrompt(prFixture, [checksFixture[1]!]);
    expect(prompt).toContain('PR #123');
    expect(prompt).toContain('frontend vitest (FAILURE)');
  });

  it('renders PR summary, check list, and Fix with agent button', () => {
    const html = renderToStaticMarkup(
      <ChecksTab
        workspaceId="ws-1"
        onSendToAgent={() => undefined}
        initialSnapshot={{ pr: prFixture, checks: checksFixture }}
      />,
    );
    expect(html).toContain('PR #123');
    expect(html).toContain('OPEN');
    expect(html).toContain('1 failing, 2 passing');
    expect(html).toContain('cargo test');
    expect(html).toContain('frontend vitest');
    expect(html).toContain('clippy');
    expect(html).toContain('Fix with agent');
  });

  it('renders empty state when no PR exists and 412 error state when gh is missing', () => {
    const emptyHtml = renderToStaticMarkup(
      <ChecksTab workspaceId="ws-1" initialSnapshot={{ pr: null, checks: [] }} />,
    );
    expect(emptyHtml).toContain('No pull request for this branch.');

    const errHtml = renderToStaticMarkup(
      <ChecksTab
        workspaceId="ws-1"
        initialSnapshot={{ error: 'GitHub CLI (gh) is not installed on the host.' }}
      />,
    );
    expect(errHtml).toContain('data-testid="checks-error"');
    expect(errHtml).toContain('GitHub CLI (gh) is not installed on the host.');
  });
});

describe('NotesTab', () => {
  it('formats note line ranges and agent prompt', () => {
    expect(formatNoteLineRange(NOTES[0]!)).toBe('40-44');
    expect(formatNoteLineRange(NOTES[1]!)).toBe('12');

    const formatted = formatNotesForAgent([NOTES[0]!]);
    expect(formatted).toContain('Review notes on the current changes:');
    expect(formatted).toContain('File: src/checkout/tax.ts');
    expect(formatted).toContain('Lines: 40-44');
    expect(formatted).toContain('VAT must be applied after the promo discount.');
  });

  it('renders notes list with delete buttons and Send N notes to agent', () => {
    const html = renderToStaticMarkup(
      <NotesTab
        workspaceId="ws-1"
        onSendToAgent={() => undefined}
        initialSnapshot={{ notes: NOTES }}
      />,
    );
    expect(html).toContain('2 notes');
    expect(html).toContain('src/checkout/tax.ts:40-44');
    expect(html).toContain('src/checkout/discount.ts:12');
    expect(html).toContain('Sent');
    expect(html).toContain('Delete note note-1');
    expect(html).toContain('Send 1 note to agent');
  });

  it('renders empty state when there are no notes', () => {
    const html = renderToStaticMarkup(
      <NotesTab workspaceId="ws-1" initialSnapshot={{ notes: [] }} />,
    );
    expect(html).toContain('data-testid="notes-empty"');
  });
});

describe('Diff gutter note popover & inline markers', () => {
  it('renders gutter + buttons, inline note markers, and Add note popover on diff lines', () => {
    const html = renderToStaticMarkup(
      <ChangesTab
        workspaceId="ws-1"
        initialSnapshot={{
          status: statusFixture,
          selected: { path: 'src/checkout/tax.ts', scope: 'unstaged' },
          diff: diffFixture,
          notes: [{ ...NOTES[0]!, line: 41, start_line: 40 }],
          noteDraft: { startLine: null, line: 40, body: 'Check rounding' },
        }}
      />,
    );
    expect(html).toContain('diff-gutter-add');
    expect(html).toContain('aria-label="Add note on line 40"');
    expect(html).toContain('data-testid="inline-note-note-1"');
    expect(html).toContain('VAT must be applied after the promo discount.');
    expect(html).toContain('data-testid="inline-note-popover"');
    expect(html).toContain('Add note for the agent');
    expect(html).toContain('Check rounding');
  });
});
