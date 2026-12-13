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

#[cfg(feature = "test-clips")]
pub mod test_clips;

enum Compression {
    Enabled,
    #[cfg(feature = "test-clips")]
    Disabled,
}

pub fn run_product() -> color_eyre::Result<()> {
    run_window(|_| {}, Compression::Enabled)
}

#[cfg(feature = "test-clips")]
pub fn run_ui(seed: impl FnOnce(&AppWindow)) -> color_eyre::Result<()> {
    run_window(seed, Compression::Disabled)
}

fn run_window(
    seed: impl FnOnce(&AppWindow),
    compression: Compression,
) -> color_eyre::Result<()> {
    let ui = AppWindow::new()?;
    seed(&ui);
    let importer = Importer::new(&ui)?;
    connect_host(&ui, &importer);
    let compressor = match compression {
        Compression::Enabled => {
            let output_directory = compress::default_output_directory()?;
            let compressor = compression::Compressor::new(&ui, output_directory)?;
            compression::connect_compression(&ui, &compressor);
            Some(compressor)
        }
        #[cfg(feature = "test-clips")]
        Compression::Disabled => None,
    };

    // NOTE: declared last so it joins the drop worker while the window's surface still exists.
    let _wayland_drop = drag_drop::guard();
    let result = ui.run();

    if let Some(mut compressor) = compressor {
        compressor.shutdown();
    }
    drag_drop::detach_wayland_drop();
    result?;
    Ok(())
}

fn connect_host(ui: &AppWindow, importer: &Importer) {
    drag_drop::connect(ui, importer);
    picker::connect(ui, importer);
    clipboard::connect(ui);
}
