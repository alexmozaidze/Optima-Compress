use slint::{ModelRc, SharedString, VecModel};

use crate::media::VideoFile;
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
    let path = video.path();
    let file_name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    let audio_tracks: Vec<AudioTrack> = video
        .audio_tracks()
        .iter()
        .enumerate()
        .map(|(index, track)| AudioTrack {
            name: track.name.clone().into(),
            info: track.info.clone().into(),
            enabled: index == 0,
            stream_index: track.stream_index as i32,
        })
        .collect();
    ClipData {
        file_name: file_name.into_owned().into(),
        source_path: path.to_string_lossy().into_owned().into(),
        output_path: SharedString::default(),
        metadata: size_label(video.size_bytes()),
        state: ClipState::Waiting,
        progress: 0.0,
        selected: false,
        audio_tracks: ModelRc::new(VecModel::from(audio_tracks)),
        options: options.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::size_label;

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
}
