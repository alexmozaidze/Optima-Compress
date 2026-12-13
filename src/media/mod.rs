use std::path::{Path, PathBuf};

use gstreamer as gst;
use gstreamer_pbutils::prelude::*;
use gstreamer_pbutils::{Discoverer, DiscovererAudioInfo, DiscovererResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrack {
    pub name: String,
    pub codec: String,
    pub channel_mask: u64,
    pub channels: u32,
    pub sample_rate_hz: Option<u32>,
    pub stream_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Utf8Path(PathBuf);

impl Utf8Path {
    pub fn from_path(path: &Path) -> Option<Self> {
        path.to_str().map(|_| Self(path.to_path_buf()))
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn as_str(&self) -> &str {
        self.0.to_str().expect("Utf8Path holds a UTF-8 path")
    }

    pub fn file_name(&self) -> &str {
        self.as_path()
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| self.as_str())
    }
}

#[derive(Debug)]
pub struct VideoFile {
    path: Utf8Path,
    size_bytes: u64,
    width: u32,
    height: u32,
    duration: Option<gst::ClockTime>,
    audio_tracks: Vec<AudioTrack>,
    video_stream_id: Option<String>,
}

impl VideoFile {
    #[cfg(test)]
    pub fn path(&self) -> &Path {
        self.path.as_path()
    }

    pub fn utf8_path(&self) -> &Utf8Path {
        &self.path
    }

    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn duration(&self) -> Option<gst::ClockTime> {
        self.duration
    }

    pub fn audio_tracks(&self) -> &[AudioTrack] {
        &self.audio_tracks
    }

    pub fn video_stream_id(&self) -> Option<&str> {
        self.video_stream_id.as_deref()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VideoError {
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
pub enum InspectError {
    #[error("Cannot initialize GStreamer: {0}")]
    Init(#[source] gst::glib::Error),
    #[error("Cannot create the media discoverer: {0}")]
    Discoverer(#[source] gst::glib::Error),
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

pub fn inspect_files(paths: Vec<PathBuf>) -> Result<ImportBatch, InspectError> {
    if paths.is_empty() {
        return Ok(ImportBatch::default());
    }
    gst::init().map_err(InspectError::Init)?;
    let discoverer = Discoverer::new(gst::ClockTime::from_seconds(10))
        .map_err(InspectError::Discoverer)?;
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
    let path = Utf8Path::from_path(path).ok_or(VideoError::NonUtf8Path)?;
    let metadata = std::fs::metadata(path.as_path()).map_err(VideoError::Unreadable)?;
    if !metadata.is_file() { return Err(VideoError::NotARegularFile); }
    // NOTE: opening first reports an unreadable file directly instead of a later discovery error.
    std::fs::File::open(path.as_path()).map_err(VideoError::Unreadable)?;
    let absolute_path = path
        .as_path()
        .canonicalize()
        .map_err(VideoError::Unreadable)?;
    let uri = gst::glib::filename_to_uri(absolute_path, None).map_err(VideoError::Resource)?;
    let info = discoverer.discover_uri(&uri).map_err(discovery_error)?;
    match info.result() {
        DiscovererResult::Ok => {}
        DiscovererResult::Timeout => return Err(VideoError::TimedOut),
        DiscovererResult::MissingPlugins => return Err(VideoError::MissingPlugins),
        result => return Err(VideoError::Discovery(result)),
    }
    let streams = info.video_streams();
    if streams.is_empty() { return Err(VideoError::NotVideo); }
    if streams.iter().all(|stream| stream.is_image()) {
        return Err(VideoError::StillImage);
    }
    let video_stream = streams
        .iter()
        .find(|stream| !stream.is_image())
        .unwrap_or(&streams[0]);
    let audio_tracks = info
        .audio_streams()
        .iter()
        .enumerate()
        .map(|(index, stream)| audio_track(index, stream))
        .collect();
    Ok(VideoFile {
        path,
        size_bytes: metadata.len(),
        width: video_stream.width(),
        height: video_stream.height(),
        duration: info.duration(),
        audio_tracks,
        video_stream_id: video_stream.stream_id().map(|id| id.to_string()),
    })
}

fn audio_track(number: usize, stream: &DiscovererAudioInfo) -> AudioTrack {
    let tags = stream.tags();
    let name = tags
        .as_ref()
        .and_then(|tags| tags.get::<gst::tags::Title>())
        .map(|title| title.get().to_owned())
        .or_else(|| stream.stream_id().map(|id| id.to_string()))
        .filter(|name| !name.is_empty() && name != "Audio")
        .unwrap_or_else(|| format!("Audio {}", number + 1));
    let codec = tags
        .as_ref()
        .and_then(|tags| tags.get::<gst::tags::AudioCodec>())
        .map(|codec| codec.get().to_owned())
        .or_else(|| {
            stream
                .caps()
                .and_then(|caps| caps.structure(0).map(codec_name))
        })
        .unwrap_or_else(|| "Audio".into());
    AudioTrack {
        name,
        codec,
        channel_mask: stream.channel_mask(),
        channels: stream.channels(),
        sample_rate_hz: (stream.sample_rate() > 0).then_some(stream.sample_rate()),
        stream_id: stream.stream_id().map(|id| id.to_string()),
    }
}

fn codec_name(structure: &gst::StructureRef) -> String {
    let caps_name = structure.name().as_str();
    if caps_name == "audio/mpeg" {
        return match structure.get::<i32>("mpegversion") {
            Ok(2 | 4) => "AAC".into(),
            _ => "MP3".into(),
        };
    }
    match caps_name {
        "audio/x-raw" => "PCM".into(),
        "audio/x-opus" => "Opus".into(),
        "audio/x-vorbis" => "Vorbis".into(),
        "audio/x-flac" => "FLAC".into(),
        other => other.strip_prefix("audio/").unwrap_or(other).into(),
    }
}

fn discovery_error(error: gst::glib::Error) -> VideoError {
    let is_missing_plugin = error.matches(gst::CoreError::MissingPlugin)
        || error.matches(gst::StreamError::CodecNotFound);
    if is_missing_plugin {
        return VideoError::MissingPlugins;
    }
    if error.matches(gst::StreamError::TypeNotFound) {
        return VideoError::NotVideo;
    }
    if error.domain() == <gst::ResourceError as gst::glib::error::ErrorDomain>::domain() {
        return VideoError::Resource(error);
    }
    VideoError::DiscoveryError(error)
}

#[cfg(test)]
mod tests;
