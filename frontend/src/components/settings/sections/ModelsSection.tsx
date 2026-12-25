import { Search } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { ApiClient } from '../../../api/http';
import type { ModelInfo } from '../../../api/types';
import { filterModels, groupModelsByProvider } from '../modelsGroup';
import { Notice, SectionHeader } from '../SettingsParts';
import { UtilityModelsCard } from './UtilityModelsSection';

export function ModelsSection({ api, models = [] }: { api?: ApiClient; models?: ModelInfo[] }) {
  const [query, setQuery] = useState('');
  const groups = useMemo(() => groupModelsByProvider(filterModels(models, query)), [models, query]);
  return (
    <div className="space-y-6">
      <SectionHeader
        title="Models & providers"
        description="Providers and models the daemon can use. Configure API keys and providers in the daemon config or the mahcode CLI."
      />
      <UtilityModelsCard api={api} models={models} />
      <div className="relative">
        <Search className="pointer-events-none absolute inset-y-0 left-2.5 my-auto h-3.5 w-3.5 text-muted" aria-hidden />
        <input
          type="search"
          aria-label="Search models"
          placeholder="Search models…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          className="min-h-[34px] w-full rounded-xl bg-fg/[0.05] pr-2.5 pl-8 text-xs text-fg ring-1 ring-transparent transition-colors placeholder:text-faint focus:bg-fg/[0.07] focus:ring-accent/40 focus:outline-none"
        />
      </div>
      {groups.length === 0 ? (
        <Notice>{models.length === 0 ? 'No models reported by the daemon.' : 'No models match.'}</Notice>
      ) : (
        groups.map((group) => (
          <section key={group.provider} className="space-y-2" aria-label={group.provider}>
            <div className="flex items-center gap-2 text-xs">
              <h3 className="font-medium text-fg">{group.provider}</h3>
              <span className="rounded-full bg-raised px-1.5 py-0.5 text-[11px] text-muted">{group.models.length}</span>
              <span className="text-faint">{group.configured} configured</span>
            </div>
            <div className="overflow-hidden rounded-2xl bg-fg/[0.028] ring-1 ring-fg/[0.055] divide-y divide-fg/[0.055]">
              {group.models.map((model) => (
                <div key={model.id} className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 transition-colors hover:bg-fg/[0.02] sm:px-5">
                  <div className="min-w-0">
                    <div className="truncate text-sm text-fg max-md:whitespace-normal max-md:break-words">{model.name}</div>
                    <div className="truncate font-mono text-[11px] text-muted max-md:whitespace-normal max-md:break-all">{model.id}</div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5 text-[11px] text-muted">
                    {model.reasoning && <span className="rounded-md bg-raised px-1.5 py-0.5">reasoning</span>}
                    {model.contextWindowTokens ? <span>{Math.round(model.contextWindowTokens / 1000)}k ctx</span> : null}
                    {model.isActive && <span className="rounded-md bg-accent/15 px-1.5 py-0.5 font-medium text-accent">active</span>}
                    <span className="rounded-md bg-fg/[0.05] px-1.5 py-0.5 ring-1 ring-fg/[0.06]">{model.status}</span>
                  </div>
                </div>
              ))}
            </div>
          </section>
        ))
      )}
    </div>
  );
}
