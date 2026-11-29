// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if konvert_lib::early_exit() {
        return;
    }
    konvert_lib::run()
}
