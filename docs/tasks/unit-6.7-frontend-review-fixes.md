# Unit 6.7: Frontend Review Polish Fixes

## Objective
Apply the high-value polish items identified by the `frontend-reviewer` audit (verdict: PASS):
1. `frontend/src/components/modals/SessionsModal.tsx`:
   - Add `aria-label="Search sessions"` to the search input.
2. `frontend/src/components/modals/ModelPickerModal.tsx`:
   - Add `aria-label="Search models or providers"` to the search input.
3. `frontend/src/components/modals/QuestionModal.tsx`:
   - Add `aria-label="Write in your own answer"` to the write-in input.
4. `frontend/src/components/chat/ChatTranscript.tsx`:
   - Add `role="status" aria-live="polite"` to the error banner container.
5. `frontend/src/components/ui/Toast.tsx`:
   - Add `role="status" aria-live="polite"` to the toast container.
6. `frontend/src/components/sidebar/Sidebar.tsx`:
   - Add `aria-label={collapsed ? "Expand telemetry sidebar" : "Collapse telemetry sidebar"}` and `aria-expanded={!collapsed}` to the collapse button.
7. `frontend/src/App.tsx`:
   - In `handleResume`, add `clearInterruptedSubagents` to the `useCallback` dependency array.

## Verification
- `cd frontend && npm run build` (tsc && vite build)
- `cd frontend && npm run lint`
- `cargo test -p mahcode-server --features web-ui`
