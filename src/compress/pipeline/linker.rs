use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use gst::prelude::*;
use gstreamer as gst;

use super::elements::{
    AudioLink, CAPS_FILTER, EncoderSettings, QUEUE, VIDEO_CONVERT, VIDEO_RATE, VIDEO_SCALE,
    analysis_output_sink, create_video_encoder, link_audio_pad, link_decode_pad, link_discard_pad,
    link_elements, link_pads, make_element, source_pad,
};
use super::roles::{PadRole, fallback_role, matching_stream_role, media_kind};
use super::{PassOutput, SelectedAudio, SignalState, pass_number, record_setup_error};

use crate::compress::EncodeError;
use crate::compress::plan::ResolvedOptions;

pub(super) enum PassLink {
    Analysis,
    Final { mux: gst::Element },
}

pub(super) struct VideoPaths {
    pub analysis_output: PathBuf,
    pub encoder_cache: PathBuf,
}

pub(super) struct PadLinker {
    pub pipeline: gst::glib::WeakRef<gst::Pipeline>,
    pub link: PassLink,
    pub options: ResolvedOptions,
    pub paths: VideoPaths,
    pub video_bitrate_bps: u32,
    pub video_stream_id: Option<String>,
    pub audio: Vec<SelectedAudio>,
    pub signals: Arc<SignalState>,
}

impl PadLinker {
    pub(super) fn handle(&self, pad: &gst::Pad) {
        let Some(pipeline) = self.pipeline.upgrade() else {
            return;
        };
        if let Err(error) = self.route(pad, &pipeline) {
            record_setup_error(&self.signals.setup_error, error);
        }
    }

    fn route(&self, pad: &gst::Pad, pipeline: &gst::Pipeline) -> Result<(), EncodeError> {
        match self.classify(pad) {
            PadRole::Discard => link_discard_pad(pad, pipeline),
            PadRole::Video => {
                let is_linked = self.signals.video_linked.swap(true, Ordering::Relaxed);
                if is_linked {
                    return link_discard_pad(pad, pipeline);
                }

                let queue = self.build_video_branch(pipeline)?;

                link_decode_pad(pad, &queue)
            }
            PadRole::Audio(position) => {
                let track = &self.audio[position];
                link_audio_pad(
                    pad,
                    AudioLink {
                        position,
                        track,
                        link: &self.link,
                        pipeline,
                    },
                )?;
                self.signals.audio_linked.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        }
    }

    fn build_video_branch(&self, pipeline: &gst::Pipeline) -> Result<gst::Element, EncodeError> {
        // NOTE: building on the matched pad stops an unmatched source leaving an unfed sink.
        let queue = make_element(QUEUE)?;
        let videorate = make_element(VIDEO_RATE)?;
        let videoconvert = make_element(VIDEO_CONVERT)?;
        let videoscale = make_element(VIDEO_SCALE)?;
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "I420")
            .field("width", self.options.width as i32)
            .field("height", self.options.height as i32)
            .field("framerate", self.options.frame_rate)
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build();
        let capsfilter = gst::ElementFactory::make(CAPS_FILTER)
            .property("caps", &caps)
            .build()
            .map_err(|source| EncodeError::VideoCaps { source })?;
        let encoder = create_video_encoder(
            self.options.encoder,
            EncoderSettings {
                pass: pass_number(self.output()),
                video_bitrate_bps: self.video_bitrate_bps,
                encoder_cache: &self.paths.encoder_cache,
            },
        )?;
        let elements = [&queue, &videorate, &videoconvert, &videoscale, &capsfilter];
        pipeline
            .add_many(elements)
            .map_err(|source| EncodeError::VideoBranchBuild { source })?;
        pipeline
            .add(&encoder)
            .map_err(|source| EncodeError::VideoBranchBuild { source })?;
        link_elements(&queue, &videorate)?;
        link_elements(&videorate, &videoconvert)?;
        link_elements(&videoconvert, &videoscale)?;
        link_elements(&videoscale, &capsfilter)?;
        link_elements(&capsfilter, &encoder)?;
        self.link_video_output(pipeline, &encoder)?;
        for element in elements.into_iter().chain([&encoder]) {
            element
                .sync_state_with_parent()
                .map_err(|source| EncodeError::VideoBranchStart { source })?;
        }

        Ok(queue)
    }

    fn output(&self) -> PassOutput {
        match self.link {
            PassLink::Analysis => PassOutput::Analysis,
            PassLink::Final { .. } => PassOutput::Final,
        }
    }

    fn link_video_output(
        &self,
        pipeline: &gst::Pipeline,
        encoder: &gst::Element,
    ) -> Result<(), EncodeError> {
        match &self.link {
            PassLink::Final { mux } => {
                let video_pad = mux
                    .request_pad_simple("video_0")
                    .ok_or(EncodeError::Mp4VideoTrack)?;
                link_pads(source_pad(encoder)?, &video_pad)
            }
            PassLink::Analysis => {
                let sink = analysis_output_sink(self.options.encoder, &self.paths.analysis_output)?;
                pipeline
                    .add(&sink)
                    .map_err(|source| EncodeError::AnalysisOutputAdd { source })?;
                sink.sync_state_with_parent()
                    .map_err(|source| EncodeError::AnalysisOutputStart { source })?;
                link_elements(encoder, &sink)
            }
        }
    }

    fn classify(&self, pad: &gst::Pad) -> PadRole {
        let stream_id = pad.stream_id().map(|id| id.to_string());
        if let Some(role) = matching_stream_role(
            self.video_stream_id.as_deref(),
            &self.audio,
            stream_id.as_deref(),
        ) {
            return role;
        }
        let kind = media_kind(pad.current_caps().as_ref());
        fallback_role(
            self.video_stream_id.as_deref(),
            &self.audio,
            kind,
            &self.signals.audio_ordinal,
        )
    }
}
