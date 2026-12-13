// NOTE: no console window for Windows release builds started from a file manager. Ignored elsewhere.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    optima_compress::run_product()
}
