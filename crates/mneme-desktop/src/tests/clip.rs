use super::*;

#[test]
fn absent_worker_configuration_has_no_side_effects() {
    let mut state = State::initial();
    let _task = navigation::update(&mut state, navigation::Action::ClipUrl);
    assert!(!state.is_clip_form_open);
    assert!(state.message.contains("not configured"));
    assert!(state.work.command.instruction.is_none());
}
