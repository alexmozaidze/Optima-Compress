use std::error::Error;

use import::Importer;

slint::include_modules!();

mod clip_view;
mod clipboard;
mod compress;
mod compression;
mod drag_drop;
mod feedback;
mod import;
mod media;
mod picker;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod import_tests;

#[cfg(feature = "test-clips")]
pub mod test_clips;

pub fn run_product() -> Result<(), Box<dyn Error>> {
    let ui = AppWindow::new()?;
    let importer = Importer::new(&ui)?;
    connect_host(&ui, &importer);
    let output_directory = compress::default_output_directory()?;
    let mut compressor = compression::Compressor::new(&ui, output_directory)?;
    compression::connect_compression(&ui, &compressor);

    let result = ui.run();

    compressor.shutdown();
    drag_drop::detach_wayland_drop();
    result?;
    Ok(())
}

pub fn run_ui(seed: impl FnOnce(&AppWindow)) -> Result<(), Box<dyn Error>> {
    let ui = AppWindow::new()?;
    seed(&ui);
    let importer = Importer::new(&ui)?;
    connect_host(&ui, &importer);

    let result = ui.run();

    drag_drop::detach_wayland_drop();
    result?;
    Ok(())
}

fn connect_host(ui: &AppWindow, importer: &Importer) {
    drag_drop::connect(ui, importer);
    picker::connect(ui, importer);
    clipboard::connect(ui);
}
