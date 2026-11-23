//! OpenCode-equivalent `question` tool.
//!
//! Asks the user a multiple-choice question to clarify requirements or
//! solicit decisions. Supports single and multi-select.

use serde::Deserialize;
use serde_json::json;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// QuestionArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`QuestionTool`].
#[derive(Debug, Deserialize)]
pub struct QuestionArgs {
    /// The question text to present to the user.
    pub question: String,
    /// List of choices for the user to select from.
    pub options: Vec<QuestionOption>,
    /// Whether multiple options can be chosen. Defaults to false.
    pub is_multi_select: Option<bool>,
}

/// An option presented to the user. String options remain accepted for
/// compatibility with earlier prompts; new prompts can add descriptions and
/// mark recommended selections.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum QuestionOption {
    Label(String),
    Detailed {
        label: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        recommended: bool,
    },
}

impl QuestionOption {
    /// Returns the visible choice label.
    pub fn label(&self) -> &str {
        match self {
            Self::Label(label) | Self::Detailed { label, .. } => label,
        }
    }

    /// Returns the option description, if present.
    pub fn description(&self) -> &str {
        match self {
            Self::Label(_) => "",
            Self::Detailed { description, .. } => description,
        }
    }

    /// Returns whether the model recommends selecting this option.
    pub fn recommended(&self) -> bool {
        matches!(
            self,
            Self::Detailed {
                recommended: true,
                ..
            }
        )
    }
}

// ---------------------------------------------------------------------------
// QuestionTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `question` tool.
///
/// Asks the user a multiple-choice question to clarify requirements or
/// solicit decisions. Supports single and multi-select.
#[derive(Debug, Default, Clone, Copy)]
pub struct QuestionTool;

impl AsyncTool for QuestionTool {
    fn name(&self) -> &str {
        "question"
    }

    fn description(&self) -> &str {
        "Asks the user a multiple-choice question to clarify requirements or solicit decisions. Supports single and multi-select."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "question": {
                    "type": "string",
                    "description": "The question text.",
                },
                "options": {
                    "type": "array",
                    "items": {
                        "oneOf": [
                            { "type": "string" },
                            {
                                "type": "object",
                                "properties": {
                                    "label": { "type": "string" },
                                    "description": { "type": "string" },
                                    "recommended": { "type": "boolean" }
                                },
                                "required": ["label"],
                                "additionalProperties": false
                            }
                        ]
                    },
                    "description": "Options. Use objects to provide a short description and mark recommended choices.",
                },
                "is_multi_select": {
                    "type": "boolean",
                    "description": "Whether multiple options can be chosen. Defaults to false.",
                },
            },
            "required": ["question", "options"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let args: QuestionArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse question arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            if args.options.len() < 2 {
                return Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: "Error: a question must provide at least 2 options.".to_string(),
                    is_error: true,
                    images: Vec::new(),
                });
            }

            let mode = if args.is_multi_select.unwrap_or(false) {
                "multi-select"
            } else {
                "single-select"
            };

            let mut lines = Vec::new();
            lines.push(format!("Question: {}", args.question));
            lines.push(format!("Mode: {mode}"));
            for (index, option) in args.options.iter().enumerate() {
                let recommendation = if option.recommended() {
                    " (recommended)"
                } else {
                    ""
                };
                lines.push(format!(
                    "[{}] {}{}",
                    index + 1,
                    option.label(),
                    recommendation
                ));
                if !option.description().is_empty() {
                    lines.push(format!("    {}", option.description()));
                }
            }

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: lines.join("\n"),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

#[cfg(test)]
#[path = "question_tests.rs"]
mod question_tests;
