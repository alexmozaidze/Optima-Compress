use std::sync::atomic::AtomicBool;

use gstreamer as gst;

use crate::EncodingOptions;
use crate::compress::{EncodeError, EncodeRequest, bitrate_plan, encode};
use crate::test_support::{TestDirectory, write_compression_video_with_two_audio_tracks};

fn options(target_size: &str) -> EncodingOptions {
    EncodingOptions {
        codec: 0,
        frame_rate: 2,
        custom_frame_rate: "60".into(),
        size: 3,
        custom_size: target_size.into(),
        resolution: 3,
        custom_width: "16".into(),
        custom_height: "16".into(),
    }
}

#[test]
fn target_bitrate_budget_reserves_audio_and_container_overhead() {
    let plan = bitrate_plan(1.0, 8.0, 1).expect("one-second audio budget fits");
    assert_eq!(plan.total_bitrate_bps, 983_040);
    assert_eq!(plan.audio_bitrate_bps, 128_000);
    assert_eq!(plan.video_bitrate_bps, 855_040);
    assert_eq!(plan.audio_track_bitrates, vec![128_000]);

    let silent = bitrate_plan(1.0, 8.0, 0).expect("silent budget fits");
    assert_eq!(silent.audio_bitrate_bps, 0);
    assert_eq!(silent.video_bitrate_bps, 983_040);
    assert!(silent.audio_track_bitrates.is_empty());

    let split = bitrate_plan(1.0, 8.0, 2).expect("two audio tracks fit");
    assert_eq!(split.audio_track_bitrates, vec![64_000, 64_000]);
    assert_eq!(split.audio_bitrate_bps, 128_000);
}

#[test]
fn impossibly_small_targets_fail_before_encoding() {
    let error = bitrate_plan(0.01, 8.0, 1).expect_err("audio and video cannot fit");
    assert!(matches!(error, EncodeError::InvalidOptions(_)));
    assert!(error.to_string().contains("target size is too small"));
}

#[test]
fn output_collisions_use_deterministic_suffixes_without_overwriting() {
    let directory = TestDirectory::new("compress-output-collision");
    let output_directory = directory.file("output");
    std::fs::create_dir_all(&output_directory).expect("create output directory");
    let first = output_directory.join("clip.mp4");
    let second = output_directory.join("clip-2.mp4");
    std::fs::write(&first, b"original").expect("write first output");
    assert_eq!(
        super::available_output_path(&output_directory, "clip"),
        second
    );
    std::fs::write(&second, b"second").expect("write second output");
    assert_eq!(
        super::available_output_path(&output_directory, "clip"),
        output_directory.join("clip-3.mp4"),
    );
    assert_eq!(std::fs::read(&first).unwrap(), b"original");
}

#[test]
fn real_h264_encode_runs_both_passes_and_produces_mp4() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("compress-two-pass");
    let source = directory.file("source.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let output_directory = directory.file("output");
    let cancel = AtomicBool::new(false);
    let mut progress = Vec::new();
    let report = encode(
        &EncodeRequest {
            source: source.clone(),
            options: options("1"),
            audio_streams: vec![0],
        },
        &output_directory,
        &cancel,
        &mut |update| progress.push(update),
    )
    .expect("two-pass H.264 encode");

    assert_eq!(report.passes, 2);
    assert!(
        report.analysis_bytes > 0,
        "pass 1 must leave real encoder statistics"
    );
    assert!(report.output_path.ends_with("source.mp4"));
    assert!(report.output_path.exists());
    assert_eq!(
        report.output_bytes,
        std::fs::metadata(&report.output_path).unwrap().len()
    );
    assert!(
        report.output_bytes <= 1_200_000,
        "output should stay near the 1 MiB target"
    );
    let remaining = std::fs::read_dir(&output_directory)
        .expect("read output directory")
        .map(|entry| entry.expect("read output entry").path())
        .collect::<Vec<_>>();
    assert_eq!(remaining, vec![report.output_path.clone()]);
    assert_eq!(progress.first().map(|update| update.pass), Some(1));
    assert!(progress.iter().any(|update| update.pass == 2));
    assert!(
        progress
            .iter()
            .all(|update| (0.0..=1.0).contains(&update.fraction))
    );

    let batch =
        crate::media::inspect_files(vec![report.output_path]).expect("inspect encoded output");
    assert_eq!(batch.videos.len(), 1, "{batch:?}");
    assert_eq!(batch.videos[0].width(), 16);
    assert_eq!(batch.videos[0].height(), 16);
    assert_eq!(batch.videos[0].audio_tracks().len(), 1);
}

#[test]
fn enabled_audio_stream_identity_selects_the_second_source_track() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("compress-audio-selection");
    let source = directory.file("two-tracks.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let output_directory = directory.file("output");
    let report = encode(
        &EncodeRequest {
            source,
            options: options("1"),
            audio_streams: vec![1],
        },
        &output_directory,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect("encode with only the second audio stream");

    let batch =
        crate::media::inspect_files(vec![report.output_path]).expect("inspect encoded output");
    let tracks = batch.videos[0].audio_tracks();
    assert_eq!(
        tracks.len(),
        1,
        "disabled first track must not be copied: {tracks:?}"
    );
    assert!(tracks[0].info.contains("48 kHz"), "{tracks:?}");
    assert!(!tracks[0].info.contains("44.1 kHz"), "{tracks:?}");
}

#[test]
fn missing_av1_encoder_is_a_user_facing_error_not_a_fallback() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    let has_encoder = ["svtav1enc", "rav1e"]
        .iter()
        .any(|name| gst::ElementFactory::find(name).is_some());
    if has_encoder {
        return;
    }

    let directory = TestDirectory::new("compress-missing-av1");
    let source = directory.file("source.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let mut request = EncodeRequest {
        source,
        options: options("1"),
        audio_streams: vec![0],
    };
    request.options.codec = 1;
    let error = encode(
        &request,
        &directory.file("output"),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect_err("missing AV1 plugin must fail");
    assert!(matches!(error, EncodeError::MissingPlugin(_)), "{error:?}");
    assert!(error.to_string().contains("AV1"));
}
