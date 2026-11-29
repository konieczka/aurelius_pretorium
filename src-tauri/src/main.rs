// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Run through a link named `pretorium`, this binary is the CLI
    if let Some(code) = fleet_command_lib::cli::from_argv() {
        std::process::exit(code);
    }
    fleet_command_lib::run()
}
