//! Test-only window: seeds sample clips and runs the UI without the compression host.
//!
//! The rows mirror `tests/fixtures/three-clips.json`, which drives the same window through
//! `slint-viewer`, so both UI test stacks describe one dataset.

use optima_compress::{AppWindow, AudioTrack, ClipData, ClipState};
use slint::{ModelRc, SharedString, VecModel};

const RANKED_HIGHLIGHTS_TRACKS: [(&str, &str, bool); 9] = [
    ("Game audio", "AAC · Stereo · 48 kHz", true),
    ("Microphone", "AAC · Mono · 48 kHz", true),
    ("Party chat", "Opus · Stereo · 48 kHz", false),
    ("Music", "AAC · Stereo · 48 kHz", false),
    ("Commentary", "AAC · Mono · 48 kHz", false),
    ("System audio", "AAC · Stereo · 48 kHz", false),
    ("Alerts", "AAC · Mono · 48 kHz", false),
    ("Voice chat", "Opus · Mono · 48 kHz", true),
    ("Sound effects", "AAC · Stereo · 48 kHz", false),
];

const FRIEND_CLIP_TRACKS: [(&str, &str, bool); 2] = [
    ("Desktop audio", "AAC · Stereo · 48 kHz", true),
    ("Microphone", "AAC · Mono · 44.1 kHz", true),
];

fn clip(
    ui: &AppWindow,
    file_name: &str,
    metadata: &str,
    state: ClipState,
    progress: f32,
    output_path: &str,
    tracks: &[(&str, &str, bool)],
) -> ClipData {
    let audio_tracks = tracks
        .iter()
        .map(|&(name, info, enabled)| AudioTrack {
            name: name.into(),
            info: info.into(),
            enabled,
        })
        .collect::<Vec<_>>();

    ClipData {
        file_name: file_name.into(),
        source_path: SharedString::default(),
        output_path: output_path.into(),
        metadata: metadata.into(),
        state,
        progress,
        selected: false,
        audio_tracks: ModelRc::new(VecModel::from(audio_tracks)),
        options: ui.get_default_options(),
    }
}

fn install(ui: &AppWindow) {
    let clips = vec![
        clip(
            ui,
            "ShadowPlay_Clip_01.mp4",
            "2:45 · 1080p · 142 MB",
            ClipState::Waiting,
            0.0,
            "",
            &[],
        ),
        clip(
            ui,
            "Ranked_Highlights.mp4",
            "1:12 · 1080p · 86 MB",
            ClipState::Compressing,
            0.58,
            "",
            &RANKED_HIGHLIGHTS_TRACKS,
        ),
        clip(
            ui,
            "Friend_Clip.mp4",
            "0:30 · 720p · 18 MB",
            ClipState::Finished,
            1.0,
            "/tmp/optima-compress-test/Friend_Clip.mp4",
            &FRIEND_CLIP_TRACKS,
        ),
    ];
    ui.set_clips(ModelRc::new(VecModel::from(clips)));
}

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    optima_compress::run_ui(install)
}
