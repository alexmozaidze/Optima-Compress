use gstreamer as gst;

use crate::compress::EncodeError;
use crate::media::{InspectError, VideoError};

use super::io_error;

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
            EncodeError::OptionNotANumber {
                field: "frame rate",
            },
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
