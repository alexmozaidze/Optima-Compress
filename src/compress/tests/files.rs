use crate::compress::files::{JobFiles, publish_by_copy};
use crate::test_support::TestDirectory;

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
    assert_eq!(std::fs::metadata(&output_path).unwrap().len(), 7);
    assert_eq!(std::fs::read(&output_path).unwrap(), b"encoded");
    assert_eq!(
        std::fs::read(output_directory.join("clip.mp4")).unwrap(),
        b"first"
    );
    assert_eq!(
        std::fs::read(output_directory.join("clip-2.mp4")).unwrap(),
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
    assert_eq!(std::fs::read(&destination).unwrap(), b"original");

    let fresh = directory.file("fresh.mp4");
    publish_by_copy(&source, &fresh).expect("copy to a fresh path");
    assert_eq!(std::fs::read(&fresh).unwrap(), b"encoded");
}
