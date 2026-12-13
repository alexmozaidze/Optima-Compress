use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc;

use slint::Model;

use super::{ImportFixture, wait_for_clip_count, wait_for_import};
use crate::picker::{PickerError, connect_with_opener, poll_picker};
use crate::test_support::{TestDirectory, write_video};

pub(super) fn cancelled_and_failed_pickers_report_feedback(fixture: &ImportFixture) {
    let ui = &fixture.ui;
    let importer = &fixture.importer;
    let (sender, receiver) = mpsc::channel();
    let pending = RefCell::new(Some(receiver));
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    ui.set_import_message("Previous rejection.".into());

    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_some());
    assert!(timer.running());
    assert_eq!(ui.get_import_message(), "Previous rejection.");

    drop(sender);
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert_eq!(
        ui.get_import_message(),
        "Previous rejection.\nFile chooser closed unexpectedly."
    );

    let (sender, receiver) = mpsc::channel();
    *pending.borrow_mut() = Some(receiver);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    sender.send(Ok(None)).expect("deliver cancelled chooser");
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert!(!ui.get_importing());
    assert_eq!(
        ui.get_import_message(),
        "Previous rejection.\nFile chooser closed unexpectedly."
    );

    let (sender, receiver) = mpsc::channel();
    *pending.borrow_mut() = Some(receiver);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    let failure = PickerError::Failed(ashpd::Error::NoResponse);
    let expected_message =
        format!("Previous rejection.\nFile chooser closed unexpectedly.\n{failure}");
    sender
        .send(Err(failure))
        .expect("deliver chooser failure");
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert_eq!(ui.get_import_message(), expected_message);

    let initial_clip_count = ui.get_clips().row_count();
    let (sender, receiver) = mpsc::channel();
    *pending.borrow_mut() = Some(receiver);
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        || {},
    );
    sender
        .send(Ok(Some(vec![fixture.video.clone()])))
        .expect("deliver picked video");
    poll_picker(ui, importer, &pending, &timer);
    assert!(pending.borrow().is_none());
    assert!(!timer.running());
    assert!(
        ui.get_importing(),
        "A completed picker must forward its selected files to the importer"
    );
    wait_for_import(ui);
    assert_eq!(ui.get_clips().row_count(), initial_clip_count + 1);
    assert_eq!(
        ui.get_clips()
            .row_data(initial_clip_count)
            .unwrap()
            .source_path,
        fixture.video.to_str().expect("UTF-8 fixture path")
    );
}

pub(super) fn successful_pickers_import_and_allow_retry(fixture: &ImportFixture) {
    let ui = &fixture.ui;
    let importer = &fixture.importer;
    let directory = TestDirectory::new("picker-success");
    let first_video = directory.file("first.mkv");
    let second_video = directory.file("second.mkv");
    write_video(&first_video);
    write_video(&second_video);
    let initial_clip_count = ui.get_clips().row_count();

    let (first_sender, first_receiver) = mpsc::channel();
    let (second_sender, second_receiver) = mpsc::channel();
    let receivers = std::rc::Rc::new(RefCell::new(VecDeque::from([
        first_receiver,
        second_receiver,
    ])));
    let opener_receivers = receivers.clone();
    connect_with_opener(ui, importer, move || {
        opener_receivers
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| PickerError::Spawn(std::io::Error::other("No picker receiver")))
    });

    ui.invoke_add_videos_requested();
    first_sender
        .send(Ok(Some(vec![first_video.clone()])))
        .expect("deliver first picker result");
    wait_for_clip_count(ui, initial_clip_count + 1);
    assert!(!ui.get_importing());
    assert_eq!(
        ui.get_clips()
            .row_data(initial_clip_count)
            .unwrap()
            .source_path,
        first_video.to_string_lossy().as_ref()
    );

    ui.invoke_add_videos_requested();
    second_sender
        .send(Ok(Some(vec![second_video.clone()])))
        .expect("deliver second picker result");
    wait_for_clip_count(ui, initial_clip_count + 2);
    assert!(!ui.get_importing());
    assert_eq!(
        ui.get_clips()
            .row_data(initial_clip_count + 1)
            .unwrap()
            .source_path,
        second_video.to_string_lossy().as_ref()
    );
}
