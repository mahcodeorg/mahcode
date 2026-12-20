import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import sessionFixture from '../../test/fixtures/permissions/session.json';
import type { SessionPermissionInfo } from '../../api/permissions';
import { PermissionModePicker } from './PermissionModePicker';

const fixture = sessionFixture as SessionPermissionInfo;

describe('PermissionModePicker', () => {
  it('hides completely when permissionModes is absent or empty (older daemons)', () => {
    expect(
      renderToStaticMarkup(<PermissionModePicker value={null} onChange={() => {}} />),
    ).toBe('');
    expect(
      renderToStaticMarkup(<PermissionModePicker value={null} permissionModes={[]} onChange={() => {}} />),
    ).toBe('');
  });

  it('shows Default (Full access) with warning amber tint when value is null', () => {
    const html = renderToStaticMarkup(
      <PermissionModePicker
        value={fixture.permission_mode}
        effectiveMode={fixture.effective_permission_mode}
        permissionModes={fixture.permission_modes}
        onChange={() => {}}
      />,
    );
    expect(html).toContain('Default (Full access)');
    expect(html).toContain('text-warn');
    expect(html).toContain('lucide-shield-alert');
  });

  it('renders explicit mode label and icon for accept-edits and ask', () => {
    const acceptHtml = renderToStaticMarkup(
      <PermissionModePicker
        value="accept-edits"
        effectiveMode="full-access"
        permissionModes={fixture.permission_modes}
        onChange={() => {}}
      />,
    );
    expect(acceptHtml).toContain('Accept edits');
    expect(acceptHtml).toContain('lucide-file-pen-line');

    const askHtml = renderToStaticMarkup(
      <PermissionModePicker
        value="ask"
        effectiveMode="full-access"
        permissionModes={fixture.permission_modes}
        onChange={() => {}}
      />,
    );
    expect(askHtml).toContain('Ask for approval');
    expect(askHtml).toContain('lucide-hand');
  });
});
