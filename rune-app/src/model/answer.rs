//! Composes a question answer, matching `frontend/src/session/answer.ts`.

use crate::model::wire::QuestionOption;

/// Compose a question answer character-for-character like `composeAnswer` in the web app.
pub fn compose_answer(options: &[QuestionOption], selected: &[usize], free_text: &str) -> String {
    let mut sections: Vec<String> = Vec::new();
    let labels: Vec<String> = selected
        .iter()
        .filter_map(|&index| options.get(index))
        .map(|option| format!("- {}", option.label))
        .collect();
    if !labels.is_empty() {
        sections.push(format!("Selected options:\n{}", labels.join("\n")));
    }
    let text = free_text.trim();
    if !text.is_empty() {
        sections.push(format!("Free-text answer:\n{text}"));
    }
    sections.join("\n\n")
}

/// Initial selected indices for a newly arrived question, matching `Prompts.tsx`.
pub fn initial_selected(options: &[QuestionOption], multi: bool) -> Vec<usize> {
    let iter = options
        .iter()
        .enumerate()
        .filter_map(|(i, o)| o.recommended.then_some(i));
    if multi {
        iter.collect()
    } else {
        iter.take(1).collect()
    }
}

/// Toggles option `index` in `selected`, matching `Prompts.tsx`.
pub fn toggle_option(selected: &mut Vec<usize>, index: usize, multi: bool) {
    if !multi {
        if selected.contains(&index) {
            selected.clear();
        } else {
            *selected = vec![index];
        }
        return;
    }
    if let Some(pos) = selected.iter().position(|&i| i == index) {
        selected.remove(pos);
    } else {
        selected.push(index);
        selected.sort_unstable();
    }
}
