// NOTE: hides the console window of a Windows release build started from a file manager.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    optima_compress::run_product()
}
