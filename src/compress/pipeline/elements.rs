use std::path::Path;

use gst::glib::prelude::*;
use gst::prelude::*;
use gstreamer as gst;

use super::SelectedAudio;
use super::linker::PassLink;

use crate::compress::EncodeError;
use crate::compress::files::JobFiles;
use crate::compress::plan::{Av1Encoder, ResolvedOptions, VideoEncoder, av1_factory};

pub(super) const URI_DECODE: &str = "uridecodebin";
pub(super) const QUEUE: &str = "queue";
pub(super) const VIDEO_RATE: &str = "videorate";
pub(super) const VIDEO_CONVERT: &str = "videoconvert";
pub(super) const VIDEO_SCALE: &str = "videoscale";
pub(super) const CAPS_FILTER: &str = "capsfilter";
pub(super) const FAKE_SINK: &str = "fakesink";
pub(super) const MP4_MUX: &str = "mp4mux";
pub(super) const FILE_SINK: &str = "filesink";
pub(super) const AUDIO_CONVERT: &str = "audioconvert";
pub(super) const AUDIO_RESAMPLE: &str = "audioresample";
pub(super) const AAC_ENCODER: &str = "avenc_aac";

pub(in crate::compress) const SOURCE_ELEMENTS: &[&str] = &[
    URI_DECODE,
    QUEUE,
    VIDEO_RATE,
    VIDEO_CONVERT,
    VIDEO_SCALE,
    CAPS_FILTER,
    FAKE_SINK,
    MP4_MUX,
    FILE_SINK,
];

pub(in crate::compress) const AUDIO_ELEMENTS: &[&str] =
    &[AUDIO_CONVERT, AUDIO_RESAMPLE, AAC_ENCODER];

pub(super) fn make_element(name: &'static str) -> Result<gst::Element, EncodeError> {
    let factory = gst::ElementFactory::find(name).ok_or(EncodeError::MissingPlugin { name })?;
    factory
        .create()
        .build()
        .map_err(|source| EncodeError::ElementCreate { name, source })
}

fn path_to_location(path: &Path) -> Result<String, EncodeError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or(EncodeError::NonUtf8Path)
}

pub(super) fn link_elements(
    source: &gst::Element,
    destination: &gst::Element,
) -> Result<(), EncodeError> {
    source
        .link(destination)
        .map_err(|source| EncodeError::ElementLink { source })
}

pub(super) fn link_pads(source: gst::Pad, destination: &gst::Pad) -> Result<(), EncodeError> {
    source
        .link(destination)
        .map(|_| ())
        .map_err(|source| EncodeError::PadLink { source })
}

pub(super) fn source_pad(element: &gst::Element) -> Result<gst::Pad, EncodeError> {
    element
        .static_pad("src")
        .ok_or(EncodeError::MissingSourcePad)
}

pub(super) fn link_decode_pad(
    pad: &gst::Pad,
    destination: &gst::Element,
) -> Result<(), EncodeError> {
    let sink = destination
        .static_pad("sink")
        .ok_or(EncodeError::MissingSinkPad)?;
    link_pads(pad.clone(), &sink)
}

pub(super) fn link_audio_pad(
    pad: &gst::Pad,
    position: usize,
    track: &SelectedAudio,
    link: &PassLink,
    pipeline: &gst::Pipeline,
) -> Result<(), EncodeError> {
    let queue = make_element(QUEUE)?;
    let convert = make_element(AUDIO_CONVERT)?;
    let resample = make_element(AUDIO_RESAMPLE)?;
    let final_pass = matches!(link, PassLink::Final { .. });
    let tail = if final_pass {
        let encoder = make_element(AAC_ENCODER)?;
        encoder.set_property("bitrate", track.bitrate_bps as i32);
        encoder
    } else {
        let sink = make_element(FAKE_SINK)?;
        sink.set_property("sync", false);
        sink
    };
    let elements = [&queue, &convert, &resample, &tail];
    pipeline
        .add_many(elements)
        .map_err(|source| EncodeError::AudioTrackAdd { position, source })?;
    for element in elements {
        element
            .sync_state_with_parent()
            .map_err(|source| EncodeError::AudioTrackStart { position, source })?;
    }
    link_decode_pad(pad, &queue)?;
    link_elements(&queue, &convert)?;
    link_elements(&convert, &resample)?;
    link_elements(&resample, &tail)?;
    let PassLink::Final { mux } = link else {
        return Ok(());
    };
    let mux_pad = mux
        .request_pad_simple(&format!("audio_{position}"))
        .ok_or(EncodeError::AudioTrackOutput { position })?;
    link_pads(source_pad(&tail)?, &mux_pad)
}

pub(super) fn link_discard_pad(
    pad: &gst::Pad,
    pipeline: &gst::Pipeline,
) -> Result<(), EncodeError> {
    let sink = make_element(FAKE_SINK)?;
    sink.set_property("sync", false);
    sink.set_property("async", false);
    pipeline
        .add(&sink)
        .map_err(|source| EncodeError::DiscardStreamAdd { source })?;
    sink.sync_state_with_parent()
        .map_err(|source| EncodeError::DiscardStreamStart { source })?;
    link_decode_pad(pad, &sink)
}

pub(in crate::compress) fn create_video_encoder(
    options: &ResolvedOptions,
    pass: u8,
    video_bitrate_bps: u32,
    encoder_cache: &Path,
) -> Result<gst::Element, EncodeError> {
    match options.encoder {
        VideoEncoder::H264 => {
            let encoder = make_element(VideoEncoder::H264.factory())?;
            encoder.set_property_from_str("pass", if pass == 1 { "pass1" } else { "pass2" });
            encoder.set_property("bitrate", video_bitrate_bps.div_ceil(1000));
            encoder.set_property_from_str("speed-preset", "medium");
            encoder.set_property("multipass-cache-file", path_to_location(encoder_cache)?);
            Ok(encoder)
        }
        VideoEncoder::Av1(Av1Encoder::Svt) => {
            let encoder = make_element(av1_factory(Av1Encoder::Svt))?;
            encoder.set_property("target-bitrate", video_bitrate_bps.div_ceil(1000));
            encoder.set_property("preset", 10u32);
            Ok(encoder)
        }
        VideoEncoder::Av1(Av1Encoder::Rav1e) => {
            let bitrate =
                i32::try_from(video_bitrate_bps).map_err(|_| EncodeError::Rav1eBitrateTooLarge)?;
            let encoder = make_element(av1_factory(Av1Encoder::Rav1e))?;
            encoder.set_property("bitrate", bitrate);
            encoder.set_property("speed-preset", 6u32);
            Ok(encoder)
        }
    }
}

pub(super) fn analysis_output_sink(
    encoder: VideoEncoder,
    output: &Path,
) -> Result<gst::Element, EncodeError> {
    if !encoder.writes_analysis_file() {
        return make_element(FAKE_SINK);
    }
    let sink = make_element(FILE_SINK)?;
    sink.set_property("location", path_to_location(output)?);
    sink.set_property("async", false);
    Ok(sink)
}

pub(super) fn build_mp4_output(
    pipeline: &gst::Pipeline,
    files: &JobFiles,
) -> Result<gst::Element, EncodeError> {
    let mux = make_element(MP4_MUX)?;
    let sink = make_element(FILE_SINK)?;
    sink.set_property("location", path_to_location(&files.temporary_output)?);
    pipeline
        .add_many([&mux, &sink])
        .map_err(|source| EncodeError::Mp4OutputBuild { source })?;
    link_elements(&mux, &sink)?;
    Ok(mux)
}
