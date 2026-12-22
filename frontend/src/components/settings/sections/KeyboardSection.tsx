import { WORKSPACE_SHORTCUT_DOCS } from '../../../lib/keymap';
import { SectionHeader, SettingsGroup } from '../SettingsParts';

const isMac = typeof navigator !== 'undefined' && /mac/i.test(navigator.platform ?? '');

/** `Mod+K` -> `Cmd+K` on macOS, `Ctrl+K` elsewhere. */
export function formatKeys(keys: string, mac = isMac): string {
  return keys.replace('Mod', mac ? 'Cmd' : 'Ctrl');
}

export function KeyboardSection() {
  return (
    <div className="space-y-6">
      <SectionHeader title="Keyboard" description="Workspace shortcuts. Rebinding is not supported yet." />
      <SettingsGroup title="Workspace">
        {WORKSPACE_SHORTCUT_DOCS.map((s) => (
          <div key={s.id} className="flex items-center justify-between gap-3 px-4 py-2.5 transition-colors hover:bg-fg/[0.02] sm:px-5">
            <span className="text-[13.5px] text-fg">{s.label}</span>
            <kbd className="rounded-md bg-fg/[0.06] px-2 py-0.5 font-mono text-[11px] text-muted ring-1 ring-fg/[0.08]">{formatKeys(s.keys)}</kbd>
          </div>
        ))}
      </SettingsGroup>
    </div>
  );
}
