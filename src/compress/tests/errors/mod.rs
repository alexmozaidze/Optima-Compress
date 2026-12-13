use gstreamer as gst;

use crate::compress::EncodeError;

mod options;
mod pipeline;

fn io_error() -> std::io::Error {
    std::io::Error::other("no write access")
}

fn bool_error() -> gst::glib::BoolError {
    gst::glib::bool_error!("link refused")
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
