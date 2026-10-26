# Task: Implement Unit 3.5 — Gemini REST SSE Streaming Provider

## Objective
Implement Google Gemini native streaming API provider in `mahcode-provider` supporting Gemini 1.5, 2.0, 2.5 models with thinking mode, function calling (tools), and usage metadata demuxing.

## Architecture & Requirements
1. **Implementation File:** `crates/mahcode-provider/src/gemini.rs`
   - `GeminiConfig`:
     - `api_key: String`
     - `base_url: String` (defaults to `"https://generativelanguage.googleapis.com"`)
     - Constructors: `new(api_key)`, `with_base_url(...)`
   - `GeminiProvider`:
     - Implements `LlmProvider` trait.
     - Builds SSE stream request: `POST {base_url}/v1beta/models/{model}:streamGenerateContent?alt=sse&key={api_key}`
     - Headers: `Content-Type: application/json`
     - Payload format:
       - `contents`: array of `{ role: "user" | "model", parts: [...] }`
       - `systemInstruction`: `{ parts: [{ text: "..." }] }` (if system prompt present)
       - `generationConfig`: `{ temperature, maxOutputTokens, thinkingConfig: { thinkingBudget } }`
       - `tools`: `[{ functionDeclarations: [...] }]`
     - SSE parsing:
       - Server sends `data: { "candidates": [ ... ], "usageMetadata": { ... } }`
       - Parses `parts`:
         - If `part.thought == true` (Gemini 2.0 / 2.5 thinking), emit `StreamChunk::Thinking(part.text)`
         - If normal text, emit `StreamChunk::Content(part.text)`
         - If `functionCall`, emit `StreamChunk::ToolCall(ToolCallDelta { id, name, arguments_delta })`
       - Parses `usageMetadata`:
         - `promptTokenCount`, `candidatesTokenCount`, `totalTokenCount` -> emit `StreamChunk::Usage(TokenUsage)`
       - Parses `finishReason`: emit `StreamChunk::Done(finish_reason)`
     - Uses `crate::error::parse_error_response` for non-2xx status codes.

2. **Sibling Test File:** `crates/mahcode-provider/src/gemini_tests.rs`
   - Test Gemini request JSON serialization (contents, systemInstruction, tools, thinkingConfig).
   - Test Gemini SSE line parser (text content, thought content, function calls, usage, finish reason).
   - Test error handling with mocked error payload.

3. **Crate Root Integration:** `crates/mahcode-provider/src/lib.rs`
   - `pub mod gemini;`
   - `pub use gemini::{GeminiConfig, GeminiProvider};`
   - `#[cfg(test)] mod gemini_tests;`

4. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Sibling test file `gemini_tests.rs`, never inline at the bottom of `gemini.rs`.
   - File length hard cap 1,000 lines.
   - Run and pass all verification gates:
     `cargo check --workspace`
     `cargo test --workspace`
     `cargo clippy --workspace -- -D warnings`
