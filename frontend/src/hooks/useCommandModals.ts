// ---------------------------------------------------------------------------
// useCommandModals — state and handlers for the centered command modals
// (Unit 6.4): model picker, session switcher, overseer configuration,
// question dialog, help.
//
// Side effects are dispatched to callbacks; the hook itself only owns modal
// visibility and slash-command dispatch.
// ---------------------------------------------------------------------------

import { useCallback, useState } from "react"
import type { QuestionPayload } from "@/types"

interface UseCommandModalsOptions {
  onQuestionSubmit: (answers: string[]) => void
  onQuestionSkip: () => void
}

interface UseCommandModalsReturn {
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
  handleSlashCommand: (command: string) => void
  handleToggleOverseer: () => void
  handleToggleOverseerRecipe: (recipeId: string, enabled: boolean) => void
  handleQuestionSubmit: (answers: string[]) => void
  handleQuestionSkip: () => void
  overseerRecipeList: Array<{ id: string; name: string; description: string; enabled: boolean }>
}

export function useCommandModals({
  onQuestionSubmit,
  onQuestionSkip,
}: UseCommandModalsOptions): UseCommandModalsReturn {
  const [showModelPicker, setShowModelPicker] = useState(false)
  const [showSessions, setShowSessions] = useState(false)
  const [showOverseer, setShowOverseer] = useState(false)
  const [showHelp, setShowHelp] = useState(false)
  const [questionPayload, setQuestionPayload] = useState<QuestionPayload | null>(null)
  const [overseerEnabled, setOverseerEnabled] = useState(false)
  const [overseerRecipes, setOverseerRecipes] = useState<Record<string, boolean>>({
    watcher: false,
    onstop: false,
    compact: false,
  })

  const handleSlashCommand = useCallback((command: string): void => {
    switch (command) {
      case "/models":
        setShowModelPicker(true)
        return
      case "/sessions":
        setShowSessions(true)
        return
      case "/overseer":
        setShowOverseer(true)
        return
      case "/help":
        setShowHelp(true)
        return
    }
  }, [])

  const handleToggleOverseer = useCallback((): void => {
    setOverseerEnabled((prev) => !prev)
  }, [])

  const handleToggleOverseerRecipe = useCallback(
    (recipeId: string, enabled: boolean): void => {
      setOverseerRecipes((prev) => ({ ...prev, [recipeId]: enabled }))
    },
    [],
  )

  const handleQuestionSubmit = useCallback(
    (answers: string[]): void => {
      onQuestionSubmit(answers)
      setQuestionPayload(null)
    },
    [onQuestionSubmit],
  )

  const handleQuestionSkip = useCallback((): void => {
    onQuestionSkip()
    setQuestionPayload(null)
  }, [onQuestionSkip])

  const overseerRecipeList = [
    {
      id: "watcher",
      name: "watcher.md",
      description: "every 30 msgs / 30m drift guard",
      enabled: overseerRecipes.watcher ?? false,
    },
    {
      id: "onstop",
      name: "onstop.md",
      description: "stall recovery & post-compaction poke",
      enabled: overseerRecipes.onstop ?? false,
    },
    {
      id: "compact",
      name: "compact.md",
      description: "custom compaction threshold rules",
      enabled: overseerRecipes.compact ?? false,
    },
  ]

  return {
    showModelPicker,
    showSessions,
    showOverseer,
    showHelp,
    questionPayload,
    overseerEnabled,
    closeModelPicker: (): void => setShowModelPicker(false),
    closeSessions: (): void => setShowSessions(false),
    closeOverseer: (): void => setShowOverseer(false),
    closeHelp: (): void => setShowHelp(false),
    closeQuestion: (): void => setQuestionPayload(null),
    handleSlashCommand,
    handleToggleOverseer,
    handleToggleOverseerRecipe,
    handleQuestionSubmit,
    handleQuestionSkip,
    overseerRecipeList,
  }
}
