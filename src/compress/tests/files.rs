use crate::compress::files::{JobFiles, publish, publish_by_copy};
use crate::test_support::{TestDirectory, discard};

#[test]
fn finalizing_never_overwrites_and_derives_suffixes_from_the_source_stem() {
    let directory = TestDirectory::new("compress-finalize");
    let output_directory = directory.file("output");
    std::fs::create_dir_all(&output_directory).expect("create output directory");
    std::fs::write(output_directory.join("clip.mp4"), b"first").expect("write first output");
    std::fs::write(output_directory.join("clip-2.mp4"), b"second").expect("write second output");
    let files = JobFiles::new(&output_directory, std::path::Path::new("/videos/clip.mkv"))
        .expect("create job files");
    let temporary_output = files.temporary_output.clone();
    std::fs::write(&temporary_output, b"encoded").expect("write temporary output");

    let output_path = files.finalize().expect("finalize output");

    assert_eq!(output_path, output_directory.join("clip-3.mp4"));
    assert_eq!(
        std::fs::metadata(&output_path).expect("read output").len(),
        7
    );
    assert_eq!(
        std::fs::read(&output_path).expect("read output"),
        b"encoded"
    );
    assert_eq!(
        std::fs::read(output_directory.join("clip.mp4")).expect("read first output"),
        b"first"
    );
    assert_eq!(
        std::fs::read(output_directory.join("clip-2.mp4")).expect("read second output"),
        b"second"
    );
    assert!(!temporary_output.exists(), "the temporary file is consumed");
}

#[test]
fn copy_fallback_never_overwrites_an_existing_output() {
    let directory = TestDirectory::new("compress-copy-fallback");
    let source = directory.file("source.mp4");
    let destination = directory.file("clip.mp4");
    std::fs::write(&source, b"encoded").expect("write encoded file");
    std::fs::write(&destination, b"original").expect("write existing output");

    let error = publish_by_copy(&source, &destination)
        .expect_err("an existing output must not be overwritten");
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(
        std::fs::read(&destination).expect("read output"),
        b"original"
    );

    let fresh = directory.file("fresh.mp4");
    publish_by_copy(&source, &fresh).expect("copy to a fresh path");
    assert_eq!(
        std::fs::read(&fresh).expect("read fresh output"),
        b"encoded"
    );
}

#[cfg(unix)]
#[test]
fn publish_falls_back_when_hard_links_cross_devices() {
    use std::os::unix::fs::MetadataExt;

    let source_directory = std::path::Path::new("/dev/shm");
    if !source_directory.is_dir() {
        eprintln!("skipping cross-device publish: /dev/shm is absent");

        return;
    }

    let directory = TestDirectory::new("compress-cross-device");
    let source_device = std::fs::metadata(source_directory)
        .expect("source mount")
        .dev();
    let destination_device = std::fs::metadata(&directory.path)
        .expect("destination mount")
        .dev();
    let is_same_device = source_device == destination_device;
    if is_same_device {
        eprintln!("skipping cross-device publish: /dev/shm shares the destination filesystem");

        return;
    }

    let source = source_directory.join(format!("optima-publish-{}.bin", std::process::id()));
    let destination = directory.file("published.mp4");
    std::fs::write(&source, b"encoded").expect("write source");

    publish(&source, &destination).expect("copy fallback across devices");

    assert_eq!(
        std::fs::read(&destination).expect("read destination"),
        b"encoded"
    );
    discard(&source);
}
