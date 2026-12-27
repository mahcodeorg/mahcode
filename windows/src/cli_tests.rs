use super::*;

fn parsed(args: &[&str]) -> Result<Invocation, String> {
    parse(args.iter().map(OsString::from).collect())
}

#[test]
fn no_argument_opens() {
    assert_eq!(parsed(&[]).unwrap(), Invocation { command: Command::Open, quiet: false });
}

#[test]
fn stop_takes_an_optional_folder_in_any_order() {
    assert_eq!(parsed(&["--stop"]).unwrap().command, Command::Stop(None));
    let found = parsed(&["--dir", "C:\\a b", "--quiet", "--stop"]).unwrap();
    assert_eq!(found.command, Command::Stop(Some("C:\\a b".into())));
    assert!(found.quiet);
}

#[test]
fn folders_and_unknown_arguments_are_checked() {
    assert!(parsed(&["--running"]).is_err());
    assert!(parsed(&["--nope"]).is_err());
}

#[test]
fn closing_the_window_needs_the_folder() {
    let found = parsed(&["--close-window", "C:\\a b", "--quiet"]).unwrap();
    assert_eq!(found.command, Command::CloseWindow("C:\\a b".into()));
    assert!(found.quiet);
    assert!(parsed(&["--close-window"]).is_err());
}
