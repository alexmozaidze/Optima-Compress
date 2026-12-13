use std::error::Error;

use gstreamer as gst;

use crate::compress::EncodeError;
use crate::media::{InspectError, VideoError};

fn io_error() -> std::io::Error {
    std::io::Error::other("no write access")
}

fn bool_error() -> gst::glib::BoolError {
    gst::glib::bool_error!("link refused")
}

#[test]
fn encode_errors_state_their_context_and_keep_their_source() {
    let option_errors = [
        (
            EncodeError::TargetSizeTooLarge,
            "Invalid compression options: The target size is too large.",
        ),
        (
            EncodeError::TargetTooSmall,
            "Invalid compression options: The target size is too small for the selected audio \
             and video duration.",
        ),
        (
            EncodeError::Rav1eBitrateTooLarge,
            "Invalid compression options: The target size is too large for rav1enc.",
        ),
        (
            EncodeError::OptionNotANumber { field: "frame rate" },
            "Invalid compression options: The frame rate must be a positive number.",
        ),
        (
            EncodeError::OptionNotPositiveFinite { field: "width" },
            "Invalid compression options: The width must be a positive, finite number.",
        ),
        (
            EncodeError::UnsupportedCodec,
            "Invalid compression options: The selected video codec is not supported.",
        ),
        (
            EncodeError::UnsupportedFrameRate,
            "Invalid compression options: The selected frame rate is not supported.",
        ),
        (
            EncodeError::FrameRateOutOfRange,
            "Invalid compression options: The frame rate is outside the supported range.",
        ),
        (
            EncodeError::UnsupportedTargetSize,
            "Invalid compression options: The selected target size is not supported.",
        ),
        (
            EncodeError::UnsupportedResolution,
            "Invalid compression options: The selected resolution is not supported.",
        ),
        (
            EncodeError::CustomResolutionTooLarge,
            "Invalid compression options: The custom resolution is too large.",
        ),
    ];

    for (error, message) in option_errors {
        assert_eq!(error.to_string(), message, "{error:?}");
    }
}

#[test]
fn source_errors_keep_the_video_wording() {
    let media_errors = [
        (
            EncodeError::ResolutionTooSmall,
            "Invalid compression options: The selected resolution is too small.",
        ),
        (
            EncodeError::NotAVideo,
            "Unusable source video: The selected source is not a video with a decodable stream.",
        ),
        (
            EncodeError::AudioSelectionStale,
            "Unusable source video: The selected audio tracks no longer match the source streams.",
        ),
        (
            EncodeError::DurationMissing,
            "Unusable source video: Cannot determine the video duration.",
        ),
        (
            EncodeError::DurationNotPositive,
            "Unusable source video: Cannot determine a positive duration for this video.",
        ),
        (
            EncodeError::ResolutionMissing,
            "Unusable source video: Cannot determine the video resolution.",
        ),
        (
            EncodeError::NoVideoStream,
            "Unusable source video: The source did not provide a decodable video stream.",
        ),
        (
            EncodeError::MissingAudioStream,
            "Unusable source video: The source did not provide every selected audio stream.",
        ),
        (
            EncodeError::Inspect {
                source: InspectError::Init(gst::glib::Error::new(
                    gst::glib::FileError::Noent,
                    "no display",
                )),
            },
            "Unusable source video: Cannot initialize GStreamer: no display",
        ),
        (
            EncodeError::Rejected {
                source: VideoError::NotVideo,
            },
            "Unusable source video: No video stream.",
        ),
        (
            EncodeError::SourceUnreadable { source: io_error() },
            "Unusable source video: Cannot read the source video: no write access",
        ),
        (
            EncodeError::SourceUri {
                source: gst::glib::Error::new(gst::glib::FileError::Noent, "not a URI"),
            },
            "Unusable source video: Cannot open the source video: not a URI",
        ),
    ];

    for (error, message) in media_errors {
        assert_eq!(error.to_string(), message, "{error:?}");
    }
}

#[test]
fn plugin_errors_name_the_missing_plugin() {
    assert_eq!(
        EncodeError::MissingPlugin { name: "x264enc" }.to_string(),
        "Compression requires the GStreamer x264enc plugin."
    );
    assert_eq!(
        EncodeError::MissingAv1Encoder.to_string(),
        "AV1 compression requires the GStreamer svtav1enc or rav1enc encoder plugin."
    );
}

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
        EncodeError::ReadOutput { source: io_error() }.to_string(),
        "Cannot read the compressed video: no write access"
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

#[test]
fn the_cancelled_and_link_errors_render_and_stay_shareable() {
    fn assert_shareable<T: Send + Sync + 'static>() {}

    assert_shareable::<EncodeError>();
    assert_eq!(
        EncodeError::Cancelled.to_string(),
        "Compression was cancelled."
    );
    assert_eq!(
        EncodeError::ElementLink {
            source: bool_error()
        }
        .to_string(),
        "Compression failed: Cannot link compression elements: link refused"
    );
    assert_eq!(
        EncodeError::PadLink {
            source: gst::PadLinkError::Noformat
        }
        .to_string(),
        "Compression failed: Cannot link compression pads: Pads do not have common format"
    );
}
