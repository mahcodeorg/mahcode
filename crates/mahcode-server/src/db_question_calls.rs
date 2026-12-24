//! Question tool-call persistence: attaching a user's structured-question
//! answer to the original pending tool call exactly once.

use mahcode_core::{MessageId, SessionId};

use crate::db::{Database, params};
use crate::error::ServerError;

impl Database {
    /// Attach an answer to the original question call exactly once.
    pub fn answer_question_call(
        &self,
        session_id: &SessionId,
        message_id: MessageId,
        call_id: &str,
        answer: &str,
    ) -> Result<bool, ServerError> {
        let persisted_id = format!("{message_id}:{call_id}");
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE tool_calls SET result = ?1, is_error = 0
             WHERE id = ?2 AND session_id = ?3 AND message_id = ?4
               AND tool_name = 'question' AND result IS NULL",
            params![answer, persisted_id, session_id.0, message_id.0],
        )?;
        Ok(changed == 1)
    }

    /// Whether the question call has its answer.
    pub(crate) fn question_answered(
        &self,
        message_id: MessageId,
        call_id: &str,
    ) -> Result<bool, ServerError> {
        let conn = self.lock();
        let answered: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM tool_calls WHERE id = ?1 AND result IS NOT NULL)",
            params![format!("{message_id}:{call_id}")],
            |row| row.get(0),
        )?;
        Ok(answered != 0)
    }
}
