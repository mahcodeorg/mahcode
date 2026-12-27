use super::{folder_display_name, foreign_display_name, safe_name};
use crate::workspace_create::{validate_branch_name, validate_workspace_name};

#[test]
fn only_names_with_other_letters_get_their_own_label() {
    assert_eq!(foreign_display_name(" Новая задача "), Some("Новая задача".into()));
    assert_eq!(foreign_display_name("fix ünï"), Some("fix ünï".into()));
    // ASCII names, and ASCII names with punctuation, keep the old rules.
    for plain in ["calm-river", "../bad", "a b", "Fix — UI", ""] {
        assert_eq!(foreign_display_name(plain), None, "{plain}");
    }
    assert_eq!(foreign_display_name("ж\nж"), None);
    assert_eq!(foreign_display_name(&"ж".repeat(100)).unwrap().chars().count(), 64);
}

#[test]
fn folder_and_branch_names_are_always_safe() {
    for raw in ["Новая задача", "../Ж", "Ж con", "nul ü", "-ü-", "日本語", "Fix Ж UI"] {
        let name = safe_name(raw, &[]);
        assert_eq!(validate_workspace_name(&name).unwrap(), name, "{raw}");
        validate_branch_name(&format!("mahcode/{name}")).unwrap();
        assert!(!["con", "nul"].contains(&name.as_str()), "{raw}");
    }
    assert_eq!(safe_name("Fix Ж UI", &[]), "fix-ui");
    assert_eq!(safe_name("Fix Ж UI", &["fix-ui".into()]), "fix-ui-2");
    assert_eq!(safe_name("Ж con", &[]), "con-ws");
}

#[test]
fn a_folder_in_another_alphabet_keeps_its_letters() {
    assert_eq!(folder_display_name("/p/My Folder Проект ünï"), Some("My Folder Проект ünï".into()));
    assert_eq!(folder_display_name("/p/Проект/plain"), None);
}
