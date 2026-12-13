use std::sync::atomic::AtomicBool;

use gstreamer as gst;

use super::plan::{bitrate_plan, output_dimensions};
use crate::EncodingOptions;
use crate::compress::{EncodeError, EncodeRequest, encode};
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
fn real_av1_encode_runs_both_passes_and_produces_an_av1_file() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    let available = ["svtav1enc", "rav1enc"]
        .iter()
        .any(|name| gst::ElementFactory::find(name).is_some());
    if !available {
        eprintln!("skipping the AV1 encode: no svtav1enc or rav1enc plugin is installed");
        return;
    }

    let directory = TestDirectory::new("compress-av1");
    let source = directory.file("source.mkv");
    write_compression_video_with_two_audio_tracks(&source);
    let output_directory = directory.file("output");
    let mut request_options = options("2");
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
            options: options("1"),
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
    assert!(tracks[0].info.contains("48 kHz"), "{tracks:?}");
    assert!(!tracks[0].info.contains("44.1 kHz"), "{tracks:?}");
}

#[test]
fn missing_av1_encoder_is_a_user_facing_error_not_a_fallback() {
    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer");
    let has_encoder = ["svtav1enc", "rav1enc"]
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
    assert!(error.to_string().contains("AV1"));
}

#[test]
fn silent_source_is_scaled_and_encoded_in_both_passes() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("compress-silent-scale");
    let source = directory.file("silent.mkv");
    crate::test_support::write_compression_video(&source);
    let report = encode(
        &EncodeRequest {
            source,
            options: options("1"),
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
fn custom_resolutions_below_the_encoder_minimum_are_rejected() {
    let mut too_small = options("1");
    too_small.custom_width = "10".into();
    too_small.custom_height = "10".into();
    let error = output_dimensions(16, 16, &too_small).expect_err("10x10 is too small");
    assert!(matches!(error, EncodeError::InvalidOptions(_)));
    assert!(error.to_string().contains("resolution is too small"));

    let mut fourteen = options("1");
    fourteen.custom_width = "14".into();
    fourteen.custom_height = "14".into();
    assert!(
        super::plan::output_dimensions(16, 16, &fourteen).is_err(),
        "14px is still below the encoder minimum"
    );

    let mut sixteen = options("1");
    sixteen.custom_width = "16".into();
    sixteen.custom_height = "16".into();
    assert_eq!(
        super::plan::output_dimensions(16, 16, &sixteen).expect("16x16 is supported"),
        (16, 16)
    );

    let mut supported = options("1");
    supported.custom_width = "32".into();
    supported.custom_height = "32".into();
    assert_eq!(
        output_dimensions(16, 16, &supported).expect("32x32 is supported"),
        (32, 32)
    );
}

#[test]
fn finalizing_never_overwrites_and_derives_suffixes_from_the_source_stem() {
    let directory = TestDirectory::new("compress-finalize");
    let output_directory = directory.file("output");
    std::fs::create_dir_all(&output_directory).expect("create output directory");
    std::fs::write(output_directory.join("clip.mp4"), b"first").expect("write first output");
    std::fs::write(output_directory.join("clip-2.mp4"), b"second").expect("write second output");
    let files =
        super::files::JobFiles::new(&output_directory, std::path::Path::new("/videos/clip.mkv"))
            .expect("create job files");
    let temporary_output = files.temporary_output.clone();
    std::fs::write(&temporary_output, b"encoded").expect("write temporary output");

    let (output_path, output_bytes) = files.finalize().expect("finalize output");

    assert_eq!(output_path, output_directory.join("clip-3.mp4"));
    assert_eq!(output_bytes, 7);
    assert_eq!(std::fs::read(&output_path).unwrap(), b"encoded");
    assert_eq!(
        std::fs::read(output_directory.join("clip.mp4")).unwrap(),
        b"first"
    );
    assert_eq!(
        std::fs::read(output_directory.join("clip-2.mp4")).unwrap(),
        b"second"
    );
    assert!(!temporary_output.exists(), "the temporary file is consumed");
}

#[test]
fn av1_correction_stays_above_the_video_floor_and_below_four_times_the_target() {
    assert_eq!(
        super::plan::corrected_av1_bitrate(200_000, 10.0, 10_000_000),
        100_000,
        "an oversized analysis pass must not drop below the planning floor"
    );
    assert_eq!(
        super::plan::corrected_av1_bitrate(200_000, 1.0, 1),
        800_000,
        "an undersized analysis pass must not exceed four times the target"
    );
    assert_eq!(
        super::plan::corrected_av1_bitrate(200_000, 10.0, 250_000),
        200_000,
        "an analysis pass at the target size needs no correction"
    );
}

#[test]
fn cancellation_before_media_probe_returns_without_touching_the_source() {
    let error = encode(
        &EncodeRequest {
            source: std::path::PathBuf::from("/nonexistent/videos/clip.mkv"),
            options: options("1"),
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
fn copy_fallback_never_overwrites_an_existing_output() {
    let directory = TestDirectory::new("compress-copy-fallback");
    let source = directory.file("source.mp4");
    let destination = directory.file("clip.mp4");
    std::fs::write(&source, b"encoded").expect("write encoded file");
    std::fs::write(&destination, b"original").expect("write existing output");

    let error = super::files::publish_by_copy(&source, &destination)
        .expect_err("an existing output must not be overwritten");
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&destination).unwrap(), b"original");

    let fresh = directory.file("fresh.mp4");
    super::files::publish_by_copy(&source, &fresh).expect("copy to a fresh path");
    assert_eq!(std::fs::read(&fresh).unwrap(), b"encoded");
}

#[test]
fn encode_errors_state_their_context_and_keep_their_source() {
    use std::error::Error;

    let io_error = || std::io::Error::other("no write access");

    assert_eq!(
        EncodeError::InvalidOptions("The target size is too large.".into()).to_string(),
        "Invalid compression options: The target size is too large."
    );
    assert_eq!(
        EncodeError::MissingPlugin("x264enc".into()).to_string(),
        "Compression requires the GStreamer x264enc plugin."
    );
    assert_eq!(
        EncodeError::MissingAv1Encoder.to_string(),
        "AV1 compression requires the GStreamer svtav1enc or rav1enc encoder plugin."
    );
    assert_eq!(
        EncodeError::Media("No video stream.".into()).to_string(),
        "Unusable source video: No video stream."
    );
    assert_eq!(
        EncodeError::Pipeline("Pass 2 failed: decode error".into()).to_string(),
        "Compression failed: Pass 2 failed: decode error"
    );
    assert_eq!(
        EncodeError::OutputDirectory(io_error()).to_string(),
        "Cannot create the output directory: no write access"
    );
    assert_eq!(
        EncodeError::NonUtf8Path.to_string(),
        "The compression path is not valid UTF-8."
    );
    assert_eq!(
        EncodeError::MissingHomeDirectory.to_string(),
        "Cannot find the home directory for compressed videos."
    );

    let finalize = EncodeError::Finalize {
        destination: std::path::PathBuf::from("/videos/Compressed/clip.mp4"),
        temporary: std::path::PathBuf::from("/videos/Compressed/.optima-1/output.mp4"),
        source: io_error(),
    };
    assert_eq!(
        finalize.to_string(),
        "Cannot finalize the compressed video at /videos/Compressed/clip.mp4: \
         no write access. The encoded file is at \
         /videos/Compressed/.optima-1/output.mp4."
    );
    assert!(
        finalize.source().is_some(),
        "a finalize failure must keep the filesystem error as its source"
    );
}
