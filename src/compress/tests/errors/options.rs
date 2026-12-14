use gstreamer as gst;

use crate::compress::EncodeError;
use crate::media::{InspectError, VideoError};

use super::io_error;

#[test]
fn option_errors_name_the_field_that_failed() {
    assert_eq!(
        EncodeError::OptionNotPositiveFinite { field: "width" }.to_string(),
        "Invalid compression options: The width must be a positive, finite number."
    );
    assert_eq!(
        EncodeError::UnsupportedCodec.to_string(),
        "Invalid compression options: The selected video codec is not supported."
    );
}

#[test]
fn source_errors_keep_the_video_wording_and_their_source() {
    let rejected = EncodeError::Rejected {
        source: VideoError::NotVideo,
    };
    assert_eq!(
        rejected.to_string(),
        "Unusable source video: No video stream."
    );

    let unreadable = EncodeError::SourceUnreadable { source: io_error() };
    assert_eq!(
        unreadable.to_string(),
        "Unusable source video: Cannot read the source video: no write access"
    );
    assert!(std::error::Error::source(&unreadable).is_some());

    let inspect = EncodeError::Inspect {
        source: InspectError::Init(gst::glib::Error::new(
            gst::glib::FileError::Noent,
            "no display",
        )),
    };
    assert_eq!(
        inspect.to_string(),
        "Unusable source video: Cannot initialize GStreamer: no display"
    );
}
