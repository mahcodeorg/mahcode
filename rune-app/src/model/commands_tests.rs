use super::commands::{
    COMMAND_CATALOG, CommandName, EnterAction, ParsedCommand, SlashSelection, accept_on_enter,
    filter_commands, parse_slash_command, parse_watchdog_arg, resolve_selection, suggestion_query,
};

fn names(list: &[&super::commands::CommandSuggestion]) -> Vec<&'static str> {
    list.iter().map(|s| s.command).collect()
}

#[test]
fn filter_returns_whole_catalog_in_order_for_empty_query() {
    let filtered = filter_commands("");
    let expected: Vec<&str> = COMMAND_CATALOG.iter().map(|s| s.command).collect();
    assert_eq!(names(&filtered), expected);
    assert_eq!(filtered[0].command, "/model");
}

#[test]
fn filter_prefix_matches_commands_and_aliases_case_insensitively() {
    assert_eq!(
        names(&filter_commands("RE")),
        vec!["/rename", "/refresh-models"]
    );
    assert_eq!(names(&filter_commands("models")), vec!["/model"]);
    assert_eq!(names(&filter_commands("delete-s")), vec!["/delete"]);
    assert_eq!(
        names(&filter_commands("refresh-p")),
        vec!["/refresh-models"]
    );
}

#[test]
fn filter_falls_back_to_substring_when_nothing_has_prefix() {
    assert_eq!(names(&filter_commands("ete")), vec!["/delete"]);
    assert_eq!(names(&filter_commands("act")), vec!["/compact"]);
    assert!(filter_commands("zzz").is_empty());
}

#[test]
fn suggestion_query_is_active_only_for_single_slash_word() {
    assert_eq!(suggestion_query("/"), Some(""));
    assert_eq!(suggestion_query("/wat"), Some("wat"));
    assert_eq!(suggestion_query("/watchdog "), None);
    assert_eq!(suggestion_query("hello /x"), None);
    assert_eq!(suggestion_query("/привет"), Some("привет"));
}

#[test]
fn parse_slash_command_resolves_aliases_and_keeps_arguments() {
    assert_eq!(
        parse_slash_command("/models"),
        Some(ParsedCommand::Command {
            name: CommandName::Model,
            arg: "",
            raw: "/models",
        })
    );
    assert!(matches!(
        parse_slash_command("/delete-session"),
        Some(ParsedCommand::Command {
            name: CommandName::Delete,
            ..
        })
    ));
    assert!(matches!(
        parse_slash_command("/refresh-providers"),
        Some(ParsedCommand::Command {
            name: CommandName::RefreshModels,
            ..
        })
    ));
    assert_eq!(
        parse_slash_command("  /rename  My  Title "),
        Some(ParsedCommand::Command {
            name: CommandName::Rename,
            arg: "My  Title",
            raw: "/rename  My  Title",
        })
    );
    assert_eq!(
        parse_slash_command("/watchdog on"),
        Some(ParsedCommand::Command {
            name: CommandName::Watchdog,
            arg: "on",
            raw: "/watchdog on",
        })
    );
}

#[test]
fn parse_slash_command_treats_paths_and_plain_text_as_messages() {
    assert_eq!(parse_slash_command("/Users/me/file.rs is broken"), None);
    assert_eq!(parse_slash_command("/tmp/x"), None);
    assert_eq!(parse_slash_command("/"), None);
    assert_eq!(parse_slash_command("hello"), None);
    assert_eq!(parse_slash_command("/a.b"), None);
}

#[test]
fn parse_slash_command_flags_unknown_keyword_commands() {
    assert_eq!(
        parse_slash_command("/frobnicate now"),
        Some(ParsedCommand::Unknown {
            raw: "/frobnicate now",
        })
    );
}

#[test]
fn enter_behavior_prefills_only_watchdog() {
    let prefills: Vec<&str> = COMMAND_CATALOG
        .iter()
        .filter(|s| matches!(accept_on_enter(s), EnterAction::Prefill(_)))
        .map(|s| s.command)
        .collect();
    assert_eq!(prefills, vec!["/watchdog"]);
    let watchdog = COMMAND_CATALOG
        .iter()
        .find(|s| s.command == "/watchdog")
        .unwrap();
    assert_eq!(
        accept_on_enter(watchdog),
        EnterAction::Prefill("/watchdog ".to_owned())
    );
    assert_eq!(
        accept_on_enter(&COMMAND_CATALOG[0]),
        EnterAction::Execute("/model")
    );
}

#[test]
fn parse_watchdog_arg_is_strict() {
    assert_eq!(parse_watchdog_arg("on"), Some(true));
    assert_eq!(parse_watchdog_arg("off"), Some(false));
    assert_eq!(parse_watchdog_arg(""), None);
    assert_eq!(parse_watchdog_arg("toggle"), None);
}

#[test]
fn resolve_selection_resets_when_query_changes_and_clamps() {
    let all = filter_commands("");
    let delete_row = all.iter().position(|s| s.command == "/delete").unwrap();
    let stale = SlashSelection {
        query: Some(String::new()),
        index: delete_row,
    };
    assert_eq!(resolve_selection(&stale, Some(""), all.len()), delete_row);

    let compact = filter_commands("compact");
    let index = resolve_selection(&stale, Some("compact"), compact.len());
    assert_eq!(compact[index].command, "/compact");

    assert_eq!(
        resolve_selection(
            &SlashSelection {
                query: Some("m".to_owned()),
                index: 9,
            },
            Some("m"),
            2
        ),
        1
    );
    assert_eq!(
        resolve_selection(
            &SlashSelection {
                query: Some("zz".to_owned()),
                index: 4,
            },
            Some("zz"),
            0
        ),
        0
    );

    for s in COMMAND_CATALOG {
        let q = &s.command[1..];
        let matches = filter_commands(q);
        let idx = resolve_selection(
            &SlashSelection {
                query: None,
                index: 4,
            },
            Some(q),
            matches.len(),
        );
        assert_eq!(matches[idx].command, s.command);
    }
}
