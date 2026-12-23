use super::{McpLaunch, installed_path, shell_word};
use crate::dispatch_external::ExternalEngineKind::{Antigravity, ClaudeCode, Codex};

fn launch(port: Option<u16>, data_dir: Option<&str>) -> McpLaunch {
    McpLaunch {
        bin: "/opt/bin/mahcode".into(),
        port,
        data_dir: data_dir.map(str::to_string),
    }
}

#[test]
fn each_engine_gets_its_own_add_command() {
    let plain = launch(None, None);
    assert!(plain.setup_instruction(ClaudeCode).starts_with(
        "run `claude mcp add --scope user local-mahcode -- /opt/bin/mahcode mcp serve`"
    ));
    assert!(plain.setup_instruction(Codex).starts_with(
        "run `codex mcp add local-mahcode -- /opt/bin/mahcode mcp serve`"
    ));
    let agy = plain.setup_instruction(Antigravity);
    assert!(agy.starts_with("run `agy mcp add local-mahcode -- /opt/bin/mahcode mcp serve`"));
    for engine in [ClaudeCode, Codex, Antigravity] {
        assert!(plain.setup_instruction(engine).ends_with("(keep the other servers)"));
    }
}

#[test]
fn non_default_port_and_data_dir_are_passed_along() {
    let custom = launch(Some(5000), Some("/srv/mc data"));
    assert!(custom.setup_instruction(ClaudeCode).contains(
        "local-mahcode -e 'MAHCODE_DATA_DIR=/srv/mc data' -- /opt/bin/mahcode mcp serve --port 5000`"
    ));
    assert!(custom.setup_instruction(Codex).contains(
        "local-mahcode --env 'MAHCODE_DATA_DIR=/srv/mc data' -- /opt/bin/mahcode mcp serve --port 5000`"
    ));
    assert!(custom.setup_instruction(Antigravity).contains(
        "add --env 'MAHCODE_DATA_DIR=/srv/mc data' local-mahcode -- /opt/bin/mahcode mcp serve --port 5000`"
    ));
}

#[test]
fn binary_path_is_stable_and_quoted() {
    assert_eq!(installed_path("/a/mahcode (deleted)"), "/a/mahcode");
    assert_eq!(installed_path("/a/mahcode"), "/a/mahcode");
    assert_eq!(shell_word("/a/it's here"), r"'/a/it'\''s here'");
    assert_eq!(McpLaunch::current(), McpLaunch::current());
}
