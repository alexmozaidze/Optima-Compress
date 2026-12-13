use std::sync::atomic::AtomicBool;

use gstreamer as gst;

use crate::compress::{EncodeError, EncodeRequest, encode};
use crate::test_support::{
    TestDirectory,
    encoding_options,
    write_compression_video,
    write_compression_video_with_two_audio_tracks,
};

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
            options: encoding_options("1"),
            audio_stream_indices: vec![0],
        },
        &output_directory,
        &cancel,
        &mut |update| progress.push(update),
    )
    .expect("two-pass H.264 encode");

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
#[ignore = "requires svtav1enc or rav1enc on the GStreamer plugin path"]
fn real_av1_encode_runs_both_passes_and_produces_an_av1_file() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    let directory = TestDirectory::new("compress-av1");
    let source = directory.file("source.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let output_directory = directory.file("output");
    let mut request_options = encoding_options("2");
    request_options.codec = 1;
    let mut progress = Vec::new();
    let report = encode(
        &EncodeRequest {
            source,
            options: request_options,
            audio_stream_indices: vec![0],
        },
        &output_directory,
        &AtomicBool::new(false),
        &mut |update| progress.push(update),
    )
    .expect("two-pass AV1 encode");

    assert!(
        report.analysis_bytes > 0,
        "pass 1 must leave a real AV1 analysis output"
    );
    assert!(report.output_path.ends_with("source.mp4"));
    assert_eq!(
        report.output_bytes,
        std::fs::metadata(&report.output_path).unwrap().len()
    );
    assert_eq!(progress.first().map(|update| update.pass), Some(1));
    assert!(progress.iter().any(|update| update.pass == 2));

    let bytes = std::fs::read(&report.output_path).expect("read AV1 output");
    assert!(
        bytes.windows(4).any(|window| window == b"av01"),
        "the MP4 must carry an AV1 sample entry"
    );
    assert!(
        !bytes.windows(4).any(|window| window == b"avc1"),
        "an AV1 output must not contain an H.264 sample entry"
    );

    let batch = crate::media::inspect_files(vec![report.output_path]).expect("inspect AV1 output");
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
            options: encoding_options("1"),
            audio_stream_indices: vec![1],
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
    assert_eq!(tracks[0].sample_rate_hz, Some(48_000), "{tracks:?}");
    assert_ne!(tracks[0].sample_rate_hz, Some(44_100), "{tracks:?}");
}

#[test]
#[ignore = "requires no AV1 encoder plugin to be installed"]
fn missing_av1_encoder_is_a_user_facing_error_not_a_fallback() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    let directory = TestDirectory::new("compress-missing-av1");
    let source = directory.file("source.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let mut request = EncodeRequest {
        source,
        options: encoding_options("1"),
        audio_stream_indices: vec![0],
    };
    request.options.codec = 1;
    let error = encode(
        &request,
        &directory.file("output"),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect_err("missing AV1 plugin must fail");
    assert!(
        matches!(error, EncodeError::MissingAv1Encoder),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "AV1 compression requires the GStreamer svtav1enc or rav1enc encoder plugin."
    );
}

#[test]
fn silent_source_is_scaled_and_encoded_in_both_passes() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("compress-silent-scale");
    let source = directory.file("silent.mkv");
    write_compression_video(&source);
    let report = encode(
        &EncodeRequest {
            source,
            options: encoding_options("1"),
            audio_stream_indices: Vec::new(),
        },
        &directory.file("output"),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect("silent scaled encode");
    let batch = crate::media::inspect_files(vec![report.output_path]).expect("inspect output");
    assert_eq!(batch.videos.len(), 1, "{batch:?}");
    assert_eq!(
        (batch.videos[0].width(), batch.videos[0].height()),
        (16, 16)
    );
    assert!(batch.videos[0].audio_tracks().is_empty());
}

#[test]
fn cancellation_before_media_probe_returns_without_touching_the_source() {
    let error = encode(
        &EncodeRequest {
            source: std::path::PathBuf::from("/nonexistent/videos/clip.mkv"),
            options: encoding_options("1"),
            audio_stream_indices: Vec::new(),
        },
        std::path::Path::new("/nonexistent/output"),
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .expect_err("a pre-cancelled request must stop before probing");
    assert!(matches!(error, EncodeError::Cancelled), "{error:?}");
}

#[test]
fn a_stale_audio_selection_fails_before_any_pass_runs() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("compress-stale-audio");
    let source = directory.file("two-tracks.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let error = encode(
        &EncodeRequest {
            source,
            options: encoding_options("1"),
            audio_stream_indices: vec![5],
        },
        &directory.file("output"),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect_err("an audio index beyond the source streams must fail");

    assert!(matches!(error, EncodeError::AudioSelectionStale), "{error:?}");
    assert_eq!(
        error.to_string(),
        "Unusable source video: The selected audio tracks no longer match the source streams."
    );
}

#[test]
fn both_passes_report_progress_on_one_scale() {
    assert_eq!(super::super::overall_fraction(1, 0.0), 0.0);
    assert_eq!(super::super::overall_fraction(1, 0.5), 0.25);
    assert_eq!(super::super::overall_fraction(2, 0.0), 0.5);
    assert_eq!(super::super::overall_fraction(2, 1.0), 1.0);
}
