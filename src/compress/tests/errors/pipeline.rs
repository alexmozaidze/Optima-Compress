use std::error::Error;

use crate::compress::EncodeError;

use super::{bool_error, io_error};

#[test]
fn compression_errors_keep_their_pipeline_context() {
    let pipeline_errors = [
        (
            EncodeError::Mp4VideoTrack,
            "Compression failed: Cannot create the MP4 video track.",
        ),
        (
            EncodeError::MissingSinkPad,
            "Compression failed: A compression branch has no sink pad.",
        ),
        (
            EncodeError::AudioTrackOutput { position: 1 },
            "Compression failed: Cannot create audio track 1.",
        ),
        (
            EncodeError::AnalysisMissing,
            "Compression failed: Pass 1 did not produce encoder analysis data.",
        ),
        (
            EncodeError::PassFailed {
                pass: 2,
                message: String::from("decode error"),
                debug: None,
            },
            "Compression failed: Pass 2 failed: decode error (None)",
        ),
        (
            EncodeError::PassFailed {
                pass: 1,
                message: String::from("decode error"),
                debug: Some(String::from("debug detail")),
            },
            "Compression failed: Pass 1 failed: decode error (Some(\"debug detail\"))",
        ),
        (
            EncodeError::VideoBranchBuild {
                source: bool_error(),
            },
            "Compression failed: Cannot build the video branch: link refused",
        ),
        (
            EncodeError::ElementCreate {
                name: "x264enc",
                source: bool_error(),
            },
            "Compression failed: Cannot create x264enc: link refused",
        ),
        (
            EncodeError::AudioTrackAdd {
                position: 2,
                source: bool_error(),
            },
            "Compression failed: Cannot add audio track 2: link refused",
        ),
    ];

    for (error, message) in pipeline_errors {
        assert_eq!(error.to_string(), message, "{error:?}");
    }
}

#[test]
fn a_finalize_failure_keeps_the_filesystem_error_as_its_source() {
    let finalize = EncodeError::Finalize {
        destination: std::path::PathBuf::from("/videos/Compressed/clip.mp4"),
        temporary: std::path::PathBuf::from("/videos/Compressed/.optima-1/output.mp4"),
        source: io_error(),
    };

    assert_eq!(
        finalize.to_string(),
        "Cannot finalize the compressed video at /videos/Compressed/clip.mp4: \
         no write access. The encoded file is at \
         /videos/Compressed/.optima-1/output.mp4."
    );
    assert!(
        finalize.source().is_some(),
        "a finalize failure must keep the filesystem error as its source"
    );
}

#[test]
fn filesystem_errors_keep_the_underlying_os_error() {
    assert_eq!(
        EncodeError::OutputDirectory { source: io_error() }.to_string(),
        "Cannot create the output directory: no write access"
    );
    assert_eq!(
        EncodeError::TemporaryDirectory { source: io_error() }.to_string(),
        "Cannot create a temporary compression directory: no write access"
    );
    assert_eq!(
        EncodeError::AnalysisData { source: io_error() }.to_string(),
        "Cannot read the encoder analysis data: no write access"
    );
    assert_eq!(
        EncodeError::NonUtf8Path.to_string(),
        "The compression path is not valid UTF-8."
    );
    assert_eq!(
        EncodeError::MissingHomeDirectory.to_string(),
        "Cannot find the home directory for compressed videos."
    );
}
