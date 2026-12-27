//! Windows console events and the liveness check behind the PID file.

use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close, ctrl_shutdown};

/// Wait for Ctrl+C, Ctrl+Break, the console window closing or the system
/// shutting down. After the last two Windows gives the process a few seconds.
pub(super) async fn wait_for_shutdown() {
    let failed = "failed to install a console handler";
    let mut interrupt = ctrl_c().expect(failed);
    let mut stop = ctrl_break().expect(failed);
    let mut close = ctrl_close().expect(failed);
    let mut shutdown = ctrl_shutdown().expect(failed);
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = stop.recv() => {}
        _ = close.recv() => {}
        _ = shutdown.recv() => {}
    }
}

/// Whether the daemon recorded in the PID file still runs. A reused pid of
/// another program does not count.
pub(super) fn process_is_alive(pid: u32) -> bool {
    mahcode_tools::process_tree::runs_this_program(pid)
}
