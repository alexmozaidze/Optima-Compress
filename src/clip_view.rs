use slint::{ModelRc, SharedString, VecModel};

use crate::media::{AudioTrack as MediaAudioTrack, VideoFile};
use crate::{AudioTrack, ClipData, ClipState, EncodingOptions};

pub(crate) fn size_label(bytes: u64) -> SharedString {
    const KILOBYTE: u64 = 1024;
    const MEGABYTE: u64 = KILOBYTE * 1024;
    // NOTE: compare rounded values so 1048575 bytes reads as 1 MB, not 1024 KB.
    if bytes >= MEGABYTE - KILOBYTE / 2 {
        format!("{:.0} MB", bytes as f64 / MEGABYTE as f64).into()
    } else if bytes >= KILOBYTE {
        format!("{:.0} KB", bytes as f64 / KILOBYTE as f64).into()
    } else {
        format!("{bytes} B").into()
    }
}

pub(crate) fn clip_from_video(video: &VideoFile, options: &EncodingOptions) -> ClipData {
    let path = video.utf8_path();
    let audio_tracks: Vec<AudioTrack> = video
        .audio_tracks()
        .iter()
        .enumerate()
        .map(|(index, track)| AudioTrack {
            name: track.name.clone().into(),
            info: audio_track_info(track).into(),
            enabled: index == 0,
            stream_index: i32::try_from(index).expect("audio track index fits in i32"),
        })
        .collect();
    ClipData {
        file_name: path.file_name().into(),
        source_path: path.as_str().into(),
        output_path: SharedString::default(),
        metadata: size_label(video.size_bytes()),
        state: ClipState::Waiting,
        progress: 0.0,
        selected: false,
        audio_tracks: ModelRc::new(VecModel::from(audio_tracks)),
        options: options.clone(),
    }
}

fn audio_track_info(track: &MediaAudioTrack) -> String {
    let channels = channel_layout(track.channel_mask, track.channels);
    let sample_rate = track.sample_rate_hz.map(sample_rate_label);
    [Some(track.codec.clone()), channels, sample_rate]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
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
        return format!("{kilohertz} kHz");
    }
    let fraction = format!("{remainder:03}");
    let fraction = fraction.trim_end_matches('0');
    format!("{kilohertz}.{fraction} kHz")
}

#[cfg(test)]
mod tests {
    use gstreamer_audio::AudioChannelPosition as Position;

    use super::{channel_layout, sample_rate_label, size_label};

    #[test]
    fn size_label_rounds_at_the_unit_boundary() {
        assert_eq!(size_label(0), "0 B");
        assert_eq!(size_label(512), "512 B");
        assert_eq!(size_label(2048), "2 KB");
        assert_eq!(size_label(2 * 1024 * 1024), "2 MB");
        assert_eq!(size_label(1_048_575), "1 MB");
        assert_eq!(size_label(1_048_064), "1 MB");
        assert_eq!(size_label(1_048_063), "1023 KB");
    }

    #[test]
    fn audio_labels_preserve_codec_layout_and_rate() {
        let bit = |position: Position| 1u64 << position as u32;
        let surround = bit(Position::FrontLeft)
            | bit(Position::FrontRight)
            | bit(Position::FrontCenter)
            | bit(Position::Lfe1)
            | bit(Position::RearLeft)
            | bit(Position::RearRight);
        assert_eq!(channel_layout(surround, 6).as_deref(), Some("5.1"));
        assert_eq!(
            channel_layout(
                surround | bit(Position::SideLeft) | bit(Position::SideRight),
                8
            )
            .as_deref(),
            Some("7.1")
        );
        assert_eq!(channel_layout(0, 6).as_deref(), Some("6 channels"));
        assert_eq!(sample_rate_label(11_025), "11.025 kHz");
        assert_eq!(sample_rate_label(22_050), "22.05 kHz");
        assert_eq!(sample_rate_label(44_100), "44.1 kHz");
        assert_eq!(sample_rate_label(48_000), "48 kHz");
        assert_eq!(sample_rate_label(96_000), "96 kHz");
    }
}
