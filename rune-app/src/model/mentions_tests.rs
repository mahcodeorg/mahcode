use super::mentions::{
    CatalogSource, Mention, MentionItem, MentionKind, SkillEntry, active_mention,
    active_path_mention, apply_mention, filter_mentions, mention_matches, merge_catalog,
};

fn item(kind: MentionKind, name: &str) -> MentionItem {
    MentionItem {
        kind,
        name: name.to_owned(),
        description: String::new(),
        source: None,
    }
}

#[test]
fn active_mention_finds_token_around_caret() {
    let text = "try @code-review please";
    let mention = active_mention(text, 14).unwrap();
    assert_eq!(mention.query, "code-review");
    assert_eq!(&text[mention.start..mention.end], "@code-review");
}

#[test]
fn active_mention_allows_empty_and_excludes_emails_and_word_glue() {
    assert_eq!(active_mention("use @ here", 5).unwrap().query, "");
    assert_eq!(
        active_mention("@", 1),
        Some(Mention {
            start: 0,
            end: 1,
            query: String::new(),
        })
    );
    assert_eq!(active_mention("mail a@b.com", 8), None);
    assert_eq!(active_mention("v1.@x", 5), None);
    assert_eq!(active_mention("ä@x", "ä@x".len()), None);
    // Cyrillic and combining characters
    assert_eq!(active_mention("привет@x", "привет@x".len()), None);
    assert_eq!(
        active_mention("привет @sk", "привет @sk".len())
            .unwrap()
            .query,
        "sk"
    );
    // Precomposed vs combining accent before @
    assert_eq!(active_mention("é@x", "é@x".len()), None);
    assert_eq!(
        active_mention("e\u{0301} @sk", "e\u{0301} @sk".len())
            .unwrap()
            .query,
        "sk"
    );
}

#[test]
fn active_mention_closes_on_whitespace_or_other_chars() {
    assert_eq!(active_mention("@foo bar", 8), None);
    assert_eq!(active_mention("@foo/bar", 8), None);
    assert_eq!(active_mention("no mention", 4), None);
}

#[test]
fn active_mention_works_after_newlines_brackets_and_emoji() {
    assert_eq!(active_mention("line\n@ski", 9).unwrap().query, "ski");
    assert_eq!(active_mention("(@ab", 4).unwrap().query, "ab");
    let emoji = "😀 @sk";
    assert_eq!(
        active_mention(emoji, emoji.len()).unwrap().start,
        "😀 ".len()
    );
    // Out-of-bounds or mid-codepoint cursor safely returns None.
    assert_eq!(active_mention(emoji, 1), None);
    assert_eq!(active_mention(emoji, emoji.len() + 1), None);
}

#[test]
fn filter_mentions_ranks_prefix_substring_subsequence() {
    let items: Vec<MentionItem> = [
        "review",
        "code-review",
        "reviewer-x",
        "rust-verify",
        "other",
    ]
    .into_iter()
    .map(|n| item(MentionKind::Skill, n))
    .collect();
    let rev: Vec<String> = filter_mentions(&items, "rev")
        .into_iter()
        .map(|i| i.name)
        .collect();
    assert_eq!(rev, vec!["review", "reviewer-x", "code-review"]);

    let rvfy: Vec<String> = filter_mentions(&items, "rvfy")
        .into_iter()
        .map(|i| i.name)
        .collect();
    assert_eq!(rvfy, vec!["rust-verify"]);

    assert_eq!(filter_mentions(&items, "REV").len(), 3);
}

#[test]
fn filter_mentions_returns_everything_sorted_for_empty_query() {
    let items: Vec<MentionItem> = [
        "review",
        "code-review",
        "reviewer-x",
        "rust-verify",
        "other",
    ]
    .into_iter()
    .map(|n| item(MentionKind::Skill, n))
    .collect();
    let sorted: Vec<String> = filter_mentions(&items, "")
        .into_iter()
        .map(|i| i.name)
        .collect();
    assert_eq!(
        sorted,
        vec![
            "code-review",
            "other",
            "review",
            "reviewer-x",
            "rust-verify"
        ]
    );
}

#[test]
fn mention_matches_lists_skills_before_agents() {
    let catalog = vec![
        MentionItem {
            kind: MentionKind::Agent,
            name: "planner".to_owned(),
            description: String::new(),
            source: Some(CatalogSource::User),
        },
        MentionItem {
            kind: MentionKind::Skill,
            name: "plan-it".to_owned(),
            description: String::new(),
            source: Some(CatalogSource::Builtin),
        },
    ];
    let kinds: Vec<MentionKind> = mention_matches(&catalog, "pl")
        .into_iter()
        .map(|i| i.kind)
        .collect();
    assert_eq!(kinds, vec![MentionKind::Skill, MentionKind::Agent]);
}

#[test]
fn apply_mention_inserts_tokens_and_spaces_like_web() {
    let text = "use @rev now";
    let m = active_mention(text, 8).unwrap();
    assert_eq!(
        apply_mention(text, &m, MentionKind::Skill, "review"),
        ("use @review now".to_owned(), 12)
    );

    let m2 = Mention {
        start: 0,
        end: 1,
        query: String::new(),
    };
    assert_eq!(
        apply_mention("@", &m2, MentionKind::Skill, "automations"),
        ("@automations ".to_owned(), 13)
    );

    let mid = "@revxyz";
    assert_eq!(
        apply_mention(
            mid,
            &active_mention(mid, 4).unwrap(),
            MentionKind::Skill,
            "review"
        )
        .0,
        "@review "
    );

    let path_text = "check @src/ma now";
    let pm = active_path_mention(path_text, 13).unwrap();
    assert_eq!(
        apply_mention(path_text, &pm, MentionKind::File, "src/main.rs"),
        ("check @src/main.rs now".to_owned(), 19)
    );

    let space_m = Mention {
        start: 0,
        end: 3,
        query: "my".to_owned(),
    };
    assert_eq!(
        apply_mention("@my", &space_m, MentionKind::File, "my folder/file name.ts"),
        ("@\"my folder/file name.ts\" ".to_owned(), 26)
    );

    // Directory: no trailing space, trailing slash preserved
    assert_eq!(
        apply_mention("@sr", &space_m, MentionKind::Dir, "src"),
        ("@src/".to_owned(), 5)
    );
    let dir_m = Mention {
        start: 3,
        end: 10,
        query: "sr/sub".to_owned(),
    };
    assert_eq!(
        apply_mention("in @sr/sub rest", &dir_m, MentionKind::Dir, "src/sub/"),
        ("in @src/sub/ rest".to_owned(), 12)
    );

    // Emoji + Cyrillic before mention preserves UTF-8 byte cursor
    let unicode = "😀 привет @rev";
    let um = active_mention(unicode, unicode.len()).unwrap();
    let (res, cur) = apply_mention(unicode, &um, MentionKind::Skill, "review");
    assert_eq!(res, "😀 привет @review ");
    assert_eq!(cur, res.len());
}

#[test]
fn active_path_mention_accepts_paths_and_excludes_emails() {
    let text = "open @src/lib/a.test+1.ts here";
    assert_eq!(
        active_path_mention(text, 25),
        Some(Mention {
            start: 5,
            end: 25,
            query: "src/lib/a.test+1.ts".to_owned(),
        })
    );
    assert_eq!(active_path_mention("mail a@b.com", 12), None);
    assert_eq!(active_path_mention("v1.@src/a.rs", 12), None);
    assert_eq!(active_path_mention("@src/main.rs ", 13), None);
    assert_eq!(active_path_mention("@foo@bar", 8), None);
    assert_eq!(active_path_mention("@src", 0), None);
}

#[test]
fn merge_catalog_keeps_skills_when_agents_fail_and_errors_when_both_fail() {
    let ok = merge_catalog(
        Ok(vec![SkillEntry {
            name: "a".to_owned(),
            description: String::new(),
            source: CatalogSource::User,
        }]),
        Err("404 Not Found".to_owned()),
    )
    .unwrap();
    assert_eq!(ok.len(), 1);
    assert_eq!(ok[0].name, "a");

    let err = merge_catalog(Err("404 Not Found".to_owned()), Err("500".to_owned())).unwrap_err();
    assert!(err.contains("404"));
}
