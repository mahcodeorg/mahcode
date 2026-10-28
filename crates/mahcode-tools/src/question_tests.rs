//! Unit tests for the `question` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `question.rs`.

use super::*;
use serde_json::json;

use mahcode_core::{MessageId, SessionId, ToolContext};

fn test_ctx() -> ToolContext {
    ToolContext::new(
        SessionId::new(),
        MessageId::new(),
        std::env::temp_dir().join("mahcode-question-tests"),
    )
}

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn question_tool_name_description_and_schema() {
    let tool = QuestionTool;
    assert_eq!(tool.name(), "question");
    assert_eq!(
        tool.description(),
        "Asks the user a multiple-choice question to clarify requirements or solicit decisions. Supports single and multi-select."
    );
    assert_eq!(
        tool.parameters_schema(),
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
    );
}

#[tokio::test]
async fn structured_options_keep_description_and_recommendation() {
    let tool = QuestionTool;
    let result = tool
        .execute(
            &test_ctx(),
            "call-1",
            json!({
                "question": "Which option?",
                "options": [
                    { "label": "Recommended", "description": "Fits current setup", "recommended": true },
                    "Other"
                ]
            }),
        )
        .await
        .unwrap();

    assert_eq!(
        result.output,
        "Question: Which option?\nMode: single-select\n[1] Recommended (recommended)\n    Fits current setup\n[2] Other"
    );
}

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

#[tokio::test]
async fn question_single_select_formats_numbered_options() {
    let tool = QuestionTool;
    let ctx = test_ctx();
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "question": "Which color?",
                "options": ["Red", "Green", "Blue"],
            }),
        )
        .await
        .expect("question should succeed");
    assert!(!result.is_error);
    assert_eq!(
        result.output,
        "Question: Which color?\nMode: single-select\n[1] Red\n[2] Green\n[3] Blue"
    );
}

#[tokio::test]
async fn question_multi_select_formats_numbered_options() {
    let tool = QuestionTool;
    let ctx = test_ctx();
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "question": "Select all that apply",
                "options": ["A", "B"],
                "is_multi_select": true,
            }),
        )
        .await
        .expect("question should succeed");
    assert!(!result.is_error);
    assert_eq!(
        result.output,
        "Question: Select all that apply\nMode: multi-select\n[1] A\n[2] B"
    );
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn question_rejects_fewer_than_two_options() {
    let tool = QuestionTool;
    let ctx = test_ctx();

    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "question": "Pick one", "options": ["Only"] }),
        )
        .await
        .expect("execute should return a result");
    assert!(result.is_error);
    assert!(result.output.contains("at least 2 options"));

    let result = tool
        .execute(
            &ctx,
            "call-2",
            json!({ "question": "Pick one", "options": [] }),
        )
        .await
        .expect("execute should return a result");
    assert!(result.is_error);
}

#[tokio::test]
async fn question_missing_required_fields_is_invalid() {
    let tool = QuestionTool;
    let ctx = test_ctx();

    let result = tool
        .execute(&ctx, "call-1", json!({ "question": "Q" }))
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(_))),
        "missing options must be rejected: {result:?}"
    );

    let result = tool
        .execute(&ctx, "call-2", json!({ "options": ["A", "B"] }))
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(_))),
        "missing question must be rejected: {result:?}"
    );
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn question_honours_cancellation() {
    let tool = QuestionTool;
    let ctx = test_ctx();
    ctx.cancel();
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "question": "Q", "options": ["A", "B"] }),
        )
        .await;
    assert_eq!(result, Err(mahcode_core::ToolError::Cancelled));
}
