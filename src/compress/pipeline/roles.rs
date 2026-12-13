use std::sync::atomic::{AtomicUsize, Ordering};

use gstreamer as gst;

use super::SelectedAudio;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::compress) enum PadRole {
    Video,
    Audio(usize),
    Discard,
}

#[derive(Clone, Copy)]
pub(in crate::compress) enum PadKind {
    Video,
    Audio,
    Other,
}

pub(in crate::compress) fn matching_stream_role(
    video_stream_id: Option<&str>,
    audio: &[SelectedAudio],
    stream_id: Option<&str>,
) -> Option<PadRole> {
    let stream_id = stream_id?;
    if video_stream_id == Some(stream_id) {
        return Some(PadRole::Video);
    }
    audio
        .iter()
        .position(|track| track.stream_id.as_deref() == Some(stream_id))
        .map(PadRole::Audio)
}

pub(in crate::compress) fn media_kind(caps: Option<&gst::Caps>) -> PadKind {
    let name = caps
        .and_then(|caps| caps.structure(0))
        .map(|structure| structure.name().to_owned());
    match name.as_deref() {
        Some("video/x-raw") => PadKind::Video,
        Some("audio/x-raw") => PadKind::Audio,
        _ => PadKind::Other,
    }
}

pub(in crate::compress) fn fallback_role(
    video_stream_id: Option<&str>,
    audio: &[SelectedAudio],
    kind: PadKind,
    audio_ordinal: &AtomicUsize,
) -> PadRole {
    match kind {
        PadKind::Video if video_stream_id.is_none() => PadRole::Video,
        PadKind::Audio if audio.iter().all(|track| track.stream_id.is_none()) => {
            let ordinal = audio_ordinal.fetch_add(1, Ordering::Relaxed);
            match audio.iter().position(|track| track.ordinal == ordinal) {
                Some(position) => PadRole::Audio(position),
                None => PadRole::Discard,
            }
        }
        _ => PadRole::Discard,
    }
}
