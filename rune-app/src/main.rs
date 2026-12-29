//! `mahcode-app [--url <daemon>] [--fixtures <dir>] [--bot <name>]`, plus Rune's headless flags
//! (`--snap`, `--tree`, `--script`, `--size`, `--theme`); `--gallery` shows the components.

fn main() {
    mahcode_app::app_entry::run();
}
