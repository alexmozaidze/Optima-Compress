fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    optima_compress::run_ui(optima_compress::test_clips::install)
}
