use std::error::Error;

use crate::compress::EncodeError;

use super::{bool_error, io_error};

#[test]
fn compression_errors_keep_their_pipeline_context() {
    assert_eq!(
        EncodeError::ElementCreate {
            name: "x264enc",
            source: bool_error(),
        }
        .to_string(),
        "Compression failed: Cannot create x264enc: link refused"
    );
    assert_eq!(
        EncodeError::PassFailed {
            pass: 2,
            message: String::from("decode error"),
            debug: None,
        }
        .to_string(),
        "Compression failed: Pass 2 failed: decode error (None)"
    );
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
