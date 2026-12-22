//! Unit tests for combine lock registry and cancellation token management.

use mahcode_core::SessionId;
use uuid::Uuid;

use super::*;

#[test]
fn locks_register_update_and_release_by_job() {
    let job_id = Uuid::new_v4().to_string();
    let other_job = Uuid::new_v4().to_string();
    let s1 = SessionId::new();
    let s2 = SessionId::new();
    let s3 = SessionId::new();

    register_combine_locks(
        &[s1, s2],
        ActiveCombine {
            job_id: job_id.clone(),
            stage: "summarizing".into(),
            completed: 0,
            total: 2,
            status: "summarizing".into(),
            error: None,
        },
    );
    register_combine_locks(
        &[s3],
        ActiveCombine {
            job_id: other_job.clone(),
            stage: "paused".into(),
            completed: 0,
            total: 1,
            status: "paused".into(),
            error: Some("err".into()),
        },
    );

    assert_eq!(active_combine(&s1).unwrap().completed, 0);
    update_combine_locks(
        &[s1, s2],
        ActiveCombine {
            job_id: job_id.clone(),
            stage: "synthesizing".into(),
            completed: 2,
            total: 2,
            status: "synthesizing".into(),
            error: None,
        },
    );
    assert_eq!(active_combine(&s2).unwrap().stage, "synthesizing");

    let unlocked = release_combine_locks_for_job(&job_id);
    assert_eq!(unlocked.len(), 2);
    assert!(active_combine(&s1).is_none());
    assert!(active_combine(&s2).is_none());
    assert!(active_combine(&s3).is_some());

    release_combine_locks(&[s3]);
    assert!(active_combine(&s3).is_none());
}

#[test]
fn cancel_token_lifecycle() {
    let job_id = Uuid::new_v4().to_string();
    let t1 = register_cancel_token(&job_id);
    assert!(!t1.is_cancelled());
    let t2 = register_cancel_token(&job_id);
    assert!(t1.is_cancelled());
    assert!(!t2.is_cancelled());
    assert!(cancel_and_remove_token(&job_id));
    assert!(t2.is_cancelled());
    assert!(!cancel_and_remove_token(&job_id));
}
