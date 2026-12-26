//! Unit tests for the `read` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `read.rs`.

use super::*;

use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

use mahcode_core::{MessageId, SessionId, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test. Removed and recreated so
/// stale files from previous runs cannot affect directory-listing assertions.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-read-tests-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test workspace");
    dir
}

fn test_ctx(workspace: &Path) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), workspace.to_path_buf())
}

fn write_file(workspace: &Path, rel: &str, content: &str) -> PathBuf {
    let path = workspace.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent directories");
    }
    fs::write(&path, content).expect("write test fixture");
    path
}

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn read_tool_name_description_and_schema() {
    let tool = ReadTool;
    assert_eq!(tool.name(), "read");
    assert_eq!(
        tool.description(),
        "Read a file or list a directory. Relative paths are resolved from the active workspace (for example `src/main.rs` or `.mc/skills`); `~` expands to the current user's home. Access outside the workspace pauses for read permission. Use the `skill` tool's list/load actions to discover and read installed skills. File reads stream numbered lines with offset/limit pagination and are capped at 2000 lines, 2000 characters per line, and 50 KiB per result; directory reads list entries. PNG, JPEG, GIF and WebP files up to 512 KiB are returned as images."
    );
    assert_eq!(
        tool.parameters_schema(),
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "File or directory path. Relative paths start at the active workspace root (examples: `src/main.rs`, `.mc/skills`). Absolute paths and `~` home paths are canonicalized; if they resolve outside the workspace, the tool pauses for read permission. Use the `skill` tool to discover or load installed skills."
                },
                "offset": {
                    "type": "integer",
                    "description": "The 1-based line number to start reading from (inclusive). Defaults to 1."
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of lines to read (default and maximum 2000). Output is also capped at 50 KiB; a continuation offset is returned when truncated."
                }
            },
            "required": ["path"]
        })
    );
}

// ---------------------------------------------------------------------------
// File reading
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_existing_file_returns_numbered_lines() {
    let workspace = fresh_workspace("existing-file");
    write_file(&workspace, "notes.txt", "line one\nline two\nline three\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "path": "notes.txt" }))
        .await
        .expect("read should succeed");

    assert_eq!(result.call_id, "call-1");
    assert!(!result.is_error);
    assert_eq!(result.output, "1: line one\n2: line two\n3: line three\n");
}

#[tokio::test]
async fn read_offset_and_limit_paginate_lines() {
    let workspace = fresh_workspace("pagination");
    let content = (1..=10)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    write_file(&workspace, "data.txt", &content);

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-2",
            json!({ "path": "data.txt", "offset": 3, "limit": 4 }),
        )
        .await
        .expect("read should succeed");

    assert_eq!(
        result.output,
        "3: line 3\n4: line 4\n5: line 5\n6: line 6\n\n[Output truncated. Continue reading with offset: 7]"
    );
}

#[tokio::test]
async fn read_defaults_start_at_line_one() {
    let workspace = fresh_workspace("defaults");
    write_file(&workspace, "notes.txt", "first\nsecond\nthird\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-3", json!({ "path": "notes.txt", "limit": 2 }))
        .await
        .expect("read should succeed");

    assert_eq!(
        result.output,
        "1: first\n2: second\n\n[Output truncated. Continue reading with offset: 3]"
    );
}

#[tokio::test]
async fn read_offset_beyond_end_returns_empty_output() {
    let workspace = fresh_workspace("beyond-end");
    write_file(&workspace, "notes.txt", "one\ntwo\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-4",
            json!({ "path": "notes.txt", "offset": 100 }),
        )
        .await
        .expect("read should succeed");

    assert_eq!(result.output, "");
    assert!(!result.is_error);
}

#[tokio::test]
async fn read_large_file_streams_and_reports_next_page_offset() {
    let workspace = fresh_workspace("large-page");
    let content = (1..=MAX_READ_LINES + 2)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    write_file(&workspace, "large.txt", &content);
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(
            &ctx,
            "call-large",
            json!({ "path": "large.txt", "limit": MAX_READ_LINES + 50 }),
        )
        .await
        .expect("read should succeed");

    assert!(result.output.starts_with("1: line 1\n"));
    assert!(
        result
            .output
            .contains(&format!("{}: line {}", MAX_READ_LINES, MAX_READ_LINES))
    );
    assert!(result.output.ends_with(&format!(
        "[Output truncated. Continue reading with offset: {}]",
        MAX_READ_LINES + 1
    )));
    assert!(result.output.len() <= MAX_READ_OUTPUT_BYTES);
}

#[tokio::test]
async fn read_huge_unicode_line_is_clipped_without_corrupting_utf8() {
    let workspace = fresh_workspace("huge-unicode-line");
    write_file(
        &workspace,
        "huge.txt",
        &format!("{}\nnext", "é".repeat(MAX_READ_LINE_CHARS + 100)),
    );
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-unicode", json!({ "path": "huge.txt" }))
        .await
        .expect("read should succeed");

    assert!(std::str::from_utf8(result.output.as_bytes()).is_ok());
    assert!(result.output.starts_with("1: "));
    assert!(result.output.contains("Line 1 clipped to 2000 characters"));
    assert!(result.output.contains("2: next\n"));
    assert!(result.output.len() <= MAX_READ_OUTPUT_BYTES);
}

#[tokio::test]
async fn read_output_byte_cap_returns_offset_for_first_unreturned_line() {
    let workspace = fresh_workspace("byte-cap");
    let content = (1..=60)
        .map(|n| format!("line {n} {}", "x".repeat(9_000)))
        .collect::<Vec<_>>()
        .join("\n");
    write_file(&workspace, "large.txt", &content);
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-bytes", json!({ "path": "large.txt" }))
        .await
        .expect("read should succeed");

    assert!(result.output.len() <= MAX_READ_OUTPUT_BYTES);
    assert!(result.output.contains("Continue reading with offset:"));
    assert!(!result.output.contains("line 60"));
}

#[tokio::test]
async fn read_relative_path_is_resolved_inside_workspace() {
    let workspace = fresh_workspace("relative");
    write_file(&workspace, "sub/nested.txt", "deep\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-5", json!({ "path": "sub/nested.txt" }))
        .await
        .expect("read should succeed");

    assert_eq!(result.output, "1: deep\n");
}

// ---------------------------------------------------------------------------
// Directory listing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_directory_returns_sorted_listing_with_dir_indicators() {
    let workspace = fresh_workspace("directory");
    write_file(&workspace, "zeta.txt", "");
    write_file(&workspace, "alpha.txt", "");
    fs::create_dir_all(workspace.join("sub")).expect("create subdir");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-6", json!({ "path": "." }))
        .await
        .expect("read should succeed");

    assert!(!result.is_error);
    assert_eq!(result.output, "alpha.txt\nsub[dir]\nzeta.txt\n");
}

// ---------------------------------------------------------------------------
// Error cases
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_nonexistent_file_returns_error_result() {
    let workspace = fresh_workspace("missing-file");
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-7", json!({ "path": "nope.txt" }))
        .await
        .expect("read of missing file should return an error result, not fail");

    assert!(result.is_error);
    assert_eq!(result.call_id, "call-7");
    assert!(result.output.contains("not found"));
}

#[tokio::test]
async fn read_path_outside_workspace_is_rejected() {
    let workspace = fresh_workspace("traversal");
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);

    // Absolute path outside the workspace.
    let err = tool
        .execute(&ctx, "call-8", json!({ "path": "/etc/passwd" }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::PermissionRequired { .. }));

    // Relative path escaping the workspace.
    let err = tool
        .execute(&ctx, "call-9", json!({ "path": "../outside.txt" }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::PermissionRequired { .. }));
}

#[tokio::test]
async fn read_missing_path_is_invalid_arguments() {
    let workspace = fresh_workspace("missing-param");
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);

    let err = tool
        .execute(&ctx, "call-10", json!({ "offset": 1 }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_respects_cancellation() {
    let workspace = fresh_workspace("cancellation");
    write_file(&workspace, "notes.txt", "line one\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    ctx.cancel();

    let err = tool
        .execute(&ctx, "call-11", json!({ "path": "notes.txt" }))
        .await
        .unwrap_err();
    assert_eq!(err, ToolError::Cancelled);
}

// ---------------------------------------------------------------------------
// Images
// ---------------------------------------------------------------------------

async fn read(workspace: &Path, path: &str) -> ToolResult {
    ReadTool
        .execute(&test_ctx(workspace), "call-1", json!({ "path": path }))
        .await
        .expect("read")
}

#[tokio::test]
async fn an_image_is_attached_and_its_data_is_not_in_the_text() {
    let workspace = fresh_workspace("image");
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend([7u8; 300_000]);
    fs::write(workspace.join("shot.png"), &png).expect("write image");

    let result = read(&workspace, "shot.png").await;

    assert!(result.output.contains("shot.png (image/png, 300008 bytes"), "{}", result.output);
    assert!(!result.output.contains("Data URL") && !result.output.contains("base64"));
    assert!(result.output.len() < 1_000);
    assert_eq!(result.images.len(), 1);
    assert_eq!(result.images[0].media_type, "image/png");
    assert!(result.images[0].data.len() > 300_000);
}

#[tokio::test]
async fn an_image_that_cannot_be_sent_is_described_only() {
    let workspace = fresh_workspace("image-unsendable");
    write_file(&workspace, "fake.png", "not really a picture");
    let mut large = b"\xff\xd8\xff".to_vec();
    large.resize(600 * 1024, 0);
    fs::write(workspace.join("large.jpg"), &large).expect("write image");

    for name in ["fake.png", "large.jpg"] {
        let result = read(&workspace, name).await;

        assert!(result.images.is_empty(), "{name}");
        assert!(result.output.contains("Image not attached"), "{}", result.output);
    }
}

#[test]
fn the_ocr_script_takes_the_file_name_from_the_environment() {
    assert!(super::OCR_SCRIPT.contains(&format!("environment[\"{}\"]", super::OCR_PATH_VAR)));
}

#[tokio::test]
async fn a_document_is_read_as_paged_text_and_a_binary_is_described() {
    let dir = tempfile::tempdir().unwrap();
    let body = "line\\par ".repeat(10);
    write_file(dir.path(), "Contract.rtf", &format!("{{\\rtf1 {body}}}"));
    fs::write(dir.path().join("a.zip"), b"PK\x03\x04\0\0\0\0").unwrap();
    write_file(dir.path(), "broken.docx", "not a zip");
    let ctx = test_ctx(dir.path());
    let run = |args| ReadTool.execute(&ctx, "call", args);

    let page = run(json!({ "path": "Contract.rtf", "offset": 3, "limit": 2 })).await.unwrap().output;
    assert!(page.starts_with("[Text of Contract.rtf (RTF document), 10 lines]\n3: line\n4: line\n"), "{page}");
    assert!(page.contains("Continue reading with offset: 5"), "{page}");

    let zip = run(json!({ "path": "a.zip" })).await.unwrap().output;
    assert!(zip.contains("binary file (ZIP archive, 8 bytes)"), "{zip}");

    let broken = run(json!({ "path": "broken.docx" })).await.unwrap_err().to_string();
    assert!(broken.contains("No text could be read from broken.docx (Word document)"), "{broken}");
}
