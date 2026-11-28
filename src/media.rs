use std::fmt;
use std::path::{Path, PathBuf};

use gst::glib::translate::{ToGlibPtr, from_glib_full};
use gstreamer as gst;
use gstreamer_pbutils::prelude::*;
use gstreamer_pbutils::{Discoverer, DiscovererAudioInfo, DiscovererInfo, DiscovererResult, ffi};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrack {
    pub name: String,
    pub info: String,
    pub stream_index: usize,
    pub stream_id: Option<String>,
}

#[derive(Debug)]
pub struct VideoFile {
    path: PathBuf,
    size_bytes: u64,
    width: u32,
    height: u32,
    duration: Option<gst::ClockTime>,
    audio_tracks: Vec<AudioTrack>,
    video_stream_id: Option<String>,
}

impl VideoFile {
    pub fn path(&self) -> &Path {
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
        path: path.to_path_buf(),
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
    let channels = channel_layout(stream.channel_mask(), stream.channels());
    let sample_rate = (stream.sample_rate() > 0).then(|| sample_rate_label(stream.sample_rate()));
    let info = [Some(codec), channels, sample_rate]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    AudioTrack {
        name,
        info,
        stream_index: number,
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

fn channel_layout(mask: u64, channels: u32) -> Option<String> {
    use gstreamer_audio::AudioChannelPosition as Position;

    let bit = |position: Position| 1u64 << position as u32;
    let surround = bit(Position::FrontLeft)
        | bit(Position::FrontRight)
        | bit(Position::FrontCenter)
        | bit(Position::Lfe1)
        | bit(Position::RearLeft)
        | bit(Position::RearRight);
    if mask == surround {
        return Some("5.1".into());
    }
    if mask == (surround | bit(Position::SideLeft) | bit(Position::SideRight)) {
        return Some("7.1".into());
    }
    match channels {
        0 => None,
        1 => Some("Mono".into()),
        2 => Some("Stereo".into()),
        count => Some(format!("{count} channels")),
    }
}

fn sample_rate_label(rate: u32) -> String {
    let kilohertz = rate / 1000;
    let remainder = rate % 1000;
    if remainder == 0 {
        format!("{kilohertz} kHz")
    } else if remainder.is_multiple_of(100) {
        format!("{kilohertz}.{} kHz", remainder / 100)
    } else {
        format!("{kilohertz}.{:02} kHz", remainder / 10)
    }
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
