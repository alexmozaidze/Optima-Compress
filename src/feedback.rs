use crate::AppWindow;

pub(crate) fn append_feedback_message(ui: &AppWindow, message: String) {
    if message.is_empty() {
        return;
    }
    let previous = ui.get_import_message();
    let combined = if previous.is_empty() {
        message
    } else {
        format!("{previous}\n{message}")
    };
    ui.set_import_message(combined.into());
}
