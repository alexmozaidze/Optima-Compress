use super::*;
use crate::test_support::{TestDirectory, write_audio, write_image, write_video};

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
