// ---------------------------------------------------------------------------
// ModalsHost — presentational host for the centered command modals (Unit 6.4).
// Visibility state and side effects live in `useCommandModals` / App.
// ---------------------------------------------------------------------------

import type { ModelInfo, QuestionPayload, Session, SessionId } from "@/types"
import type { Project } from "@/types"
import { ModelPickerModal } from "./ModelPickerModal"
import { SessionsModal } from "./SessionsModal"
import { OverseerModal } from "./OverseerModal"
import { QuestionModal } from "./QuestionModal"
import { HelpModal } from "./HelpModal"

interface ModalsHostProps {
  showModelPicker: boolean
  showSessions: boolean
  showOverseer: boolean
  showHelp: boolean
  questionPayload: QuestionPayload | null
  overseerEnabled: boolean
  closeModelPicker: () => void
  closeSessions: () => void
  closeOverseer: () => void
  closeHelp: () => void
  closeQuestion: () => void
  models: ModelInfo[]
  activeModel: ModelInfo | null
  sessions: Session[]
  projects: Project[]
  activeProjectId: string | null
  activeSessionId: SessionId | null
  onSwitchSession: (sessionId: SessionId) => void
  onDeleteSession: (sessionId: SessionId) => void
  onRenameSession: (sessionId: SessionId, currentTitle: string) => void
  onToggleOverseer: () => void
  onToggleOverseerRecipe: (recipeId: string, enabled: boolean) => void
  onQuestionSubmit: (answers: string[]) => void
  onQuestionSkip: () => void
  overseerRecipeList: Array<{ id: string; name: string; description: string; enabled: boolean }>
}

export function ModalsHost({
  showModelPicker,
  showSessions,
  showOverseer,
  showHelp,
  questionPayload,
  overseerEnabled,
  closeModelPicker,
  closeSessions,
  closeOverseer,
  closeHelp,
  closeQuestion,
  models,
  activeModel,
  sessions,
  projects,
  activeProjectId,
  activeSessionId,
  onSwitchSession,
  onDeleteSession,
  onRenameSession,
  onToggleOverseer,
  onToggleOverseerRecipe,
  onQuestionSubmit,
  onQuestionSkip,
  overseerRecipeList,
}: ModalsHostProps): JSX.Element | null {
  return (
    <>
      {showModelPicker && (
        <ModelPickerModal
          open={showModelPicker}
          onClose={closeModelPicker}
          models={models}
          activeModel={activeModel}
          onSelect={() => {
            closeModelPicker()
          }}
        />
      )}
      {showSessions && (
        <SessionsModal
          open={showSessions}
          onClose={closeSessions}
          sessions={sessions}
          projects={projects}
          activeProjectId={activeProjectId}
          activeSessionId={activeSessionId}
          onSwitch={onSwitchSession}
          onDelete={onDeleteSession}
          onRename={onRenameSession}
        />
      )}
      {showOverseer && (
        <OverseerModal
          open={showOverseer}
          onClose={closeOverseer}
          enabled={overseerEnabled}
          onToggleMaster={onToggleOverseer}
          recipes={overseerRecipeList}
          onToggleRecipe={onToggleOverseerRecipe}
        />
      )}
      {questionPayload !== null && (
        <QuestionModal
          open
          onClose={closeQuestion}
          payload={questionPayload}
          onSubmit={onQuestionSubmit}
          onSkip={onQuestionSkip}
        />
      )}
      {showHelp && (
        <HelpModal open={showHelp} onClose={closeHelp} />
      )}
    </>
  )
}
