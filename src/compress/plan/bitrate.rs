use super::EncodeError;

const MEBIBYTE: f64 = 1024.0 * 1024.0;
const CONTAINER_RESERVE_BYTES: u64 = 64 * 1024;
const AUDIO_BITRATE_BPS: u64 = 128_000;
const MIN_VIDEO_BITRATE_BPS: u64 = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::compress) struct BitratePlan {
    pub total_bitrate_bps: u32,
    pub video_bitrate_bps: u32,
    pub audio_bitrate_bps: u32,
    pub audio_track_bitrates: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::compress) struct BitrateBudget {
    pub target_mebibytes: f64,
    pub duration_seconds: f64,
    pub audio_track_count: usize,
}

pub(in crate::compress) fn bitrate_plan(budget: BitrateBudget) -> Result<BitratePlan, EncodeError> {
    let is_target_usable = budget.target_mebibytes.is_finite() && budget.target_mebibytes > 0.0;
    if !is_target_usable {
        return Err(EncodeError::OptionNotPositiveFinite {
            field: "target size",
        });
    }

    let is_duration_usable = budget.duration_seconds.is_finite() && budget.duration_seconds > 0.0;
    if !is_duration_usable {
        return Err(EncodeError::DurationNotPositive);
    }

    let target_bytes = (budget.target_mebibytes * MEBIBYTE).round();
    let is_target_representable = target_bytes.is_finite() && target_bytes < u64::MAX as f64;
    if !is_target_representable {
        return Err(EncodeError::TargetSizeTooLarge);
    }

    let total_bitrate = ((target_bytes as u64).saturating_sub(CONTAINER_RESERVE_BYTES) as f64 * 8.0
        / budget.duration_seconds)
        .floor() as u64;
    let audio_bitrate = if budget.audio_track_count == 0 {
        0
    } else {
        AUDIO_BITRATE_BPS.min(total_bitrate / 4)
    };
    let video_bitrate = total_bitrate.saturating_sub(audio_bitrate);
    if video_bitrate < MIN_VIDEO_BITRATE_BPS {
        return Err(EncodeError::TargetTooSmall);
    }

    let total_bitrate = bitrate_to_u32(total_bitrate)?;
    let video_bitrate = bitrate_to_u32(video_bitrate)?;
    let audio_bitrate = bitrate_to_u32(audio_bitrate)?;
    let audio_track_bitrates = split_audio_bitrate(audio_bitrate, budget.audio_track_count);

    Ok(BitratePlan {
        total_bitrate_bps: total_bitrate,
        video_bitrate_bps: video_bitrate,
        audio_bitrate_bps: audio_bitrate,
        audio_track_bitrates,
    })
}

fn bitrate_to_u32(bitrate_bps: u64) -> Result<u32, EncodeError> {
    u32::try_from(bitrate_bps).map_err(|_| EncodeError::TargetSizeTooLarge)
}

fn split_audio_bitrate(total: u32, track_count: usize) -> Vec<u32> {
    if track_count == 0 {
        return Vec::new();
    }

    let per_track = total / track_count as u32;
    let remainder = total % track_count as u32;

    (0..track_count)
        .map(|index| per_track + u32::from(index < remainder as usize))
        .collect()
}

pub(in crate::compress) fn corrected_av1_bitrate(
    target_bps: u32,
    duration_seconds: f64,
    analysis_bytes: u64,
) -> u32 {
    let desired_bytes = target_bps as f64 * duration_seconds / 8.0;
    (target_bps as f64 * desired_bytes / analysis_bytes as f64)
        .round()
        .clamp(
            MIN_VIDEO_BITRATE_BPS as f64,
            (target_bps as f64 * 4.0).min(i32::MAX as f64),
        ) as u32
}
