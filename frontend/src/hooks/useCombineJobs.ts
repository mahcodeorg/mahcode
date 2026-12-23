// React hook tracking live multi-session combine jobs via HTTP + WebSocket.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  cancelCombineJob,
  listCombineJobs,
  resumeCombineJob,
  startCombineSessions,
  type CombineJobStatus,
  type CombineJobView,
  type StartCombineRequest,
} from '../api/combine';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';
import { toast } from '../components/ui/Toast';

export interface UseCombineJobsOptions {
  onRefreshSessions: () => void | Promise<unknown>;
  onOpenSession?: (sessionId: string) => void;
  onJobDone?: (job: { job_id: string; session_ids: string[]; target_session_id: string | null }) => void;
}

export interface UseCombineJobsResult {
  jobs: CombineJobView[];
  lockedSessionIds: ReadonlySet<string>;
  jobBySessionId: (sessionId: string | null | undefined) => CombineJobView | undefined;
  refresh: () => Promise<void>;
  startCombine: (req: StartCombineRequest) => Promise<CombineJobView>;
  resumeJob: (jobId: string) => Promise<CombineJobView>;
  cancelJob: (jobId: string) => Promise<void>;
}

export function useCombineJobs(
  api: ApiClient,
  socket: MahcodeSocket,
  options: UseCombineJobsOptions,
): UseCombineJobsResult {
  const [jobs, setJobs] = useState<CombineJobView[]>([]);
  const aliveRef = useRef(true);
  const announcedDoneRef = useRef<Set<string>>(new Set());
  const optionsRef = useRef(options);
  optionsRef.current = options;

  useEffect(() => {
    aliveRef.current = true;
    return () => {
      aliveRef.current = false;
    };
  }, []);

  const refresh = useCallback(async () => {
    try {
      const next = await listCombineJobs(api);
      if (!aliveRef.current) return;
      setJobs(Array.isArray(next) ? next.filter((j) => j.status !== 'done') : []);
    } catch {
      // Older daemons without combine endpoints simply leave jobs empty.
    }
  }, [api]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    const offMsg = socket.onMessage((msg) => {
      if (msg.kind !== 'event') return;
      if (msg.type === 'session_combine_updated') {
        if (msg.status === 'done') {
          setJobs((prev) => prev.filter((j) => j.job_id !== msg.job_id));
          void optionsRef.current.onRefreshSessions();
          if (!announcedDoneRef.current.has(msg.job_id)) {
            announcedDoneRef.current.add(msg.job_id);
            const count = msg.total || msg.session_ids.length;
            const targetId = msg.target_session_id ?? null;
            optionsRef.current.onJobDone?.({
              job_id: msg.job_id,
              session_ids: msg.session_ids,
              target_session_id: targetId,
            });
            // A finished job carries an error when its sources were kept.
            toast(
              msg.error ? `Combined ${count} sessions. ${msg.error}` : `Combined ${count} sessions`,
              'info',
              msg.error ? 20000 : 6000,
              targetId && optionsRef.current.onOpenSession
                ? {
                    label: 'Open',
                    onClick: () => optionsRef.current.onOpenSession?.(targetId),
                  }
                : undefined,
            );
          }
          return;
        }
        setJobs((prev) => {
          const existing = prev.find((j) => j.job_id === msg.job_id);
          const nowIso = new Date().toISOString();
          const updated: CombineJobView = existing
            ? {
                ...existing,
                status: msg.status as CombineJobStatus,
                completed: msg.completed,
                total: msg.total,
                session_ids: msg.session_ids,
                target_session_id: msg.target_session_id ?? existing.target_session_id,
                error: msg.error ?? null,
                updated_at: nowIso,
                retry: null,
                queued: false,
              }
            : {
                job_id: msg.job_id,
                project_id: msg.project_id,
                workspace_id: null,
                title: null,
                status: msg.status as CombineJobStatus,
                model: null,
                delete_sources: true,
                save_memory: true,
                completed: msg.completed,
                total: msg.total,
                session_ids: msg.session_ids,
                target_session_id: msg.target_session_id ?? null,
                error: msg.error ?? null,
                created_at: nowIso,
                updated_at: nowIso,
              };
          return [...prev.filter((j) => j.job_id !== msg.job_id), updated];
        });
        return;
      }
      if (msg.type === 'session_combine_retry') {
        const { attempt, max_retries, retry_in_seconds, error } = msg;
        const retry = { attempt, max_retries, retry_in_seconds, error };
        setJobs((prev) => prev.map((j) => (j.job_id === msg.job_id ? { ...j, retry } : j)));
        return;
      }
      if (msg.type === 'session_combine_queued') {
        const { job_id, waiting } = msg;
        setJobs((prev) =>
          prev.map((j) => (j.job_id === job_id ? { ...j, queued: waiting, ...(waiting ? { retry: null } : {}) } : j)),
        );
        return;
      }
      if (msg.type === 'session_combine_removed') {
        setJobs((prev) => prev.filter((j) => j.job_id !== msg.job_id));
      }
    });
    const offState = socket.onState((state) => {
      if (state === 'open') void refresh();
    });
    return () => {
      offMsg();
      offState();
    };
  }, [socket, refresh]);

  const lockedSessionIds = useMemo(() => {
    const ids = new Set<string>();
    for (const job of jobs) {
      if (job.status === 'done') continue;
      for (const sid of job.session_ids) ids.add(sid);
    }
    return ids;
  }, [jobs]);

  const jobsBySession = useMemo(() => {
    const map = new Map<string, CombineJobView>();
    for (const job of jobs) {
      if (job.status === 'done') continue;
      for (const sid of job.session_ids) map.set(sid, job);
    }
    return map;
  }, [jobs]);

  const jobBySessionId = useCallback(
    (sessionId: string | null | undefined) => (sessionId ? jobsBySession.get(sessionId) : undefined),
    [jobsBySession],
  );

  const startCombine = useCallback(
    async (req: StartCombineRequest) => {
      const created = await startCombineSessions(api, req);
      setJobs((prev) => [...prev.filter((j) => j.job_id !== created.job_id), created]);
      return created;
    },
    [api],
  );

  const resumeJob = useCallback(
    async (jobId: string) => {
      const updated = await resumeCombineJob(api, jobId);
      setJobs((prev) => [...prev.filter((j) => j.job_id !== updated.job_id), updated]);
      return updated;
    },
    [api],
  );

  const cancelJob = useCallback(
    async (jobId: string) => {
      await cancelCombineJob(api, jobId);
      setJobs((prev) => prev.filter((j) => j.job_id !== jobId));
      void optionsRef.current.onRefreshSessions();
    },
    [api],
  );

  return {
    jobs,
    lockedSessionIds,
    jobBySessionId,
    refresh,
    startCombine,
    resumeJob,
    cancelJob,
  };
}
