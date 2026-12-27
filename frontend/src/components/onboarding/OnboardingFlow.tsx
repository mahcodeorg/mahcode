// The first-launch flow: your AI, the utility models, your first bot.

import { useServerOs } from '../../lib/useServerOs';
import { ArrowLeft } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { BotView, CreateBotRequest, CreatePersonalBotRequest } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import {
  connectEngine,
  getEngineConnectStatus,
  submitEngineCode,
  type EngineConnectView,
} from '../../api/engines';
import {
  checkModel,
  createFirstProject,
  getOnboardingSetup,
  saveOnboarding,
  type CliEngineId,
  type OnboardingSetup,
} from '../../api/onboarding';
import { getUtilityModels, putUtilityModels, type UtilityModels } from '../../api/utilityModels';
import type { ModelInfo } from '../../api/types';
import { browserStore } from '../../store/servers';
import { MahcodeLogo } from '../ui/MahcodeLogo';
import { Button, Spinner } from '../ui/primitives';
import { AiStep } from './AiStep';
import { BotStep } from './BotStep';
import { recordsText } from '../utility/utilityNotes';
import type { CheckState } from '../utility/UtilityPanel';
import { UtilityStep } from './UtilityStep';
import { choices, defaultChoice, defaultModelFor, folderSlug, loadDraft, saveDraft, type Choice, type Draft } from './setupModel';

const TITLES = ['Your AI', 'Utility models', 'Your first bot'];
/** Model discovery can be slow right after mahcode starts. */
const RELOOK_MS = 4000;
const RELOOK_TIMES = 8;

export interface OnboardingFlowProps {
  api: ApiClient;
  serverId: string;
  createBot: (projectId: string, body: CreateBotRequest) => Promise<BotView>;
  createPersonalBot: (body: CreatePersonalBotRequest) => Promise<BotView>;
  /** The bot exists: close the flow and open its chat. */
  onCreated: (bot: BotView) => void;
  onSkip: () => void;
}

export function OnboardingFlow({ api, serverId, createBot, createPersonalBot, onCreated, onSkip }: OnboardingFlowProps) {
  const client = useMemo(() => api.workspaceClient(), [api]);
  const os = useServerOs(api);
  const store = useMemo(() => browserStore(), []);
  const [draft, setDraft] = useState<Draft>(() => loadDraft(store, serverId));
  const change = useCallback((patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch })), []);
  useEffect(() => saveDraft(store, serverId, draft), [store, serverId, draft]);

  const [setup, setSetup] = useState<OnboardingSetup | null>(null);
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [saved, setSaved] = useState<UtilityModels | null>(null);
  const [loadError, setLoadError] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [looks, setLooks] = useState(0);
  const [checks, setChecks] = useState<Record<string, CheckState>>({});
  const [connecting, setConnecting] = useState<Partial<Record<CliEngineId, EngineConnectView>>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const asked = useRef(new Set<string>());
  const checkGenRef = useRef(0);
  const connectTimers = useRef<Partial<Record<CliEngineId, ReturnType<typeof setTimeout>>>>({});
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    const timers = connectTimers.current;
    return () => {
      alive.current = false;
      for (const t of Object.values(timers)) clearTimeout(t);
    };
  }, []);

  const load = useCallback(async () => {
    try {
      const [next, list, utility] = await Promise.all([
        getOnboardingSetup(client),
        api.listModels(),
        getUtilityModels(client),
      ]);
      if (!alive.current) return;
      setSetup(next);
      setSaved(utility);
      setModels(list);
      setLoadError(false);
    } catch {
      if (alive.current) setLoadError(true);
    }
  }, [api, client]);
  useEffect(() => void load(), [load]);

  const all = useMemo(() => (setup ? choices(setup, models) : []), [setup, models]);
  const waiting = all.some((c) => c.id !== 'api' && c.id !== 'free' && (c.status === 'ready' || c.status === 'installed') && !c.models.length);
  useEffect(() => {
    if (!waiting || looks >= RELOOK_TIMES) return;
    const timer = setTimeout(() => {
      setLooks((n) => n + 1);
      void load();
    }, RELOOK_MS);
    return () => clearTimeout(timer);
  }, [waiting, looks, load]);

  const refresh = async () => {
    setRefreshing(true);
    setLooks(0);
    checkGenRef.current += 1;
    asked.current.clear();
    setChecks({});
    await api.refreshModels().catch(() => undefined);
    await load();
    if (alive.current) setRefreshing(false);
  };

  const pollConnect = (engine: CliEngineId) => {
    clearTimeout(connectTimers.current[engine]);
    connectTimers.current[engine] = setTimeout(async () => {
      if (!alive.current) return;
      try {
        const view = await getEngineConnectStatus(client, engine);
        if (!alive.current) return;
        setConnecting((prev) => ({ ...prev, [engine]: view }));
        if (view.phase === 'installing' || view.phase === 'signing_in') {
          pollConnect(engine);
        } else if (view.phase === 'connected') {
          await refresh();
          if (alive.current) change({ choice: engine });
        }
      } catch {
        if (alive.current) {
          setConnecting((prev) => ({
            ...prev,
            [engine]: { engine, phase: 'failed', message: 'Lost connection while signing in.' },
          }));
        }
      }
    }, 1500);
  };

  const handleConnect = (engine: CliEngineId) => {
    setConnecting((prev) => ({
      ...prev,
      [engine]: { engine, phase: 'signing_in', message: 'Starting…' },
    }));
    connectEngine(client, engine).then(
      (view) => {
        if (!alive.current) return;
        setConnecting((prev) => ({ ...prev, [engine]: view }));
        if (view.phase === 'connected') {
          void refresh().then(() => alive.current && change({ choice: engine }));
        } else if (view.phase === 'installing' || view.phase === 'signing_in') {
          pollConnect(engine);
        }
      },
      (err: unknown) => {
        if (!alive.current) return;
        setConnecting((prev) => ({
          ...prev,
          [engine]: {
            engine,
            phase: 'failed',
            message: err instanceof Error ? err.message : 'Could not start connection.',
          },
        }));
      },
    );
  };

  // Settle what is picked once the facts are known, keeping the person's own picks.
  const current = all.find((c) => c.id === draft.choice && c.usable);
  const choiceId = current?.id ?? defaultChoice(all);
  const choice = all.find((c) => c.id === choiceId);
  const model = choice && setup ? (choice.models.some((m) => m.id === draft.model) ? draft.model : defaultModelFor(choice, setup)) : null;
  const general =
    draft.general === undefined
      ? (saved?.general ?? (!saved?.general_off ? (setup?.free_models[0] ?? null) : null))
      : draft.general;
  const wantedPrivate = draft.private === undefined ? (saved?.private ?? null) : draft.private;
  // A recording model is never carried into Private, even one saved earlier.
  const pickedPrivate = wantedPrivate && recordsText(wantedPrivate) ? null : wantedPrivate;
  const privateModel = draft.same && general && !recordsText(general) ? general : pickedPrivate;

  // Ask each shown model for one word, so a dead or unreachable one is seen.
  useEffect(() => {
    if (draft.step !== 1) return;
    const gen = checkGenRef.current;
    for (const id of [general, privateModel]) {
      if (!id || asked.current.has(id)) continue;
      asked.current.add(id);
      const set = (state: CheckState) =>
        alive.current && checkGenRef.current === gen && setChecks((c) => ({ ...c, [id]: state }));
      set('checking');
      checkModel(client, id).then(
        (result) => set(result.ok ? 'ok' : 'failed'),
        () => set('failed'),
      );
    }
  }, [client, draft.step, general, privateModel]);

  useEffect(() => {
    heading.current?.focus();
  }, [draft.step]);

  const go = (step: number) => {
    setError(null);
    change({ step, choice: choiceId, model });
  };

  const saveUtility = async () => {
    setBusy(true);
    setError(null);
    try {
      const personal = privateModel && draft.personalPrivate ? 'private' : 'general';
      setSaved(await putUtilityModels(client, { general, private: privateModel, new_personal_bots: personal }));
      change({ step: 2 });
    } catch (e) {
      setError(`Could not save that choice. ${message(e)}`);
    } finally {
      setBusy(false);
    }
  };

  const canCreate = draft.name.trim() !== '' && (draft.personal || draft.folder === 'new' || draft.path.trim() !== '');

  const create = async () => {
    if (!canCreate || busy) return;
    setBusy(true);
    setError(null);
    const purpose = draft.purpose.trim();
    const request: CreatePersonalBotRequest = {
      name: draft.name.trim(),
      icon: draft.icon,
      color: 'purple',
      ...(purpose ? { description: purpose, instructions: purpose } : {}),
      ...(model ? { model } : {}),
    };
    try {
      let bot: BotView;
      if (draft.personal) {
        bot = await createPersonalBot(request);
      } else {
        const path = draft.folder === 'existing' ? draft.path.trim() : undefined;
        // A second try after a failure must not make a second folder for the same name.
        const key = path ?? `new:${folderSlug(request.name)}`;
        let projectId = draft.project?.key === key ? draft.project.id : null;
        if (!projectId) {
          const { project } = await createFirstProject(client, { name: path ? '' : request.name, path });
          projectId = project.id;
          change({ project: { key, id: projectId } });
        }
        bot = await createBot(projectId, request);
      }
      await saveOnboarding(client, 'completed').catch(() => undefined);
      alive.current = false;
      saveDraft(store, serverId, null);
      onCreated(bot);
    } catch (e) {
      if (!alive.current) return;
      // The remembered project may be gone; look it up again next time.
      if (/project not found|project_not_found/i.test(message(e))) change({ project: null });
      setError(`Could not create the bot. ${message(e)} Your choices are kept; try again.`);
      setBusy(false);
    }
  };

  const skip = () => {
    void saveOnboarding(client, 'skipped').catch(() => undefined);
    saveDraft(store, serverId, null);
    onSkip();
  };

  const step = Math.min(Math.max(draft.step, 0), 2);
  return (
    <div className="app-shell flex flex-col bg-bg text-fg">
      <header className="pt-safe flex items-center gap-3 px-4 py-2">
        <MahcodeLogo size={28} />
        <p className="text-sm text-muted">
          Step {step + 1} of {TITLES.length}
        </p>
        <Button variant="ghost" className="ml-auto" onClick={skip} disabled={busy}>
          Skip
        </Button>
      </header>
      <main className="scroll-thin min-h-0 flex-1 overflow-y-auto">
        <form
          className={`mahcode-hero-enter mx-auto flex min-h-full w-full flex-col justify-center px-4 py-3 motion-reduce:animate-none ${
            step === 1 ? 'max-w-4xl' : 'max-w-xl'
          }`}
          aria-labelledby="setup-title"
          onSubmit={(e) => {
            e.preventDefault();
            if (step === 2) void create();
          }}
        >
          <h1 id="setup-title" ref={heading} tabIndex={-1} className="mb-3 text-xl font-semibold tracking-tight focus:outline-none">
            {TITLES[step]}
          </h1>
          {!setup && !loadError && (
            <p role="status" className="flex items-center gap-2 text-sm text-muted">
              <Spinner className="motion-reduce:animate-none" /> Looking at what this computer has…
            </p>
          )}
          {!setup && loadError && (
            <div role="alert" className="space-y-2 text-sm">
              <p className="text-muted">Couldn’t reach mahcode. Check the connection and try again.</p>
              <Button onClick={() => void load()}>Try again</Button>
            </div>
          )}
          {setup && step === 0 && (
            <>
              <p className="mb-2 text-sm text-muted">
                Pick what your bot runs on. Claude Code, Codex, and Antigravity use their CLI tools (not the desktop apps) — click Connect to install and sign in.
              </p>
              <AiStep
                choices={all}
                selected={choiceId}
                model={model}
                looking={refreshing || (waiting && looks < RELOOK_TIMES)}
                connecting={connecting}
                onSelect={(next: Choice) => change({ choice: next.id, model: defaultModelFor(next, setup) })}
                onModel={(id) => change({ model: id })}
                onRefresh={() => void refresh()}
                onConnect={handleConnect}
                onCode={async (engine, code) => {
                  const view = await submitEngineCode(client, engine, code);
                  if (alive.current) setConnecting((prev) => ({ ...prev, [engine]: view }));
                }}
              />
            </>
          )}
          {setup && step === 1 && (
            <UtilityStep
              general={general}
              privateModel={privateModel}
              same={draft.same}
              personalPrivate={draft.personalPrivate}
              defaultModel={saved && !saved.general && !saved.general_off ? setup.default_model : null}
              free={setup.free_models}
              models={models}
              check={(id) => checks[id]}
              onGeneral={(id) => change({ general: id })}
              onPrivate={(id) => change({ private: id })}
              onSame={(same) => change({ same })}
              onPersonalPrivate={(personalPrivate) => change({ personalPrivate })}
            />
          )}
          {setup && step === 2 && <BotStep os={os} client={client} draft={draft} onChange={change} />}
          {error && (
            <p role="alert" className="mt-3 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger">
              {error}
            </p>
          )}
          {setup && (
            <div className="mt-4 flex flex-wrap items-center gap-2">
              {step > 0 && (
                <Button variant="ghost" onClick={() => go(step - 1)} disabled={busy}>
                  <ArrowLeft className="h-4 w-4" aria-hidden /> Back
                </Button>
              )}
              {/* On a phone it takes its own row, so Back and Create stay together. */}
              {step === 2 && (
                <Button
                  variant="ghost"
                  className="order-first w-full text-xs sm:order-none sm:w-auto"
                  onClick={() => change({ personal: !draft.personal })}
                  disabled={busy}
                >
                  {draft.personal ? 'Make a project bot instead' : 'Make a personal bot instead'}
                </Button>
              )}
              <div className="ml-auto flex items-center gap-2">
                {step === 0 && (
                  <Button variant="primary" onClick={() => go(1)} disabled={!model}>
                    Continue
                  </Button>
                )}
                {step === 1 && (
                  <>
                    <Button variant="ghost" onClick={() => change({ step: 2 })} disabled={busy}>
                      Decide later
                    </Button>
                    <Button
                      variant="primary"
                      onClick={() => void saveUtility()}
                      disabled={busy || (!general && !privateModel)}
                    >
                      {busy && <Spinner />} Continue
                    </Button>
                  </>
                )}
                {step === 2 && (
                  <Button variant="primary" type="submit" disabled={!canCreate || busy}>
                    {busy && <Spinner />} Create
                  </Button>
                )}
              </div>
            </div>
          )}
        </form>
      </main>
    </div>
  );
}

function message(e: unknown): string {
  return ((e as Error).message || '').replace(/^\d+ (bad request: )?/, '').replace(/\.?$/, '.');
}
