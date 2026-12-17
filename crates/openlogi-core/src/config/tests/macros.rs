//! Named macro library: accessors, persistence, and the shape on disk.

use super::*;
use crate::binding::WorkflowStep;

fn steps(text: &str) -> Vec<WorkflowStep> {
    vec![
        WorkflowStep::TypeText(text.to_string()),
        WorkflowStep::Delay { millis: 120 },
        WorkflowStep::PressKey("Enter".parse().expect("valid shortcut")),
    ]
}

#[test]
fn a_named_macro_roundtrips_through_the_file() {
    let mut config = Config::default();
    config.set_macro("greeting", steps("hello"));
    assert_eq!(
        config.macro_steps("greeting"),
        Some(steps("hello").as_slice())
    );

    let loaded = write_and_read(&config);
    assert_eq!(loaded.macros, config.macros);
    assert_eq!(
        loaded.macro_steps("greeting"),
        Some(steps("hello").as_slice())
    );
}

#[test]
fn saving_under_an_existing_name_replaces_it() {
    let mut config = Config::default();
    config.set_macro("mine", steps("first"));
    config.set_macro("mine", steps("second"));
    assert_eq!(config.macros.len(), 1);
    assert_eq!(config.macro_steps("mine"), Some(steps("second").as_slice()));
}

#[test]
fn an_empty_macro_removes_the_name() {
    let mut config = Config::default();
    config.set_macro("mine", steps("first"));
    config.set_macro("mine", Vec::new());
    assert!(config.macros.is_empty());
    assert_eq!(config.macro_steps("mine"), None);
}

#[test]
fn removing_a_macro_reports_whether_it_existed() {
    let mut config = Config::default();
    config.set_macro("mine", steps("first"));
    assert!(config.remove_macro("mine"));
    assert!(!config.remove_macro("mine"));
}

#[test]
fn renaming_keeps_the_steps_and_refuses_blank_or_taken_names() {
    let mut config = Config::default();
    config.set_macro("old", steps("hello"));
    config.set_macro("taken", steps("other"));

    assert!(config.rename_macro("old", "new"));
    assert_eq!(config.macro_steps("new"), Some(steps("hello").as_slice()));
    assert_eq!(config.macro_steps("old"), None);

    assert!(!config.rename_macro("new", "  "));
    assert!(!config.rename_macro("new", "taken"));
    assert!(!config.rename_macro("missing", "whatever"));
    assert_eq!(config.macro_steps("new"), Some(steps("hello").as_slice()));
}

#[test]
fn an_old_config_without_macros_loads_with_an_empty_library() {
    let config: Config = toml::from_str("schema_version = 11\n").expect("old config");
    assert!(config.macros.is_empty());
}

#[test]
fn an_empty_library_stays_out_of_the_written_file() {
    let config = Config::default();
    let text = toml::to_string(&config).expect("serialize");
    assert!(!text.contains("macros"), "got: {text}");
}
