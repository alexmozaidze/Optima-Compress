use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::EncodeError;
use super::plan::VideoEncoder;

static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(1);

const X264_CACHE_FILE: &str = "x264-two-pass";

#[derive(Debug)]
pub(super) struct JobFiles {
    directory: PathBuf,
    output_directory: PathBuf,
    stem: String,
    keep_directory: bool,
    pub(super) temporary_output: PathBuf,
    pub(super) analysis_output: PathBuf,
    pub(super) encoder_cache: PathBuf,
}

impl JobFiles {
    pub(super) fn new(output_directory: &Path, source: &Path) -> Result<Self, EncodeError> {
        std::fs::create_dir_all(output_directory)
            .map_err(|source| EncodeError::OutputDirectory { source })?;
        let directory = create_job_directory(output_directory)?;
        let stem = source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| String::from("video"));

        Ok(Self {
            temporary_output: directory.join("output.mp4"),
            analysis_output: directory.join("analysis.av1"),
            encoder_cache: directory.join(X264_CACHE_FILE),
            output_directory: output_directory.to_path_buf(),
            stem,
            keep_directory: false,
            directory,
        })
    }

    pub(super) fn pass1_bytes(&self, encoder: VideoEncoder) -> Result<u64, EncodeError> {
        if encoder.writes_analysis_file() {
            return file_length(&self.analysis_output);
        }
        let entries = std::fs::read_dir(&self.directory)
            .map_err(|source| EncodeError::AnalysisData { source })?;
        let mut total = 0;
        for entry in entries {
            let entry = entry.map_err(|source| EncodeError::AnalysisData { source })?;
            let file_name = entry.file_name();
            let is_encoder_cache = file_name.to_string_lossy().starts_with(X264_CACHE_FILE);
            if !is_encoder_cache {
                continue;
            }
            let metadata = entry
                .metadata()
                .map_err(|source| EncodeError::AnalysisData { source })?;
            if metadata.is_file() {
                total += metadata.len();
            }
        }

        Ok(total)
    }

    pub(super) fn finalize(mut self) -> Result<(PathBuf, u64), EncodeError> {
        let output_bytes = std::fs::metadata(&self.temporary_output)
            .map_err(|source| EncodeError::ReadOutput { source })?
            .len();
        let mut attempt = 1;
        loop {
            let destination = match attempt {
                1 => self.output_directory.join(format!("{}.mp4", self.stem)),
                _ => self
                    .output_directory
                    .join(format!("{}-{attempt}.mp4", self.stem)),
            };
            match publish(&self.temporary_output, &destination) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&self.temporary_output);
                    return Ok((destination, output_bytes));
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => {
                    self.keep_directory = true;
                    return Err(EncodeError::Finalize {
                        destination,
                        temporary: self.temporary_output.clone(),
                        source: error,
                    });
                }
            }
        }
    }
}

fn file_length(path: &Path) -> Result<u64, EncodeError> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
        Err(source) => Err(EncodeError::AnalysisData { source }),
    }
}

fn create_job_directory(output_directory: &Path) -> Result<PathBuf, EncodeError> {
    let job_id = NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed);
    let mut attempt = 0;
    loop {
        let candidate =
            output_directory.join(format!(".optima-{}-{job_id}-{attempt}", std::process::id()));
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => attempt += 1,
            Err(source) => return Err(EncodeError::TemporaryDirectory { source }),
        }
    }
}

impl Drop for JobFiles {
    fn drop(&mut self) {
        if !self.keep_directory {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }
}

fn publish(source: &Path, destination: &Path) -> std::io::Result<()> {
    match std::fs::hard_link(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(error),
        Err(_) => publish_by_copy(source, destination),
    }
}

// NOTE: the copy fallback is exercised directly by the file tests as well as by publish.
pub(super) fn publish_by_copy(source: &Path, destination: &Path) -> std::io::Result<()> {
    let mut input = File::open(source)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    let result = std::io::copy(&mut input, &mut output).map(|_| ());
    if result.is_err() {
        let _ = std::fs::remove_file(destination);
    }

    result
}

pub(crate) fn default_output_directory() -> Result<PathBuf, EncodeError> {
    #[cfg(windows)]
    return windows_output_directory();
    #[cfg(not(windows))]
    return unix_output_directory();
}

#[cfg(windows)]
fn windows_output_directory() -> Result<PathBuf, EncodeError> {
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return Err(EncodeError::MissingHomeDirectory);
    };
    Ok(PathBuf::from(home).join("Videos").join("Compressed"))
}

#[cfg(not(windows))]
fn unix_output_directory() -> Result<PathBuf, EncodeError> {
    let Some(home) = std::env::var_os("HOME") else {
        return Err(EncodeError::MissingHomeDirectory);
    };
    Ok(PathBuf::from(home).join("Videos").join("Compressed"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::publish;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn publish_falls_back_when_hard_links_cross_devices() {
        let source_directory = std::path::Path::new("/dev/shm");
        if !source_directory.is_dir() {
            return;
        }
        let destination_directory = std::env::temp_dir();
        if std::fs::metadata(source_directory)
            .expect("source mount")
            .dev()
            == std::fs::metadata(&destination_directory)
                .expect("destination mount")
                .dev()
        {
            return;
        }
        let source = source_directory.join(format!("optima-publish-{}.bin", std::process::id()));
        let destination =
            destination_directory.join(format!("optima-publish-{}.bin", std::process::id()));
        std::fs::write(&source, b"encoded").expect("write source");
        let _ = std::fs::remove_file(&destination);

        publish(&source, &destination).expect("copy fallback across devices");

        assert_eq!(std::fs::read(&destination).unwrap(), b"encoded");
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&destination);
    }
}
