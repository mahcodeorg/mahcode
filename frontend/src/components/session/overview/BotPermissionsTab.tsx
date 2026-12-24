import type { BotPermissions } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import { PermissionSwitches } from '../../bots/PermissionSwitches';
import { defaultPermissions } from '../../bots/permissionState';
import { usePermissionList } from '../../bots/usePermissionList';
import { Notice, SectionHeader, SettingsGroup } from '../../settings/SettingsParts';

export interface BotPermissionsTabProps {
  api?: ApiClient;
  model?: string | null;
  folder?: string | null;
  value: BotPermissions | null;
  onChange: (next: BotPermissions) => void;
  disabled?: boolean;
}

/** Permissions page of a personal bot's settings. */
export function BotPermissionsTab({ api, model, folder, value, onChange, disabled }: BotPermissionsTabProps) {
  const list = usePermissionList(api, model);
  return (
    <>
      <SectionHeader
        title="Permissions"
        description="What this bot can do. Changes apply from the next message."
      />
      {folder ? (
        <p className="break-all text-[12px] text-muted">
          Its folder: <code className="text-fg">{folder}</code>
        </p>
      ) : null}
      {api ? (
        <SettingsGroup title="Allowed">
          <div className="px-1 sm:px-2">
            <PermissionSwitches
              items={list.items}
              value={value ?? defaultPermissions(list.items)}
              onChange={onChange}
              disabled={disabled}
              error={list.error}
            />
          </div>
        </SettingsGroup>
      ) : (
        <Notice>Permissions are unavailable in this context.</Notice>
      )}
    </>
  );
}
