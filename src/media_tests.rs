use super::*;
use crate::test_support::{
    TestDirectory, write_audio, write_image, write_video, write_video_with_audio,
    write_video_with_two_audio_tracks,
};

#[test]
fn content_not_extension_decides_which_files_in_a_mixed_batch_are_videos() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("mixed");
    let video = directory.file("game #1 % тест.txt");
    let audio = directory.file("audio.mp4");
    let image = directory.file("still.mp4");
    let text = directory.file("text.mp4");
    let empty = directory.file("empty.mp4");
    let corrupt = directory.file("truncated.mkv");
    let unsupported = directory.file("unsupported.mkv");
    let missing = directory.file("missing.mp4");
    write_video(&video);
    write_audio(&audio);
    write_image(&image);
    std::fs::write(&text, b"This is not a video.").expect("write text fixture");
    std::fs::write(&empty, []).expect("write empty fixture");
    let mut truncated = std::fs::read(&video).expect("read video fixture");
    truncated.truncate(16);
    std::fs::write(&corrupt, truncated).expect("write truncated fixture");
    let mut unknown_codec = std::fs::read(&video).expect("read video fixture");
    let codec = b"V_VP8";
    let start = unknown_codec
        .windows(codec.len())
        .position(|bytes| bytes == codec)
        .expect("VP8 codec identifier");
    unknown_codec[start..start + codec.len()].copy_from_slice(b"V_XYZ");
    std::fs::write(&unsupported, unknown_codec).expect("write unsupported codec fixture");

    let batch = inspect_files(vec![
        video.clone(),
        audio.clone(),
        image.clone(),
        text.clone(),
        empty.clone(),
        corrupt.clone(),
        unsupported.clone(),
        missing.clone(),
        directory.0.clone(),
    ])
    .expect("inspect mixed batch");

    assert_eq!(batch.videos.len(), 1, "{batch:?}");
    assert_eq!(batch.videos[0].path(), video);
    assert_eq!(
        batch.videos[0].size_bytes(),
        std::fs::metadata(&video).unwrap().len()
    );
    assert_eq!(batch.rejected.len(), 8, "{batch:?}");
    for (path, expected) in [
        (audio, VideoError::NotVideo),
        (image, VideoError::StillImage),
        (unsupported, VideoError::MissingPlugins),
    ] {
        let rejection = batch
            .rejected
            .iter()
            .find(|rejection| rejection.path == path)
            .expect("file must be rejected");
        assert_eq!(rejection.error, expected, "{rejection:?}");
    }
    // NOTE: typefind classification varies by plugin set, so accept either rejection category.
    for path in [text, empty, corrupt] {
        let rejection = batch
            .rejected
            .iter()
            .find(|rejection| rejection.path == path)
            .expect("file must be rejected");
        assert!(
            matches!(
                rejection.error,
                VideoError::NotVideo | VideoError::Discovery(_)
            ),
            "{rejection:?}"
        );
    }
    for path in [missing, directory.0.clone()] {
        let rejection = batch
            .rejected
            .iter()
            .find(|rejection| rejection.path == path)
            .unwrap();
        assert!(
            matches!(rejection.error, VideoError::Unreadable(_)),
            "{rejection:?}"
        );
    }
}

#[test]
fn video_imports_expose_audio_track_metadata() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("audio-metadata");
    let video = directory.file("with-audio.mkv");
    write_video_with_audio(&video);

    let batch = inspect_files(vec![video]).expect("inspect video with audio");
    assert_eq!(batch.videos.len(), 1, "{batch:?}");
    let tracks = batch.videos[0].audio_tracks();
    assert_eq!(tracks.len(), 1, "{tracks:?}");
    assert_eq!(tracks[0].name, "Audio 1");
    assert!(tracks[0].info.contains("Vorbis"), "{tracks:?}");
    assert!(tracks[0].info.contains("Mono"), "{tracks:?}");
    assert!(tracks[0].info.contains("44.1 kHz"), "{tracks:?}");
}

#[test]
fn audio_metadata_formatters_preserve_codec_layout_and_rate() {
    use gstreamer_audio::AudioChannelPosition as Position;

    let _gst = crate::test_support::lock_gst_tests();
    gst::init().expect("initialize GStreamer for metadata formatting");
    let mp3 = gst::Structure::builder("audio/mpeg")
        .field("mpegversion", 1i32)
        .build();
    let aac = gst::Structure::builder("audio/mpeg")
        .field("mpegversion", 4i32)
        .build();
    assert_eq!(codec_name(&mp3), "MP3");
    assert_eq!(codec_name(&aac), "AAC");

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
    assert_eq!(sample_rate_label(22_050), "22.05 kHz");
    assert_eq!(sample_rate_label(44_100), "44.1 kHz");
    assert_eq!(sample_rate_label(48_000), "48 kHz");
    assert_eq!(sample_rate_label(96_000), "96 kHz");
}

#[test]
fn discovery_errors_map_to_user_facing_categories() {
    assert_eq!(
        discovery_error(gst::glib::Error::new(
            gst::CoreError::MissingPlugin,
            "Missing decoder"
        )),
        VideoError::MissingPlugins
    );
    assert_eq!(
        discovery_error(gst::glib::Error::new(
            gst::StreamError::CodecNotFound,
            "Unknown codec"
        )),
        VideoError::MissingPlugins
    );
    assert_eq!(
        discovery_error(gst::glib::Error::new(
            gst::StreamError::TypeNotFound,
            "No type"
        )),
        VideoError::NotVideo
    );
    assert!(matches!(
        discovery_error(gst::glib::Error::new(
            gst::ResourceError::OpenRead,
            "Denied"
        )),
        VideoError::Unreadable(_)
    ));
    assert!(matches!(
        discovery_error(gst::glib::Error::new(gst::StreamError::Decode, "Bad data")),
        VideoError::Discovery(_)
    ));
}

#[test]
fn an_empty_selection_needs_no_media_discovery() {
    let batch = inspect_files(vec![]).expect("empty batch");
    assert!(batch.videos.is_empty());
    assert!(batch.rejected.is_empty());
}

#[cfg(unix)]
#[test]
fn paths_that_cannot_round_trip_through_the_ui_are_rejected() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("non-utf8");
    let original = directory.file("video.mkv");
    let path = directory
        .0
        .join(OsString::from_vec(b"video-\xff.mkv".to_vec()));
    write_video(&original);
    std::fs::rename(original, &path).expect("rename video fixture");

    let batch = inspect_files(vec![path.clone()]).expect("inspect non-UTF-8 path");
    assert!(batch.videos.is_empty(), "{batch:?}");
    assert_eq!(batch.rejected.len(), 1);
    assert_eq!(batch.rejected[0].path, path);
    assert_eq!(
        batch.rejected[0].error,
        VideoError::Unreadable("File path is not valid UTF-8.".into())
    );
}

#[test]
fn discovered_streams_expose_stable_stream_ids() {
    let _gst = crate::test_support::lock_gst_tests();
    let directory = TestDirectory::new("stream-ids");
    let video = directory.file("tracks.mkv");
    write_video_with_two_audio_tracks(&video);

    let batch = inspect_files(vec![video]).expect("inspect two-track video");
    let file = batch.videos.first().expect("one video");

    assert!(
        file.video_stream_id().is_some_and(|id| !id.is_empty()),
        "stream-id selection needs the video id"
    );
    let audio_ids: Vec<_> = file
        .audio_tracks()
        .iter()
        .map(|track| track.stream_id.as_deref())
        .collect();
    assert_eq!(audio_ids.len(), 2);
    assert!(
        audio_ids
            .iter()
            .all(|id| id.is_some_and(|id| !id.is_empty())),
        "every audio track needs its stream id: {audio_ids:?}"
    );
}
