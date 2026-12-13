use crate::compress::EncodeError;
use crate::compress::plan::{BitrateBudget, bitrate_plan, corrected_av1_bitrate};

fn budget(target_mebibytes: f64, duration_seconds: f64, audio_track_count: usize) -> BitrateBudget {
    BitrateBudget {
        target_mebibytes,
        duration_seconds,
        audio_track_count,
    }
}

#[test]
fn target_bitrate_budget_reserves_audio_and_container_overhead() {
    let plan = bitrate_plan(budget(1.0, 8.0, 1)).expect("one-second audio budget fits");
    assert_eq!(plan.total_bitrate_bps, 983_040);
    assert_eq!(plan.audio_bitrate_bps, 128_000);
    assert_eq!(plan.video_bitrate_bps, 855_040);
    assert_eq!(plan.audio_track_bitrates, vec![128_000]);

    let silent = bitrate_plan(budget(1.0, 8.0, 0)).expect("silent budget fits");
    assert_eq!(silent.audio_bitrate_bps, 0);
    assert_eq!(silent.video_bitrate_bps, 983_040);
    assert!(silent.audio_track_bitrates.is_empty());

    let split = bitrate_plan(budget(1.0, 8.0, 2)).expect("two audio tracks fit");
    assert_eq!(split.audio_track_bitrates, vec![64_000, 64_000]);
    assert_eq!(split.audio_bitrate_bps, 128_000);
}

#[test]
fn impossibly_small_targets_fail_before_encoding() {
    let error = bitrate_plan(budget(0.01, 8.0, 1)).expect_err("audio and video cannot fit");

    assert!(matches!(error, EncodeError::TargetTooSmall), "{error:?}");
    assert_eq!(
        error.to_string(),
        "Invalid compression options: The target size is too small for the selected audio \
         and video duration."
    );
}

#[test]
fn av1_correction_stays_above_the_video_floor_and_below_four_times_the_target() {
    assert_eq!(
        corrected_av1_bitrate(200_000, 10.0, 10_000_000),
        100_000,
        "an oversized analysis pass must not drop below the planning floor"
    );
    assert_eq!(
        corrected_av1_bitrate(200_000, 1.0, 1),
        800_000,
        "an undersized analysis pass must not exceed four times the target"
    );
    assert_eq!(
        corrected_av1_bitrate(200_000, 10.0, 250_000),
        200_000,
        "an analysis pass at the target size needs no correction"
    );
}
