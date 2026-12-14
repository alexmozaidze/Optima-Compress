use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use gst::prelude::*;
use gstreamer as gst;

use crate::compress::EncodeError;
use crate::compress::files::JobFiles;
use crate::compress::pipeline::elements::{EncoderSettings, create_video_encoder};
use crate::compress::pipeline::roles::{PadKind, PadRole, fallback_role, matching_stream_role};
use crate::compress::pipeline::{
    PassOutput, PassSpec, SelectedAudio, StreamSelection, build_pipeline, run_pass,
};
use crate::compress::plan::{Av1Encoder, BitratePlan, ResolvedOptions, VideoEncoder, av1_factory};
use crate::test_support::TestDirectory;

fn resolved(encoder: VideoEncoder) -> ResolvedOptions {
    ResolvedOptions {
        encoder,
        frame_rate: gst::Fraction::new(15, 1),
        width: 16,
        height: 16,
        duration_seconds: 60.0,
        bitrate: BitratePlan {
            total_bitrate_bps: 200_000,
            video_bitrate_bps: 100_000,
            audio_bitrate_bps: 0,
            audio_track_bitrates: Vec::new(),
        },
    }
}

#[test]
fn a_built_pipeline_does_not_keep_itself_alive() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    let directory = TestDirectory::new("pipeline-cycle");
    let files = JobFiles::new(&directory.file("output"), Path::new("/videos/clip.mkv"))
        .expect("create job files");
    let uri = gst::glib::filename_to_uri("/videos/clip.mkv", None).expect("source uri");
    let options = resolved(VideoEncoder::H264);
    let selection = StreamSelection {
        video_stream_id: None,
        audio: Vec::new(),
    };
    let (pipeline, signals) = build_pipeline(PassSpec {
        uri: uri.as_str(),
        options: &options,
        selection: &selection,
        video_bitrate_bps: 100_000,
        output: PassOutput::Analysis,
        files: &files,
    })
    .expect("build an analysis pipeline");
    let weak = pipeline.downgrade();

    drop(signals);
    drop(pipeline);

    assert!(
        weak.upgrade().is_none(),
        "a pad-added handler must not keep the pipeline alive"
    );
}

#[test]
fn stream_ids_override_the_media_ordinal() {
    let audio = vec![
        SelectedAudio {
            stream_id: Some(String::from("audio-9")),
            ordinal: 0,
            bitrate_bps: 96_000,
        },
        SelectedAudio {
            stream_id: Some(String::from("audio-8")),
            ordinal: 1,
            bitrate_bps: 96_000,
        },
    ];

    assert_eq!(
        matching_stream_role(Some("video-7"), &audio, Some("video-7")),
        Some(PadRole::Video)
    );
    assert_eq!(
        matching_stream_role(Some("video-7"), &audio, Some("audio-8")),
        Some(PadRole::Audio(1)),
        "the second selected track must win by stream id, not by pad order"
    );
    assert_eq!(
        matching_stream_role(Some("video-7"), &audio, Some("audio-9")),
        Some(PadRole::Audio(0))
    );
    assert_eq!(
        matching_stream_role(Some("video-7"), &audio, Some("cover-art")),
        None
    );
}

#[test]
fn missing_discovery_ids_fall_back_to_caps_and_ordinals() {
    let audio = vec![SelectedAudio {
        stream_id: None,
        ordinal: 1,
        bitrate_bps: 96_000,
    }];
    let counter = AtomicUsize::new(0);

    assert_eq!(
        fallback_role(None, &[], PadKind::Video, &counter),
        PadRole::Video
    );
    assert_eq!(
        fallback_role(None, &audio, PadKind::Audio, &counter),
        PadRole::Discard,
        "ordinal 0 is not selected"
    );
    assert_eq!(
        fallback_role(None, &audio, PadKind::Audio, &counter),
        PadRole::Audio(0),
        "ordinal 1 is selected"
    );
    assert_eq!(
        fallback_role(Some("video-7"), &audio, PadKind::Video, &counter),
        PadRole::Discard,
        "a known video id must not fall back to any video pad"
    );
}

#[test]
fn av1_encoder_factories_are_the_element_names() {
    assert_eq!(av1_factory(Av1Encoder::Svt), "svtav1enc");
    assert_eq!(av1_factory(Av1Encoder::Rav1e), "rav1enc");
}

#[test]
fn rav1e_selection_builds_the_rav1enc_factory() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    if gst::ElementFactory::find("rav1enc").is_none() {
        eprintln!("skipping rav1enc property check: the plugin is not installed");
        return;
    }
    let directory = TestDirectory::new("pipeline-rav1enc");
    let files = JobFiles::new(&directory.file("output"), Path::new("/videos/clip.mkv"))
        .expect("create job files");
    let options = resolved(VideoEncoder::Av1(Av1Encoder::Rav1e));
    let encoder = create_video_encoder(
        options.encoder,
        EncoderSettings {
            pass: 2,
            video_bitrate_bps: 100_000,
            encoder_cache: &files.encoder_cache,
        },
    )
    .expect("create the rav1enc element");

    assert_eq!(
        encoder.factory().expect("element factory").name(),
        "rav1enc"
    );
    assert_eq!(encoder.property::<i32>("bitrate"), 100_000);
}

#[test]
fn an_unmatched_video_id_fails_the_pass_without_hanging() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    let directory = TestDirectory::new("pipeline-stale-video");
    let source = directory.file("clip.mkv");
    crate::test_support::write_compression_video(&source);
    let uri = gst::glib::filename_to_uri(source.canonicalize().expect("canonical source"), None)
        .expect("source uri");
    let files = JobFiles::new(&directory.file("output"), &source).expect("create job files");
    let options = resolved(VideoEncoder::H264);
    let selection = StreamSelection {
        video_stream_id: Some(String::from("missing-stream")),
        audio: Vec::new(),
    };

    let error = run_pass(
        PassSpec {
            uri: uri.as_str(),
            options: &options,
            selection: &selection,
            video_bitrate_bps: 100_000,
            output: PassOutput::Analysis,
            files: &files,
        },
        60.0,
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .expect_err("an unmatched video id must fail the pass");

    assert!(matches!(error, EncodeError::NoVideoStream), "{error:?}");
}
