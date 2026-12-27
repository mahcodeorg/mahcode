import { requestSetup } from '../../../lib/openSetup';
import { sendKeys } from '../../../lib/keyNames';
import { updateAppSettings, useAppSettings } from '../../../store/appSettings';
import { Button } from '../../ui/primitives';
import { Segmented } from '../../ui/Segmented';
import { STATUS_BAR_ITEMS, isItemVisible, toggleItem } from '../../shell/statusBarItems';
import { Switch } from '../../ui/Switch';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';
import type { UiPrefsAccess } from '../settingsTypes';

const SEND_KEY_OPTIONS: { id: 'enter' | 'mod-enter'; label: string }[] = [
  { id: 'enter', label: 'Enter' },
  { id: 'mod-enter', label: sendKeys() },
];

export function GeneralSection({ ui }: { ui?: UiPrefsAccess }) {
  const settings = useAppSettings();
  const panels = ui?.prefs.panels;
  return (
    <div className="space-y-6">
      <SectionHeader title="General" description="Composer behavior, message delivery and the status bar." />

      <SettingsGroup title="Input Box">
        <SettingRow title="Send message" hint="Choose which key sends a message in the chat composer.">
          <Segmented
            label="Send message"
            options={SEND_KEY_OPTIONS}
            value={settings.sendOnEnter ? 'enter' : 'mod-enter'}
            onChange={(value) => updateAppSettings({ sendOnEnter: value === 'enter' })}
          />
        </SettingRow>
      </SettingsGroup>

      <SettingsGroup title="First steps">
        <SettingRow title="Set up mahcode" hint="Choose your AI and the utility models, and make a bot.">
          <Button onClick={requestSetup}>Open</Button>
        </SettingRow>
      </SettingsGroup>

      {ui && panels ? (
        <SettingsGroup title="Status bar">
          <SettingRow title="Show status bar" hint="The strip along the bottom with host, quota and git info.">
            <Switch
              label="Show status bar"
              checked={panels.status_bar_visible}
              onChange={(status_bar_visible) => ui.update({ prefs: { panels: { status_bar_visible } } })}
            />
          </SettingRow>
          {panels.status_bar_visible &&
            STATUS_BAR_ITEMS.map((item) => (
              <SettingRow key={item.id} title={item.label}>
                <Switch
                  label={item.label}
                  checked={isItemVisible(panels.status_bar_hidden, item.id)}
                  onChange={() => ui.update({ prefs: { panels: { status_bar_hidden: toggleItem(panels.status_bar_hidden, item.id) } } })}
                />
              </SettingRow>
            ))}
        </SettingsGroup>
      ) : (
        <Notice>Status bar options are synced from the daemon and appear once connected.</Notice>
      )}
    </div>
  );
}
