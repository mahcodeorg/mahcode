use super::{RunAs, RunAsAction, decide, parse_run_as};

const TARGET: RunAs = RunAs {
    uid: 1000,
    gid: 1000,
};

#[test]
fn parses_uid_and_gid() {
    assert_eq!(parse_run_as("1000:1000"), Ok(TARGET));
    assert_eq!(
        parse_run_as(" 1001 : 2002 \n"),
        Ok(RunAs {
            uid: 1001,
            gid: 2002
        })
    );
}

#[test]
fn rejects_malformed_values() {
    for raw in [
        "1000",
        "",
        ":",
        "abc:1000",
        "1000:abc",
        "-1:1000",
        "1000:1000:1",
    ] {
        let error = parse_run_as(raw).expect_err(raw);
        assert!(error.contains("MAHCODE_RUN_AS"), "{error}");
    }
}

#[test]
fn rejects_root_targets() {
    assert!(parse_run_as("0:1000").is_err());
    assert!(parse_run_as("1000:0").is_err());
    assert!(parse_run_as("0:0").is_err());
}

#[test]
fn no_request_keeps_identity() {
    assert_eq!(decide(None, 0, 0, 0), Ok(RunAsAction::Keep));
    assert_eq!(decide(None, 501, 501, 20), Ok(RunAsAction::Keep));
}

#[test]
fn root_drops_to_target() {
    assert_eq!(decide(Some(TARGET), 0, 0, 0), Ok(RunAsAction::Drop(TARGET)));
    // Effective root (e.g. setuid binary) also drops.
    assert_eq!(
        decide(Some(TARGET), 1000, 0, 1000),
        Ok(RunAsAction::Drop(TARGET))
    );
}

#[test]
fn already_target_is_a_no_op() {
    assert_eq!(
        decide(Some(TARGET), 1000, 1000, 1000),
        Ok(RunAsAction::AlreadyTarget)
    );
}

#[test]
fn non_root_other_identity_is_an_error() {
    let error = decide(Some(TARGET), 1001, 1001, 1001).expect_err("not root");
    assert!(error.contains("requires starting as root"), "{error}");
    assert!(error.contains("1000:1000"), "{error}");
    // Matching uid but different gid cannot be fixed without root either.
    assert!(decide(Some(TARGET), 1000, 1000, 50).is_err());
}
