use crate::AppWindow;

const FEEDBACK_BYTE_CAP: usize = 16 * 1024;
const TRUNCATION_MARKER: &str = "[earlier feedback truncated]";

pub(crate) fn append_feedback_message(ui: &AppWindow, message: String) {
    if let Some(feedback) = appended_feedback(&ui.get_import_message(), &message) {
        ui.set_import_message(feedback.into());
    }
}

fn appended_feedback(previous: &str, message: &str) -> Option<String> {
    if message.is_empty() {
        return None;
    }
    let combined = if previous.is_empty() {
        message.to_owned()
    } else {
        format!("{previous}\n{message}")
    };
    Some(bounded_feedback(combined))
}

// NOTE: keep feedback bounded so a long rejection run cannot grow the message without limit.
fn bounded_feedback(text: String) -> String {
    if text.len() <= FEEDBACK_BYTE_CAP {
        return text;
    }
    let window_start = text.len() - FEEDBACK_BYTE_CAP;
    let boundary = (window_start..text.len())
        .find(|&index| text.is_char_boundary(index))
        .expect("a truncated string has a char boundary before its end");
    let retained = match text[boundary..].find('\n') {
        Some(offset) => &text[boundary + offset + 1..],
        None => &text[boundary..],
    };
    format!("{TRUNCATION_MARKER}\n{retained}")
}

#[cfg(test)]
mod tests {
    use super::{FEEDBACK_BYTE_CAP, TRUNCATION_MARKER, appended_feedback};

    #[test]
    fn an_empty_message_keeps_the_previous_feedback() {
        assert_eq!(appended_feedback("previous", ""), None);
    }

    #[test]
    fn feedback_keeps_the_most_recent_complete_lines() {
        let previous = (0..2_000)
            .map(|line| format!("line {line:04}"))
            .collect::<Vec<_>>()
            .join("\n");
        let feedback = appended_feedback(&previous, "newest").expect("non-empty message");

        assert!(feedback.starts_with(TRUNCATION_MARKER), "{feedback:.80}");
        let retained = feedback
            .strip_prefix(TRUNCATION_MARKER)
            .and_then(|rest| rest.strip_prefix('\n'))
            .expect("truncation marker starts the retained text");
        assert!(
            retained.starts_with("line "),
            "truncation must land on a line boundary"
        );
        assert!(feedback.ends_with("\nnewest"));
        assert!(!feedback.contains("line 0000"));
        assert!(feedback.contains("line 1999"));
        assert!(retained.len() <= FEEDBACK_BYTE_CAP, "{}", retained.len());
    }

    #[test]
    fn feedback_under_the_cap_is_unchanged() {
        assert_eq!(
            appended_feedback("previous", "next").as_deref(),
            Some("previous\nnext")
        );
    }
}
