import type { SidebarGroupBy, SidebarSort } from '../../../api/uiState';
import { updateAppSettings, useAppSettings, type FontSizePreference, type ThemePreference } from '../../../store/appSettings';
import { Segmented } from '../../ui/Segmented';
import { Switch } from '../../ui/Switch';
import { SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';
import type { UiPrefsAccess } from '../settingsTypes';

const THEME_OPTIONS: { id: ThemePreference; label: string }[] = [
  { id: 'system', label: 'System' },
  { id: 'light', label: 'Light' },
  { id: 'dark', label: 'Dark' },
];

const FONT_SIZE_OPTIONS: { id: FontSizePreference; label: string }[] = [
  { id: 'compact', label: 'Compact' },
  { id: 'default', label: 'Default' },
  { id: 'large', label: 'Large' },
];

const GROUP_BY_OPTIONS: { id: SidebarGroupBy; label: string }[] = [
  { id: 'project', label: 'Project' },
  { id: 'status', label: 'Status' },
  { id: 'none', label: 'None' },
];

const SORT_OPTIONS: { id: SidebarSort; label: string }[] = [
  { id: 'manual', label: 'Manual' },
  { id: 'name', label: 'Name' },
  { id: 'recent', label: 'Recent (rows move)' },
];

export function AppearanceSection({ ui }: { ui?: UiPrefsAccess }) {
  const settings = useAppSettings();
  const sidebar = ui?.prefs.sidebar;
  const panels = ui?.prefs.panels;
  return (
    <div className="space-y-6">
      <SectionHeader title="Appearance" description="Theme, text scale and how the sidebar and panels are laid out." />

      <SettingsGroup title="Display">
        <SettingRow title="Theme" hint="Follow your OS or pin light or dark.">
          <Segmented label="Theme" options={THEME_OPTIONS} value={settings.theme} onChange={(theme) => updateAppSettings({ theme })} />
        </SettingRow>
        <SettingRow title="Text size" hint="Adjusts interface and transcript scale.">
          <Segmented label="Text size" options={FONT_SIZE_OPTIONS} value={settings.fontSize} onChange={(fontSize) => updateAppSettings({ fontSize })} />
        </SettingRow>
      </SettingsGroup>

      {ui && sidebar && panels && (
        <>
          <SettingsGroup title="Sidebar">
            <SettingRow title="Group by" hint="How sessions are organised in the tree.">
              <Segmented label="Group by" options={GROUP_BY_OPTIONS} value={sidebar.group_by} onChange={(group_by) => ui.update({ prefs: { sidebar: { group_by } } })} />
            </SettingRow>
            <SettingRow title="Sort" hint="Order of workspaces and sessions. Only Recent moves them as you work.">
              <Segmented label="Sort" options={SORT_OPTIONS} value={sidebar.sort} onChange={(sort) => ui.update({ prefs: { sidebar: { sort } } })} />
            </SettingRow>
            <SettingRow title="Show archived" hint="Include archived sessions in the tree.">
              <Switch label="Show archived" checked={sidebar.show_archived} onChange={(show_archived) => ui.update({ prefs: { sidebar: { show_archived } } })} />
            </SettingRow>
            <SettingRow title="Show external worktrees" hint="List worktrees created outside mahcode.">
              <Switch
                label="Show external worktrees"
                checked={sidebar.show_external_worktrees}
                onChange={(show_external_worktrees) => ui.update({ prefs: { sidebar: { show_external_worktrees } } })}
              />
            </SettingRow>
            <SettingRow title="Show empty primary workspace" hint="Keep a project's main workspace visible when it has no sessions.">
              <Switch
                label="Show empty primary workspace"
                checked={sidebar.show_empty_primary}
                onChange={(show_empty_primary) => ui.update({ prefs: { sidebar: { show_empty_primary } } })}
              />
            </SettingRow>
            <SettingRow title="Show model names" hint="Display each session's model in the tree.">
              <Switch label="Show model names" checked={sidebar.show_models} onChange={(show_models) => ui.update({ prefs: { sidebar: { show_models } } })} />
            </SettingRow>
          </SettingsGroup>

          <SettingsGroup title="Panels">
            <SettingRow title="Sidebar open" hint="Also toggled with Mod+B.">
              <Switch label="Sidebar open" checked={panels.sidebar_open} onChange={(sidebar_open) => ui.update({ prefs: { panels: { sidebar_open } } })} />
            </SettingRow>
            <SettingRow title="Right panel open" hint="Changes, checks and notes. Also toggled with Mod+L.">
              <Switch
                label="Right panel open"
                checked={panels.right_panel_open}
                onChange={(right_panel_open) => ui.update({ prefs: { panels: { right_panel_open } } })}
              />
            </SettingRow>
          </SettingsGroup>
        </>
      )}
    </div>
  );
}
