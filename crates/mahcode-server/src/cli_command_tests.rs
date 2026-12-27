use super::{parse_npm_cmd_shim, resolve_npm_cmd_shim};

#[test]
fn parses_standard_npm_cmd_shim_for_claude() {
    let shim = r#"@ECHO off
GOTO start
:find_dp0
SET dp0=%~dp0
EXIT /b
:start
SETLOCAL
CALL :find_dp0

IF EXIST "%dp0%\node.exe" (
  SET "_prog=%dp0%\node.exe"
) ELSE (
  SET "_prog=node"
  SET PATHEXT=%PATHEXT:;.JS;=;%
)

endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\@anthropic-ai\claude-code\cli.js" %*
"#;
    assert_eq!(
        parse_npm_cmd_shim(shim).as_deref(),
        Some(r"node_modules\@anthropic-ai\claude-code\cli.js")
    );
}

#[test]
fn parses_npm_cmd_shim_with_mjs_and_tilde_dp0() {
    let shim = r#"@echo off
node "%~dp0\node_modules\@openai\codex\bin\codex.mjs" %*
"#;
    assert_eq!(
        parse_npm_cmd_shim(shim).as_deref(),
        Some(r"node_modules\@openai\codex\bin\codex.mjs")
    );
}

#[test]
fn parses_npm_cmd_shim_with_cjs() {
    let shim = r#"@ECHO off
"%_prog%" "%dp0%\node_modules\agy\bin\cli.cjs" %*
"#;
    assert_eq!(
        parse_npm_cmd_shim(shim).as_deref(),
        Some(r"node_modules\agy\bin\cli.cjs")
    );
}

#[test]
fn ignores_non_npm_batch_files() {
    let shim = r#"@echo off
echo hello world
"%dp0%\helper.exe" %*
"#;
    assert_eq!(parse_npm_cmd_shim(shim), None);
}

#[test]
fn resolves_npm_cmd_shim_against_sibling_node() {
    let dir = tempfile::tempdir().expect("tempdir");
    let script = dir
        .path()
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("cli.js");
    std::fs::create_dir_all(script.parent().unwrap()).expect("mkdir");
    std::fs::write(&script, "// fake").expect("write script");

    let node_name = if cfg!(windows) { "node.exe" } else { "node" };
    let node_bin = dir.path().join(node_name);
    std::fs::write(&node_bin, "#!/bin/sh\n").expect("write node");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&node_bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let shim_path = dir.path().join("claude.cmd");
    std::fs::write(
        &shim_path,
        r#"@ECHO off
"%_prog%" "%dp0%\node_modules\@anthropic-ai\claude-code\cli.js" %*
"#,
    )
    .expect("write shim");

    let resolved = resolve_npm_cmd_shim(&shim_path).expect("resolved shim");
    if cfg!(windows) {
        assert!(
            resolved.0.to_string_lossy().eq_ignore_ascii_case(&node_bin.to_string_lossy()),
            "expected node path {}, got {}",
            node_bin.display(),
            resolved.0.display()
        );
    } else {
        assert_eq!(resolved.0, node_bin);
    }
    assert_eq!(resolved.1, script);
}
