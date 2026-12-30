import { useCallback, useEffect, useRef, useState } from "react";
import type { ApiClient } from "../../../api/http";
import {
  DEFAULT_REFLECTION_SETTINGS,
  type CreateMemoryInput,
  type MemoryRecord,
  type ReflectionRunRecord,
  type ReflectionSettings,
} from "../../../api/memoryTypes";
import type { ModelInfo, ProjectRecord } from "../../../api/types";
import type { MahcodeSocket } from "../../../api/ws";
import { toast } from "../../ui/Toast";
import { MemoriesSection } from "./MemoriesSection";
import {
  addMemory,
  buildMemoriesQuery,
  DEFAULT_MEMORIES_FILTER,
  editMemoryContent,
  hasRunningReflection,
  isSettingsDirty,
  loadReflectionState,
  memoryErrorMessage,
  reflectionEventOf,
  rejectMemory,
  RUNS_FETCH_LIMIT,
  removeMemory,
  saveReflectionSettings,
  togglePinMemory,
  triggerReflectionNow,
  type MemoriesFilterState,
} from "./memoryState";
import { ReflectionSection } from "./ReflectionSection";
import { Segmented } from "../../ui/Segmented";

type MemorySubTab = "reflection" | "memories";
const SUB_TABS: { id: MemorySubTab; label: string }[] = [
  { id: "reflection", label: "Self-reflection" },
  { id: "memories", label: "Memories" },
];

export interface MemoryTabProps {
  api?: ApiClient;
  socket?: MahcodeSocket;
  models?: ModelInfo[];
  projects?: ProjectRecord[];
}

export function MemoryTab({
  api,
  socket,
  models = [],
  projects = [],
}: MemoryTabProps) {
  const [sub, setSub] = useState<MemorySubTab>("reflection");
  const [saved, setSaved] = useState<ReflectionSettings>(
    DEFAULT_REFLECTION_SETTINGS,
  );
  const [draft, setDraft] = useState<ReflectionSettings>(
    DEFAULT_REFLECTION_SETTINGS,
  );
  const [runs, setRuns] = useState<ReflectionRunRecord[]>([]);
  const [reflectionLoading, setReflectionLoading] = useState(Boolean(api));
  const [reflectionLoaded, setReflectionLoaded] = useState(false);
  const [saving, setSaving] = useState(false);
  const [running, setRunning] = useState(false);
  const [reflectionError, setReflectionError] = useState<string | null>(null);
  const [runsError, setRunsError] = useState<string | null>(null);

  const [filter, setFilter] = useState<MemoriesFilterState>(
    DEFAULT_MEMORIES_FILTER,
  );
  const [memories, setMemories] = useState<MemoryRecord[]>([]);
  const [memoriesLoading, setMemoriesLoading] = useState(Boolean(api));
  const [memoriesError, setMemoriesError] = useState<string | null>(null);
  const searchTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const refreshReflection = useCallback(async () => {
    if (!api) return;
    setReflectionLoading(true);
    try {
      const { settings, runs: nextRuns } = await loadReflectionState(api);
      if (settings.ok) {
        setSaved(settings.value);
        setDraft(settings.value);
        setReflectionLoaded(true);
        setReflectionError(null);
      } else {
        setReflectionError(settings.error);
      }
      if (nextRuns.ok) {
        setRuns(nextRuns.value);
        setRunning(hasRunningReflection(nextRuns.value));
        setRunsError(null);
      } else {
        setRunsError(nextRuns.error);
      }
    } finally {
      setReflectionLoading(false);
    }
  }, [api]);

  const refreshRunsOnly = useCallback(async () => {
    if (!api) return;
    try {
      const nextRuns = await api.listMemoryRuns(RUNS_FETCH_LIMIT);
      setRuns(nextRuns);
      setRunning(hasRunningReflection(nextRuns));
      setRunsError(null);
    } catch {
      /* ignore transient refresh failure */
    }
  }, [api]);

  const fetchMemories = useCallback(
    async (activeFilter: MemoriesFilterState) => {
      if (!api) return;
      setMemoriesLoading(true);
      try {
        const list = await api.listMemories(buildMemoriesQuery(activeFilter));
        setMemories(list);
        setMemoriesError(null);
      } catch (error) {
        setMemoriesError(memoryErrorMessage(error));
      } finally {
        setMemoriesLoading(false);
      }
    },
    [api],
  );

  useEffect(() => {
    void refreshReflection();
  }, [refreshReflection]);

  useEffect(() => {
    if (!api) return;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    const delay = filter.q.trim() ? 200 : 0;
    searchTimer.current = setTimeout(() => {
      void fetchMemories(filter);
    }, delay);
    return () => {
      if (searchTimer.current) clearTimeout(searchTimer.current);
    };
  }, [api, filter, fetchMemories]);

  useEffect(() => {
    if (!socket) return;
    return socket.onMessage((message) => {
      const event = reflectionEventOf(message);
      if (!event) return;
      if (event.type === "reflection_started") {
        setRunning(true);
        void refreshRunsOnly();
      } else if (event.type === "reflection_finished") {
        setRunning(false);
        void refreshRunsOnly();
        void fetchMemories(filter);
      }
    });
  }, [socket, refreshRunsOnly, fetchMemories, filter]);

  const dirty = isSettingsDirty(saved, draft);

  const handleSave = async () => {
    if (!api || !reflectionLoaded) return;
    setSaving(true);
    setReflectionError(null);
    try {
      const updated = await saveReflectionSettings(api, draft);
      setSaved(updated);
      setDraft(updated);
      toast("Memory settings saved");
    } catch (error) {
      setReflectionError(memoryErrorMessage(error));
    } finally {
      setSaving(false);
    }
  };

  const handleRunNow = async () => {
    if (!api || !reflectionLoaded) return;
    setReflectionError(null);
    try {
      const outcome = await triggerReflectionNow(api);
      setRunning(true);
      if (outcome === "already_running") {
        toast("Reflection run already in progress");
      } else {
        toast("Started memory reflection");
      }
      void refreshRunsOnly();
    } catch (error) {
      setReflectionError(memoryErrorMessage(error));
    }
  };

  const handleAdd = async (input: CreateMemoryInput): Promise<boolean> => {
    if (!api) return false;
    try {
      await addMemory(api, input);
      setMemoriesError(null);
      await fetchMemories(filter);
      return true;
    } catch (error) {
      setMemoriesError(memoryErrorMessage(error));
      return false;
    }
  };

  const handleTogglePin = async (memory: MemoryRecord) => {
    if (!api) return;
    try {
      const updated = await togglePinMemory(api, memory);
      setMemories((prev) =>
        prev.map((m) => (m.id === updated.id ? updated : m)),
      );
      setMemoriesError(null);
    } catch (error) {
      setMemoriesError(memoryErrorMessage(error));
    }
  };

  const handleEditContent = async (
    id: string,
    content: string,
  ): Promise<boolean> => {
    if (!api) return false;
    try {
      const updated = await editMemoryContent(api, id, content);
      setMemories((prev) =>
        prev.map((m) => (m.id === updated.id ? updated : m)),
      );
      setMemoriesError(null);
      return true;
    } catch (error) {
      setMemoriesError(memoryErrorMessage(error));
      return false;
    }
  };

  const handleReject = async (id: string) => {
    if (!api) return;
    try {
      const updated = await rejectMemory(api, id);
      setMemories((prev) =>
        filter.status.includes("rejected") || filter.status === "all"
          ? prev.map((m) => (m.id === updated.id ? updated : m))
          : prev.filter((m) => m.id !== id),
      );
      setMemoriesError(null);
    } catch (error) {
      setMemoriesError(memoryErrorMessage(error));
    }
  };

  const handleDelete = async (id: string) => {
    if (!api) return;
    try {
      await removeMemory(api, id);
      setMemories((prev) => prev.filter((m) => m.id !== id));
      setMemoriesError(null);
    } catch (error) {
      setMemoriesError(memoryErrorMessage(error));
    }
  };

  return (
    <div className="space-y-5">
      <Segmented
        label="Memory view"
        options={SUB_TABS}
        value={sub}
        onChange={setSub}
      />

      {sub === "reflection" && (
        <ReflectionSection
          draft={draft}
          saved={saved}
          models={models}
          runs={runs}
          loading={reflectionLoading}
          loaded={reflectionLoaded}
          saving={saving}
          running={running}
          dirty={dirty}
          error={reflectionError}
          runsError={runsError}
          onChange={(patch) => {
            if (!reflectionLoaded) return;
            setDraft((prev) => ({ ...prev, ...patch }));
          }}
          onSave={handleSave}
          onRunNow={handleRunNow}
          onRetry={() => void refreshReflection()}
        />
      )}

      {sub === "memories" && (
        <MemoriesSection
          memories={memories}
          projects={projects}
          filter={filter}
          loading={memoriesLoading}
          error={memoriesError}
          onFilterChange={(patch) =>
            setFilter((prev) => ({ ...prev, ...patch }))
          }
          onAdd={handleAdd}
          onTogglePin={handleTogglePin}
          onEditContent={handleEditContent}
          onReject={handleReject}
          onDelete={handleDelete}
        />
      )}
    </div>
  );
}
