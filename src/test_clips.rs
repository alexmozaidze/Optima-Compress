use slint::{ModelRc, SharedString, VecModel};

use crate::{AppWindow, AudioTrack, ClipData, ClipState};

#[derive(Clone, Copy)]
struct SampleTrack {
    name: &'static str,
    info: &'static str,
    enabled: bool,
}

struct SampleClip {
    file_name: &'static str,
    metadata: &'static str,
    state: ClipState,
    progress: f32,
    output_path: String,
    audio_tracks: Vec<SampleTrack>,
}

const RANKED_HIGHLIGHTS_TRACKS: [SampleTrack; 9] = [
    SampleTrack {
        name: "Game audio",
        info: "AAC · Stereo · 48 kHz",
        enabled: true,
    },
    SampleTrack {
        name: "Microphone",
        info: "AAC · Mono · 48 kHz",
        enabled: true,
    },
    SampleTrack {
        name: "Party chat",
        info: "Opus · Stereo · 48 kHz",
        enabled: false,
    },
    SampleTrack {
        name: "Music",
        info: "AAC · Stereo · 48 kHz",
        enabled: false,
    },
    SampleTrack {
        name: "Commentary",
        info: "AAC · Mono · 48 kHz",
        enabled: false,
    },
    SampleTrack {
        name: "System audio",
        info: "AAC · Stereo · 48 kHz",
        enabled: false,
    },
    SampleTrack {
        name: "Alerts",
        info: "AAC · Mono · 48 kHz",
        enabled: false,
    },
    SampleTrack {
        name: "Voice chat",
        info: "Opus · Mono · 48 kHz",
        enabled: true,
    },
    SampleTrack {
        name: "Sound effects",
        info: "AAC · Stereo · 48 kHz",
        enabled: false,
    },
];

const FRIEND_CLIP_TRACKS: [SampleTrack; 2] = [
    SampleTrack {
        name: "Desktop audio",
        info: "AAC · Stereo · 48 kHz",
        enabled: true,
    },
    SampleTrack {
        name: "Microphone",
        info: "AAC · Mono · 44.1 kHz",
        enabled: true,
    },
];

fn audio_track(track: SampleTrack) -> AudioTrack {
    AudioTrack {
        name: track.name.into(),
        info: track.info.into(),
        enabled: track.enabled,
    }
}

fn clip(ui: &AppWindow, sample: SampleClip) -> ClipData {
    ClipData {
        file_name: sample.file_name.into(),
        source_path: SharedString::default(),
        output_path: sample.output_path.into(),
        metadata: sample.metadata.into(),
        state: sample.state,
        progress: sample.progress,
        selected: false,
        audio_tracks: ModelRc::new(VecModel::from(
            sample
                .audio_tracks
                .into_iter()
                .map(audio_track)
                .collect::<Vec<_>>(),
        )),
        options: ui.get_default_options(),
    }
}

fn finished_output_path() -> String {
    std::env::temp_dir()
        .join("optima-compress-test/Friend_Clip.mp4")
        .to_string_lossy()
        .into_owned()
}

pub fn install(ui: &AppWindow) {
    let clips = vec![
        clip(
            ui,
            SampleClip {
                file_name: "ShadowPlay_Clip_01.mp4",
                metadata: "2:45 · 1080p · 142 MB",
                state: ClipState::Waiting,
                progress: 0.0,
                output_path: String::new(),
                audio_tracks: Vec::new(),
            },
        ),
        clip(
            ui,
            SampleClip {
                file_name: "Ranked_Highlights.mp4",
                metadata: "1:12 · 1080p · 86 MB",
                state: ClipState::Compressing,
                progress: 0.58,
                output_path: String::new(),
                audio_tracks: RANKED_HIGHLIGHTS_TRACKS.to_vec(),
            },
        ),
        clip(
            ui,
            SampleClip {
                file_name: "Friend_Clip.mp4",
                metadata: "0:30 · 720p · 18 MB",
                state: ClipState::Finished,
                progress: 1.0,
                output_path: finished_output_path(),
                audio_tracks: FRIEND_CLIP_TRACKS.to_vec(),
            },
        ),
    ];
    ui.set_clips(ModelRc::new(VecModel::from(clips)));
}
