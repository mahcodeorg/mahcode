use crate::session_attention::{SessionAttention, derive_attention};

#[test]
fn derive_attention_covers_all_combinations() {
    assert_eq!(derive_attention(false, false), None);
    assert_eq!(
        derive_attention(false, true),
        Some(SessionAttention::Question)
    );
    assert_eq!(
        derive_attention(true, false),
        Some(SessionAttention::Permission)
    );
    assert_eq!(
        derive_attention(true, true),
        Some(SessionAttention::Permission)
    );
}

#[test]
fn session_attention_serde_roundtrip() {
    let permission_json = serde_json::to_string(&SessionAttention::Permission).unwrap();
    assert_eq!(permission_json, "\"permission\"");
    assert_eq!(
        serde_json::from_str::<SessionAttention>(&permission_json).unwrap(),
        SessionAttention::Permission
    );

    let question_json = serde_json::to_string(&SessionAttention::Question).unwrap();
    assert_eq!(question_json, "\"question\"");
    assert_eq!(
        serde_json::from_str::<SessionAttention>(&question_json).unwrap(),
        SessionAttention::Question
    );
}
