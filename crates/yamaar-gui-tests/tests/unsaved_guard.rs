//! New Project and Exit ask before they throw away unsaved changes; with nothing unsaved they go straight through.
use yamaar_ui::app::{AppKey, StudioApp};
use yamaar_ui::appmenu::{cmd, MenuRequest};
use yamaar_ui::browser::ProjectRequest;

fn fresh() -> StudioApp {
    let mut a = StudioApp::new();
    a.studio.header.unsaved = false;
    a
}

#[test]
fn nothing_unsaved_means_no_question() {
    let mut a = fresh();
    a.menu_command(cmd::FILE_NEW);
    assert!(a.prompt_text().is_none());
    assert!(matches!(
        a.project_requests.pop(),
        Some(ProjectRequest::NewFromTemplate(_))
    ));
    a.menu_command(cmd::FILE_EXIT);
    assert!(a.prompt_text().is_none());
    assert!(a
        .take_menu_requests()
        .iter()
        .any(|r| matches!(r, MenuRequest::Quit)));
}

#[test]
fn unsaved_changes_make_new_project_ask_first() {
    let mut a = fresh();
    a.studio.header.unsaved = true;
    assert!(a.has_unsaved_changes());
    a.menu_command(cmd::FILE_NEW);
    assert!(a.prompt_text().is_some());
    assert!(
        a.project_requests.is_empty(),
        "nothing happens before the answer"
    );
    assert!(a.key(AppKey::Escape));
    assert!(a.project_requests.is_empty());
    a.menu_command(cmd::FILE_NEW);
    assert!(a.key(AppKey::Enter));
    assert!(matches!(
        a.project_requests.pop(),
        Some(ProjectRequest::NewFromTemplate(_))
    ));
}

#[test]
fn unsaved_changes_make_exit_ask_first() {
    let mut a = fresh();
    a.studio.header.unsaved = true;
    a.menu_command(cmd::FILE_EXIT);
    assert!(a
        .take_menu_requests()
        .iter()
        .all(|r| !matches!(r, MenuRequest::Quit)));
    assert!(a.key(AppKey::Enter));
    assert!(a
        .take_menu_requests()
        .iter()
        .any(|r| matches!(r, MenuRequest::Quit)));
}
