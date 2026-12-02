#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() {
    #[cfg(not(target_family = "wasm"))]
    collect_metadata_gpui::run();
}
