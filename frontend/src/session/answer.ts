import type { QuestionOption } from '../api/types';

/** Compose a question answer exactly like the TUI's `QuestionState::preview_answer`. */
export function composeAnswer(options: QuestionOption[], selected: number[], freeText: string): string {
  const sections: string[] = [];
  const labels = selected
    .map((index) => options[index])
    .filter((option): option is QuestionOption => option !== undefined)
    .map((option) => `- ${option.label}`);
  if (labels.length) sections.push(`Selected options:\n${labels.join('\n')}`);
  const text = freeText.trim();
  if (text) sections.push(`Free-text answer:\n${text}`);
  return sections.join('\n\n');
}
