//! Shared label and count helpers for compaction and summary progress cards.

use super::motion::CondenseStage;

pub fn stage_label(stage: CondenseStage) -> &'static str {
    match stage {
        CondenseStage::Waiting => "Not started yet",
        CondenseStage::Reading => "Reading the conversation",
        CondenseStage::Thinking => "Thinking it through",
        CondenseStage::Writing => "Writing the summary",
        CondenseStage::Finishing => "Finishing up",
    }
}

/// A rounded count of real output, or `None` while there is too little to mention.
pub fn words_text(words: u64) -> Option<String> {
    if words < 10 {
        return None;
    }
    let step = if words < 1000 { 10 } else { 100 };
    let rounded = ((words as f64 / step as f64).round() as u64) * step;
    Some(format!("About {} words written", format_commas(rounded)))
}

/// Format an unsigned integer with US thousands separators.
pub fn format_commas(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
