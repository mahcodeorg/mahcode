use serde_json::json;

use super::*;

#[test]
fn polling_and_sleeping_commands_are_waits() {
    for command in [
        "sleep 60; cat /home/nc/work/x/data/sweep.log | tail -5",
        "sleep 5; tail -c 1500 /tmp/claude-1000/x/tasks/bkaj8zq04.output",
        r#"until grep -q "best PnL config\|panic" /tmp/x/engine.log; do sleep 10; done; sed -n '/^rank/,$p' x.log"#,
        r#"until [ "$(wc -l < data/hourly.log)" -ge 3 ]; do sleep 20; done; cat data/hourly.log"#,
        "while pgrep -f backtest >/dev/null; do sleep 15; done",
        "timeout 300 bash -c 'until [ -s data/dipml/sweep.log ]; do sleep 5; done'; tail -n 5 data/dipml/sweep.log",
        "timeout -s KILL 240 bash -lc 'until grep -q done x.log; do sleep 10; done'",
        "timeout 100 tail -f .tmp/x/rule_top25.txt | head -12",
        "cd /home/nc/work/llm_trading && until grep -q exit x.log; do sleep 5; done",
        "cd /repo; sleep 30 && cat out.log",
        "tail -F server.log",
        "tail --follow=name app.log",
        "wait",
        "gh run watch 12345",
        "gh pr checks 7 --watch",
    ] {
        assert!(is_wait_command(command), "should be a wait: {command}");
    }
}

#[test]
fn real_work_is_never_a_wait() {
    for command in [
        "cargo test --workspace",
        "cd crates && cargo build --release",
        "pkill -f backtest; sleep 2; systemd-run --user -q --unit=dip bash -c 'exec ./backtest'",
        "systemctl --user stop dip-okx; sleep 2; systemctl --user reset-failed dip-okx",
        "tail -n 50 server.log",
        "python3 - <<'EOF'\nimport time\nEOF",
        "timeout 600 cargo test",
        "bash -c 'cargo test'",
        "while read -r line; do echo \"$line\"; done < list.txt",
        "gh run list",
        "",
    ] {
        assert!(!is_wait_command(command), "should not be a wait: {command}");
    }
}

#[test]
fn tool_calls_are_classified_by_tool_and_input() {
    assert!(is_wait_call("Bash", &json!({"command": "sleep 60; cat x.log"})));
    assert!(!is_wait_call("Bash", &json!({"command": "sleep 60; cat x.log", "run_in_background": true})));
    assert!(!is_wait_call("Bash", &json!({"command": "cargo test"})));
    assert!(!is_wait_call("Bash", &json!({})));
    assert!(is_wait_call("TaskOutput", &json!({"task_id": "b1"})));
    assert!(is_wait_call("TaskOutput", &json!({"task_id": "b1", "block": true})));
    assert!(!is_wait_call("TaskOutput", &json!({"task_id": "b1", "block": false})));
    assert!(!is_wait_call("Agent", &json!({"prompt": "wait for the build"})));
    assert!(!is_wait_call("Edit", &json!({})));
}
