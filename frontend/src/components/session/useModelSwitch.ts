// Sending with a model that runs elsewhere: the daemon says whether the person
// has to choose first; otherwise the message just goes.

import { useCallback, useRef, useState } from 'react';
import type { ApiClient } from '../../api/http';
import type { MigrationPreviewResponse, SessionRecord } from '../../api/types';
import type { Attachment } from '../../lib/attachments';
import type { SwitchStrategy } from './MigrationBanner';

export interface PendingSwitch {
  candidateModel: string;
  preview: MigrationPreviewResponse;
  pendingSend: { text: string; attachments: Attachment[] };
  submitting: boolean;
  error: string | null;
}

export function useModelSwitch({
  api,
  sessionId,
  model,
  deliver,
  onChosen,
}: {
  api: ApiClient;
  sessionId: string;
  model: string | null;
  deliver: (text: string, attachments: Attachment[], model: string | null) => boolean | Promise<boolean>;
  /** The choice is saved: the session now uses `model`, and the draft is sent. */
  onChosen: (updated: SessionRecord, model: string) => void;
}) {
  const [pending, setPending] = useState<PendingSwitch | null>(null);
  const seqRef = useRef(0);

  /** Drop the open question and any answer still on its way. */
  const reset = useCallback(() => {
    seqRef.current += 1;
    setPending(null);
  }, []);

  const send = useCallback(
    async (text: string, attachments: Attachment[]): Promise<boolean> => {
      if (model) {
        const seq = ++seqRef.current;
        try {
          const preview = await api.getMigrationPreview(sessionId, model);
          if (seq !== seqRef.current) return false;
          if (preview.required) {
            const pendingSend = { text, attachments };
            setPending({ candidateModel: model, preview, pendingSend, submitting: false, error: null });
            return false;
          }
        } catch (error) {
          if (seq !== seqRef.current) return false;
          console.warn('Migration preview failed; sending message directly:', error);
        }
      }
      return deliver(text, attachments, model);
    },
    [api, sessionId, model, deliver],
  );

  const confirm = useCallback(
    (strategy: SwitchStrategy) => {
      if (!pending) return;
      const { candidateModel, pendingSend } = pending;
      const seq = ++seqRef.current;
      setPending((prev) => (prev ? { ...prev, submitting: true, error: null } : null));
      api
        .updateSession(sessionId, { selected_model: candidateModel, migration_strategy: strategy })
        .then((updated) => {
          if (seq !== seqRef.current) return;
          setPending(null);
          onChosen(updated, candidateModel);
          void deliver(pendingSend.text, pendingSend.attachments, candidateModel);
        })
        .catch((error: Error) => {
          if (seq !== seqRef.current) return;
          setPending((prev) =>
            prev ? { ...prev, submitting: false, error: error.message || 'Failed to update session' } : null,
          );
        });
    },
    [api, sessionId, pending, deliver, onChosen],
  );

  return { pending, send, confirm, reset };
}
