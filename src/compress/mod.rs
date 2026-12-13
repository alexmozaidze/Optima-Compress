use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::EncodingOptions;

mod error;
mod files;
mod job;
mod pipeline;
mod plan;

pub(crate) use error::EncodeError;
pub(crate) use files::default_output_directory;
use job::{prepare_job, run_analysis_pass, run_final_pass};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EncodeProgress {
    pub pass: u8,
    pub fraction: f32,
}

// NOTE: the byte counts are asserted by the encode tests; production consumes only the path.
#[derive(Debug)]
pub(crate) struct EncodeReport {
    pub output_path: PathBuf,
    #[cfg_attr(not(test), allow(dead_code))]
    pub output_bytes: u64,
    #[cfg_attr(not(test), allow(dead_code))]
    pub analysis_bytes: u64,
}

#[derive(Debug)]
pub(crate) struct EncodeRequest {
    pub source: PathBuf,
    pub options: EncodingOptions,
    pub audio_stream_indices: Vec<usize>,
}

pub(crate) fn encode(
    request: &EncodeRequest,
    output_directory: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(EncodeProgress),
) -> Result<EncodeReport, EncodeError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(EncodeError::Cancelled);
    }
    let job = prepare_job(request, output_directory, cancel)?;
    let mut report_progress = |pass: u8, within_pass: f32| {
        let fraction = overall_fraction(pass, within_pass);
        progress(EncodeProgress { pass, fraction });
    };
    let analysis_bytes = run_analysis_pass(&job, cancel, &mut report_progress)?;
    let report = run_final_pass(job, analysis_bytes, cancel, &mut report_progress)?;
    report_progress(2, 1.0);

    Ok(report)
}

fn overall_fraction(pass: u8, within_pass: f32) -> f32 {
    if pass == 1 {
        return within_pass * 0.5;
    }

    0.5 + within_pass * 0.5
}

#[cfg(test)]
mod tests;
