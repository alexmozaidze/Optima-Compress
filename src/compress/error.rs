use std::path::PathBuf;

use gstreamer as gst;

use crate::media;

#[derive(Debug, thiserror::Error)]
pub(crate) enum EncodeError {
    #[error("Compression was cancelled.")]
    Cancelled,
    #[error("Invalid compression options: The target size is too large.")]
    TargetSizeTooLarge,
    #[error(
        "Invalid compression options: The target size is too small for the selected audio \
         and video duration."
    )]
    TargetTooSmall,
    #[error("Invalid compression options: The target size is too large for rav1enc.")]
    Rav1eBitrateTooLarge,
    #[error("Invalid compression options: The {field} must be a positive number.")]
    OptionNotANumber { field: &'static str },
    #[error("Invalid compression options: The {field} must be a positive, finite number.")]
    OptionNotPositiveFinite { field: &'static str },
    #[error("Invalid compression options: The selected video codec is not supported.")]
    UnsupportedCodec,
    #[error("Invalid compression options: The selected frame rate is not supported.")]
    UnsupportedFrameRate,
    #[error("Invalid compression options: The frame rate is outside the supported range.")]
    FrameRateOutOfRange,
    #[error("Invalid compression options: The selected target size is not supported.")]
    UnsupportedTargetSize,
    #[error("Invalid compression options: The selected resolution is not supported.")]
    UnsupportedResolution,
    #[error("Invalid compression options: The custom resolution is too large.")]
    CustomResolutionTooLarge,
    #[error("Invalid compression options: The selected resolution is too small.")]
    ResolutionTooSmall,
    #[error("Compression requires the GStreamer {name} plugin.")]
    MissingPlugin { name: &'static str },
    #[error("AV1 compression requires the GStreamer svtav1enc or rav1enc encoder plugin.")]
    MissingAv1Encoder,
    #[error("Unusable source video: {source}")]
    Inspect {
        #[source]
        source: media::InspectError,
    },
    #[error("Unusable source video: {source}")]
    Rejected {
        #[source]
        source: media::VideoError,
    },
    #[error("Unusable source video: Cannot read the source video: {source}")]
    SourceUnreadable {
        #[source]
        source: std::io::Error,
    },
    #[error("Unusable source video: Cannot open the source video: {source}")]
    SourceUri {
        #[source]
        source: gst::glib::Error,
    },
    #[error("Unusable source video: The selected source is not a video with a decodable stream.")]
    NotAVideo,
    #[error("Unusable source video: The selected audio tracks no longer match the source streams.")]
    AudioSelectionStale,
    #[error("Unusable source video: Cannot determine the video duration.")]
    DurationMissing,
    #[error("Unusable source video: Cannot determine a positive duration for this video.")]
    DurationNotPositive,
    #[error("Unusable source video: Cannot determine the video resolution.")]
    ResolutionMissing,
    #[error("Unusable source video: The source did not provide a decodable video stream.")]
    NoVideoStream,
    #[error("Unusable source video: The source did not provide every selected audio stream.")]
    MissingAudioStream,
    #[error("Compression failed: Cannot initialize GStreamer: {source}")]
    GStreamerInit {
        #[source]
        source: gst::glib::Error,
    },
    #[error("Compression failed: Cannot start compression: {source}")]
    CompressionStart {
        #[source]
        source: gst::StateChangeError,
    },
    #[error("Compression failed: Cannot add the source decoder: {source}")]
    SourceDecoderAdd {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot build the MP4 output: {source}")]
    Mp4OutputBuild {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot create video caps: {source}")]
    VideoCaps {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot build the video branch: {source}")]
    VideoBranchBuild {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot start the video branch: {source}")]
    VideoBranchStart {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot create the MP4 video track.")]
    Mp4VideoTrack,
    #[error("Compression failed: Cannot add pass 1 output: {source}")]
    AnalysisOutputAdd {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot start pass 1 output: {source}")]
    AnalysisOutputStart {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot link compression elements: {source}")]
    ElementLink {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot link compression pads: {source}")]
    PadLink {
        #[source]
        source: gst::PadLinkError,
    },
    #[error("Compression failed: A compression branch has no sink pad.")]
    MissingSinkPad,
    #[error("Compression failed: A compression element has no source pad.")]
    MissingSourcePad,
    #[error("Compression failed: Cannot read the pipeline bus.")]
    PipelineBus,
    #[error("Compression failed: The encode job stopped unexpectedly: {message}")]
    WorkerPanic { message: String },
    #[error("Compression failed: Cannot add audio track {position}: {source}")]
    AudioTrackAdd {
        position: usize,
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot start audio track {position}: {source}")]
    AudioTrackStart {
        position: usize,
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot create audio track {position}.")]
    AudioTrackOutput { position: usize },
    #[error("Compression failed: Cannot discard a source stream: {source}")]
    DiscardStreamAdd {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot discard a source stream: {source}")]
    DiscardStreamStart {
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Cannot create {name}: {source}")]
    ElementCreate {
        name: &'static str,
        #[source]
        source: gst::glib::BoolError,
    },
    #[error("Compression failed: Pass {pass} failed: {message} ({debug:?})")]
    PassFailed {
        pass: u8,
        message: String,
        debug: Option<String>,
    },
    #[error("Compression failed: Pass 1 did not produce encoder analysis data.")]
    AnalysisMissing,
    #[error("Cannot create the output directory: {source}")]
    OutputDirectory {
        #[source]
        source: std::io::Error,
    },
    #[error("Cannot create a temporary compression directory: {source}")]
    TemporaryDirectory {
        #[source]
        source: std::io::Error,
    },
    #[error("Cannot read the encoder analysis data: {source}")]
    AnalysisData {
        #[source]
        source: std::io::Error,
    },
    #[error(
        "Cannot finalize the compressed video at {destination}: {source}. \
         The encoded file is at {temporary}."
    )]
    Finalize {
        destination: PathBuf,
        temporary: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("The compression path is not valid UTF-8.")]
    NonUtf8Path,
    #[error("Cannot find the home directory for compressed videos.")]
    MissingHomeDirectory,
}
