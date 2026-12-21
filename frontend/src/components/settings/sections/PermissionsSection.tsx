import { DEFAULT_PERMISSION_MODE, PERMISSION_MODE_LABELS, type PermissionMode } from '../../../api/permissions';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

const DESCRIPTIONS: Record<PermissionMode, string> = {
  ask: 'The agent asks before editing files or running commands.',
  'accept-edits': 'File edits are applied automatically; commands still ask.',
  'full-access': 'The agent edits files and runs commands without asking.',
};

export function PermissionsSection() {
  return (
    <div className="space-y-6">
      <SectionHeader title="Permissions" description="How much freedom agents have in a session." />
      <SettingsGroup title="Permission modes">
        {(Object.keys(PERMISSION_MODE_LABELS) as PermissionMode[]).map((mode) => (
          <SettingRow key={mode} title={PERMISSION_MODE_LABELS[mode]} hint={DESCRIPTIONS[mode]}>
            {mode === DEFAULT_PERMISSION_MODE && (
              <span className="rounded-md bg-raised px-1.5 py-0.5 text-[11px] text-muted">default</span>
            )}
          </SettingRow>
        ))}
      </SettingsGroup>
      <Notice>
        The mode is chosen per session from the composer. The daemon stores a global default, but it cannot be changed
        from the app yet.
      </Notice>
    </div>
  );
}
