use gstreamer as gst;
use gstreamer_pbutils::DiscovererResult;

#[derive(Debug, thiserror::Error)]
pub(crate) enum VideoError {
    #[error("No video stream.")]
    NotVideo,
    #[error("Still images are not videos.")]
    StillImage,
    #[error("A required GStreamer plugin is missing.")]
    MissingPlugins,
    #[error("Checking this file timed out.")]
    TimedOut,
    #[error("Cannot read this file: File path is not valid UTF-8.")]
    NonUtf8Path,
    #[error("Cannot read this file: Not a regular file.")]
    NotARegularFile,
    #[error("Cannot read this file: {0}")]
    Unreadable(#[source] std::io::Error),
    #[error("Cannot read this file: {0}")]
    Resource(#[source] gst::glib::Error),
    #[error("Cannot inspect this media: {0:?}")]
    Discovery(DiscovererResult),
    #[error("Cannot inspect this media: {0}")]
    DiscoveryError(#[source] gst::glib::Error),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum InspectError {
    #[error("Cannot initialize GStreamer: {0}")]
    Init(#[source] gst::glib::Error),
    #[error("Cannot create the media discoverer: {0}")]
    Discoverer(#[source] gst::glib::Error),
}
