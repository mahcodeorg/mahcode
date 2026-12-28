use super::{ShimTarget, parse_npm_cmd_shim, resolve_npm_cmd_shim};

#[test]
fn parses_standard_npm_cmd_shim_for_claude_js() {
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
fn parses_npm_cmd_shim_for_claude_exe() {
    let shim = r#"@ECHO off
GOTO start
:find_dp0
SET dp0=%~dp0
EXIT /b
:start
SETLOCAL
CALL :find_dp0
endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%dp0%\node_modules\@anthropic-ai\claude-code\bin\claude.exe" %*
"#;
    assert_eq!(
        parse_npm_cmd_shim(shim).as_deref(),
        Some(r"node_modules\@anthropic-ai\claude-code\bin\claude.exe")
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
"%dp0%\helper.ps1" %*
"#;
    assert_eq!(parse_npm_cmd_shim(shim), None);
}

#[test]
fn resolves_npm_cmd_shim_exe_directly_without_node() {
    let dir = tempfile::tempdir().expect("tempdir");
    let exe = dir
        .path()
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin")
        .join("claude.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).expect("mkdir");
    std::fs::write(&exe, b"fake-exe").expect("write exe");

    let shim_path = dir.path().join("claude.cmd");
    std::fs::write(
        &shim_path,
        r#"@ECHO off
"%dp0%\node_modules\@anthropic-ai\claude-code\bin\claude.exe" %*
"#,
    )
    .expect("write shim");

    assert_eq!(resolve_npm_cmd_shim(&shim_path), Some(ShimTarget::Exe(exe)));
}

#[test]
fn parses_and_resolves_bundled_node_exe_with_js_script() {
    let dir = tempfile::tempdir().expect("tempdir");
    let node_exe = dir.path().join("node.exe");
    std::fs::write(&node_exe, b"fake-node").expect("write node.exe");
    let script = dir
        .path()
        .join("node_modules")
        .join("@openai")
        .join("codex")
        .join("bin")
        .join("codex.js");
    std::fs::create_dir_all(script.parent().unwrap()).expect("mkdir");
    std::fs::write(&script, "// fake codex").expect("write codex.js");

    let shim = r#"@ECHO off
"%dp0%\node.exe" "%dp0%\node_modules\@openai\codex\bin\codex.js" %*
"#;
    assert_eq!(
        parse_npm_cmd_shim(shim).as_deref(),
        Some(r"node_modules\@openai\codex\bin\codex.js")
    );

    let shim_path = dir.path().join("codex.cmd");
    std::fs::write(&shim_path, shim).expect("write shim");
    assert_eq!(
        resolve_npm_cmd_shim(&shim_path),
        Some(ShimTarget::Script {
            node: node_exe.clone(),
            script: script.clone(),
        })
    );

    // Case-insensitive NODE.EXE with .mjs script.
    let mjs_script = dir
        .path()
        .join("node_modules")
        .join("@openai")
        .join("codex")
        .join("bin")
        .join("codex.mjs");
    std::fs::write(&mjs_script, "// fake codex mjs").expect("write codex.mjs");
    let mjs_shim = r#"@ECHO off
"%dp0%\NODE.EXE" "%dp0%\node_modules\@openai\codex\bin\codex.mjs" %*
"#;
    assert_eq!(
        super::parse_npm_cmd_shim_entry(mjs_shim),
        Some((
            Some("NODE.EXE".to_string()),
            r"node_modules\@openai\codex\bin\codex.mjs".to_string(),
        ))
    );
    let mjs_shim_path = dir.path().join("codex-mjs.cmd");
    std::fs::write(&mjs_shim_path, mjs_shim).expect("write mjs shim");
    if cfg!(windows) {
        assert_eq!(
            resolve_npm_cmd_shim(&mjs_shim_path),
            Some(ShimTarget::Script {
                node: dir.path().join("NODE.EXE"),
                script: mjs_script,
            })
        );
    } else {
        // Case-sensitive filesystem: `NODE.EXE` doesn't exist, falls back to sibling `node.exe`.
        let fallback = resolve_npm_cmd_shim(&mjs_shim_path);
        assert!(!matches!(fallback, Some(ShimTarget::Exe(_))));
    }

    // Bundled node.exe with a non-%dp0% JS path must return None (fall back to cmd.exe).
    let non_dp0_shim = r#"@ECHO off
"%dp0%\node.exe" "C:\abs\path\codex.js" %*
"#;
    assert_eq!(parse_npm_cmd_shim(non_dp0_shim), None);
    let non_dp0_shim_path = dir.path().join("codex-abs.cmd");
    std::fs::write(&non_dp0_shim_path, non_dp0_shim).expect("write non-dp0 shim");
    assert_eq!(resolve_npm_cmd_shim(&non_dp0_shim_path), None);

    // Standalone native codex.exe with no JS script remains ShimTarget::Exe.
    let native_exe = dir
        .path()
        .join("node_modules")
        .join("@openai")
        .join("codex")
        .join("bin")
        .join("codex.exe");
    std::fs::write(&native_exe, b"fake-native").expect("write codex.exe");
    let native_shim = dir.path().join("codex-native.cmd");
    std::fs::write(
        &native_shim,
        r#"@ECHO off
"%dp0%\node_modules\@openai\codex\bin\codex.exe" %*
"#,
    )
    .expect("write native shim");
    assert_eq!(
        resolve_npm_cmd_shim(&native_shim),
        Some(ShimTarget::Exe(native_exe))
    );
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

    match resolve_npm_cmd_shim(&shim_path).expect("resolved shim") {
        ShimTarget::Script { node, script: resolved_script } => {
            if cfg!(windows) {
                assert!(
                    node.to_string_lossy().eq_ignore_ascii_case(&node_bin.to_string_lossy()),
                    "expected node path {}, got {}",
                    node_bin.display(),
                    node.display()
                );
            } else {
                assert_eq!(node, node_bin);
            }
            assert_eq!(resolved_script, script);
        }
        other => panic!("expected ShimTarget::Script, got {other:?}"),
    }
}

/// Real Windows integration test: uses `npm` to generate authentic `.cmd` shims
/// for both an `.exe` bin package (matching `@anthropic-ai/claude-code` 2.1.358)
/// and a `.js` bin package (matching `@openai/codex`), then runs both through
/// `command_for` with a multi-line argument.
#[cfg(windows)]
#[tokio::test]
async fn real_npm_cmd_shims_pass_multiline_args_for_exe_and_js() {
    use std::process::Stdio;

    let Some(npm) = mahcode_core::platform::find_executable_in_path("npm") else {
        return;
    };

    let root = tempfile::tempdir().expect("tempdir");
    let prefix = root.path().join("prefix");
    std::fs::create_dir_all(&prefix).expect("mkdir prefix");

    // 1. Build a tiny local .exe that prints JSON-encoded argv lines.
    let helper_src = root.path().join("echo_args.rs");
    let exe_pkg = root.path().join("fake-claude-pkg");
    let exe_bin_dir = exe_pkg.join("bin");
    std::fs::create_dir_all(&exe_bin_dir).expect("mkdir exe pkg");
    std::fs::write(
        &helper_src,
        "fn main() { for a in std::env::args().skip(1) { println!(\"{a:?}\"); } }\n",
    )
    .expect("write helper src");
    let rustc_status = std::process::Command::new("rustc")
        .args(["--edition=2021", "-O", "-o"])
        .arg(exe_bin_dir.join("claude.exe"))
        .arg(&helper_src)
        .status()
        .expect("rustc compiles echo_args helper");
    assert!(rustc_status.success(), "rustc failed");
    std::fs::write(
        exe_pkg.join("package.json"),
        r#"{"name":"fake-claude-cli","version":"1.0.0","bin":{"fake-claude":"bin/claude.exe"}}"#,
    )
    .expect("write exe package.json");

    // 2. Build a tiny local .js package that prints JSON-encoded argv lines.
    let js_pkg = root.path().join("fake-codex-pkg");
    let js_bin_dir = js_pkg.join("bin");
    std::fs::create_dir_all(&js_bin_dir).expect("mkdir js pkg");
    std::fs::write(
        js_bin_dir.join("codex.js"),
        "#!/usr/bin/env node\nconsole.log(JSON.stringify(process.argv.slice(2)));\n",
    )
    .expect("write codex.js");
    std::fs::write(
        js_pkg.join("package.json"),
        r#"{"name":"fake-codex-cli","version":"1.0.0","bin":{"fake-codex":"bin/codex.js"}}"#,
    )
    .expect("write js package.json");

    let install_status = std::process::Command::new(&npm)
        .args(["install", "--global", "--prefix"])
        .arg(&prefix)
        .arg(&exe_pkg)
        .arg(&js_pkg)
        .status()
        .expect("npm install local fake packages");
    assert!(install_status.success(), "npm install failed");

    let multiline = "line 1\nline 2\nline 3";

    // Test real npm-generated .exe shim.
    let exe_shim = prefix.join("fake-claude.cmd");
    assert!(exe_shim.is_file(), "expected npm shim at {}", exe_shim.display());
    assert!(
        matches!(resolve_npm_cmd_shim(&exe_shim), Some(ShimTarget::Exe(_))),
        "expected Exe shim target for {}",
        exe_shim.display()
    );
    let exe_out = super::command_for(&exe_shim)
        .arg("--append-system-prompt")
        .arg(multiline)
        .stdin(Stdio::null())
        .output()
        .await
        .expect("run unwrapped .exe shim");
    let exe_stdout = String::from_utf8_lossy(&exe_out.stdout);
    let exe_stderr = String::from_utf8_lossy(&exe_out.stderr);
    assert!(
        exe_out.status.success(),
        "exe shim failed: stdout={exe_stdout} stderr={exe_stderr}"
    );
    assert!(
        !exe_stderr.to_ascii_lowercase().contains("batch file arguments"),
        "stderr hit batch file bug: {exe_stderr}"
    );
    assert!(
        exe_stdout.contains(r#""line 1\nline 2\nline 3""#),
        "multiline arg corrupted: {exe_stdout}"
    );

    // Test real npm-generated .js shim.
    let js_shim = prefix.join("fake-codex.cmd");
    assert!(js_shim.is_file(), "expected npm shim at {}", js_shim.display());
    assert!(
        matches!(resolve_npm_cmd_shim(&js_shim), Some(ShimTarget::Script { .. })),
        "expected Script shim target for {}",
        js_shim.display()
    );
    let js_out = super::command_for(&js_shim)
        .arg("--append-system-prompt")
        .arg(multiline)
        .stdin(Stdio::null())
        .output()
        .await
        .expect("run unwrapped .js shim");
    let js_stdout = String::from_utf8_lossy(&js_out.stdout);
    let js_stderr = String::from_utf8_lossy(&js_out.stderr);
    assert!(
        js_out.status.success(),
        "js shim failed: stdout={js_stdout} stderr={js_stderr}"
    );
    assert!(
        !js_stderr.to_ascii_lowercase().contains("batch file arguments"),
        "stderr hit batch file bug: {js_stderr}"
    );
    assert!(
        js_stdout.contains(r#""line 1\nline 2\nline 3""#),
        "multiline arg corrupted: {js_stdout}"
    );
}
