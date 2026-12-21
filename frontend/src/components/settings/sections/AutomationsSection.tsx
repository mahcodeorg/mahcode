import { CalendarClock } from 'lucide-react';
import { Button } from '../../ui/primitives';
import { SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

export function AutomationsSection({ onOpen }: { onOpen?: () => void }) {
  return (
    <div className="space-y-6">
      <SectionHeader title="Automations" description="Scheduled prompts that run on their own." />
      <SettingsGroup title="Manage">
        <SettingRow title="Scheduled automations" hint="Create, edit and review runs of recurring prompts.">
          <Button variant="secondary" className="min-h-[34px] px-3 text-xs" disabled={!onOpen} onClick={onOpen}>
            <CalendarClock className="h-3.5 w-3.5" aria-hidden />
            <span>Open automations</span>
          </Button>
        </SettingRow>
      </SettingsGroup>
    </div>
  );
}
