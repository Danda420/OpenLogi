//! Named macro library: accessors, persistence, and the shape on disk.

use super::*;
use crate::binding::WorkflowStep;

fn definition(text: &str) -> MacroDefinition {
    MacroDefinition::new(steps(text), MacroRepeat::NoRepeat)
}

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
    config.set_macro("greeting", definition("hello"));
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
    config.set_macro("mine", definition("first"));
    config.set_macro("mine", definition("second"));
    assert_eq!(config.macros.len(), 1);
    assert_eq!(config.macro_steps("mine"), Some(steps("second").as_slice()));
}

#[test]
fn an_empty_macro_removes_the_name() {
    let mut config = Config::default();
    config.set_macro("mine", definition("first"));
    config.set_macro("mine", MacroDefinition::default());
    assert!(config.macros.is_empty());
    assert_eq!(config.macro_steps("mine"), None);
}

#[test]
fn removing_a_macro_reports_whether_it_existed() {
    let mut config = Config::default();
    config.set_macro("mine", definition("first"));
    assert!(config.remove_macro("mine"));
    assert!(!config.remove_macro("mine"));
}

#[test]
fn renaming_keeps_the_steps_and_refuses_blank_or_taken_names() {
    let mut config = Config::default();
    config.set_macro("old", definition("hello"));
    config.set_macro("taken", definition("other"));

    assert!(config.rename_macro("old", "new"));
    assert_eq!(config.macro_steps("new"), Some(steps("hello").as_slice()));
    assert_eq!(config.macro_steps("old"), None);

    assert!(!config.rename_macro("new", "  "));
    assert!(!config.rename_macro("new", "taken"));
    assert!(!config.rename_macro("missing", "whatever"));
    assert_eq!(config.macro_steps("new"), Some(steps("hello").as_slice()));
}

#[test]
fn the_repeat_mode_roundtrips() {
    let mut config = Config::default();
    config.set_macro(
        "loop",
        MacroDefinition::new(steps("x"), MacroRepeat::WhileHeld),
    );
    let loaded = write_and_read(&config);
    assert_eq!(
        loaded.macro_definition("loop").map(|d| d.repeat),
        Some(MacroRepeat::WhileHeld)
    );
}

#[test]
fn a_legacy_step_array_reads_as_a_no_repeat_macro() {
    let config: Config = toml::from_str(
        r#"schema_version = 11
[[macros.legacy]]
PressKey = "A"

[[macros.legacy]]
Delay = { millis = 20 }
"#,
    )
    .expect("legacy macro shape");

    let definition = config.macro_definition("legacy").expect("kept");
    assert_eq!(definition.repeat, MacroRepeat::NoRepeat);
    assert_eq!(definition.steps.len(), 2);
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

#[test]
fn replacing_a_macro_action_updates_every_binding_shape() {
    use std::collections::BTreeMap;

    use crate::binding::{
        Action, Binding, ButtonId, GestureDirection, LongPressBinding, WheelHoldBinding,
        WorkflowStep,
    };
    use crate::config::MacroRepeat;

    let old = MacroDefinition::new(
        vec![WorkflowStep::TypeText("old".into())],
        MacroRepeat::NoRepeat,
    )
    .action();
    let new = MacroDefinition::new(
        vec![WorkflowStep::TypeText("new".into())],
        MacroRepeat::WhileHeld,
    )
    .action();
    let mut cfg = Config::default();
    cfg.set_binding("dev", ButtonId::Back, Binding::Single(old.clone()));
    cfg.set_binding(
        "dev",
        ButtonId::Forward,
        Binding::Gesture(BTreeMap::from([(GestureDirection::Click, old.clone())])),
    );
    cfg.set_binding(
        "dev",
        ButtonId::MiddleClick,
        Binding::LongPress(LongPressBinding::new(old.clone(), Action::Copy)),
    );
    cfg.set_binding(
        "dev",
        ButtonId::G6,
        Binding::WheelHold(WheelHoldBinding::horizontal_scroll(old.clone())),
    );
    cfg.set_per_app_binding("dev", "app", ButtonId::Back, Some(old.clone()));
    cfg.set_gshift_binding("dev", ButtonId::Back, Some(old.clone()));

    assert_eq!(cfg.replace_action_everywhere(&old, &new), 6);

    let bindings = cfg.stored_bindings("dev");
    assert_eq!(bindings[&ButtonId::Back], Binding::Single(new.clone()));
    assert_eq!(
        bindings[&ButtonId::Forward].click_action(),
        new,
        "gesture click arm"
    );
    assert_eq!(
        bindings[&ButtonId::MiddleClick].click_action(),
        new,
        "long-press short arm"
    );
    assert_eq!(
        bindings[&ButtonId::G6].click_action(),
        new,
        "wheel-hold click"
    );
    assert_eq!(
        cfg.devices["dev"].per_app_bindings["app"][&ButtonId::Back],
        new
    );
    assert_eq!(cfg.devices["dev"].gshift_bindings[&ButtonId::Back], new);
}
