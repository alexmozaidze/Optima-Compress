use std::fmt;
use std::path::{Path, PathBuf};

use gst::glib::translate::{ToGlibPtr, from_glib_full};
use gstreamer as gst;
use gstreamer_pbutils::{Discoverer, DiscovererInfo, DiscovererResult, ffi};

#[derive(Debug)]
pub struct VideoFile {
    path: PathBuf,
    size_bytes: u64,
}

impl VideoFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }
}

#[derive(Debug, PartialEq)]
pub enum VideoError {
    NotVideo,
    StillImage,
    MissingPlugins,
    TimedOut,
    Unreadable(String),
    Discovery(String),
}

impl fmt::Display for VideoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotVideo => write!(formatter, "No video stream."),
            Self::StillImage => write!(formatter, "Still images are not videos."),
            Self::MissingPlugins => write!(formatter, "A required GStreamer plugin is missing."),
            Self::TimedOut => write!(formatter, "Checking this file timed out."),
            Self::Unreadable(error) => write!(formatter, "Cannot read this file: {error}"),
            Self::Discovery(error) => write!(formatter, "Cannot inspect this media: {error}"),
        }
    }
}

#[derive(Debug)]
pub struct RejectedFile {
    pub path: PathBuf,
    pub error: VideoError,
}

#[derive(Debug, Default)]
pub struct ImportBatch {
    pub videos: Vec<VideoFile>,
    pub rejected: Vec<RejectedFile>,
}

pub fn inspect_files(paths: Vec<PathBuf>) -> Result<ImportBatch, String> {
    if paths.is_empty() {
        return Ok(ImportBatch::default());
    }
    gst::init().map_err(|error| format!("Cannot initialize GStreamer: {error}"))?;
    let discoverer = Discoverer::new(gst::ClockTime::from_seconds(10))
        .map_err(|error| format!("Cannot create the media discoverer: {error}"))?;
    let mut batch = ImportBatch::default();
    for path in paths {
        match inspect_file(&discoverer, &path) {
            Ok(video) => batch.videos.push(video),
            Err(error) => batch.rejected.push(RejectedFile { path, error }),
        }
    }
    Ok(batch)
}

fn inspect_file(discoverer: &Discoverer, path: &Path) -> Result<VideoFile, VideoError> {
    if path.to_str().is_none() {
        return Err(VideoError::Unreadable(
            "File path is not valid UTF-8.".into(),
        ));
    }
    let metadata =
        std::fs::metadata(path).map_err(|error| VideoError::Unreadable(error.to_string()))?;
    if !metadata.is_file() {
        return Err(VideoError::Unreadable("Not a regular file.".into()));
    }
    // NOTE: opening first reports an unreadable file directly instead of a later discovery error.
    std::fs::File::open(path).map_err(|error| VideoError::Unreadable(error.to_string()))?;
    let absolute_path = path
        .canonicalize()
        .map_err(|error| VideoError::Unreadable(error.to_string()))?;
    let uri = gst::glib::filename_to_uri(absolute_path, None)
        .map_err(|error| VideoError::Unreadable(error.to_string()))?;
    let info = discover_uri(discoverer, &uri).map_err(discovery_error)?;
    match info.result() {
        DiscovererResult::Ok => {}
        DiscovererResult::Timeout => return Err(VideoError::TimedOut),
        DiscovererResult::MissingPlugins => return Err(VideoError::MissingPlugins),
        result => return Err(VideoError::Discovery(format!("{result:?}"))),
    }
    let streams = info.video_streams();
    if streams.is_empty() {
        return Err(VideoError::NotVideo);
    }
    if streams.iter().all(|stream| stream.is_image()) {
        return Err(VideoError::StillImage);
    }
    Ok(VideoFile {
        path: path.to_path_buf(),
        size_bytes: metadata.len(),
    })
}

fn discover_uri(discoverer: &Discoverer, uri: &str) -> Result<DiscovererInfo, gst::glib::Error> {
    let mut error = std::ptr::null_mut();
    // NOTE: the safe binding returns only the error, so an info returned alongside it would leak.
    let info = unsafe {
        ffi::gst_discoverer_discover_uri(
            discoverer.to_glib_none().0,
            uri.to_glib_none().0,
            &mut error,
        )
    };
    if !error.is_null() {
        let error = unsafe { from_glib_full(error) };
        release_info(info);
        return Err(error);
    }
    if info.is_null() {
        return Err(gst::glib::Error::new(
            gst::CoreError::Failed,
            "Media discovery returned no info.",
        ));
    }
    Ok(unsafe { from_glib_full(info) })
}

fn release_info(info: *mut ffi::GstDiscovererInfo) {
    if !info.is_null() {
        drop(unsafe { from_glib_full::<_, DiscovererInfo>(info) });
    }
}

fn discovery_error(error: gst::glib::Error) -> VideoError {
    if error.matches(gst::CoreError::MissingPlugin)
        || error.matches(gst::StreamError::CodecNotFound)
    {
        return VideoError::MissingPlugins;
    }
    if error.matches(gst::StreamError::TypeNotFound) {
        return VideoError::NotVideo;
    }
    if error.domain() == <gst::ResourceError as gst::glib::error::ErrorDomain>::domain() {
        return VideoError::Unreadable(error.to_string());
    }
    VideoError::Discovery(error.to_string())
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
