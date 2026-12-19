//! The Macros page: the named macro library and its editor.
//!
//! A macro is a named [`WorkflowStep`] sequence, stored in
//! [`Config::macros`](openlogi_core::config::Config::macros). The page records
//! keys and clicks into a draft, edits the draft's steps and delays, renames
//! or deletes saved macros, and hands nothing to the device itself: assigning
//! a macro to a button stays in the button picker, which copies the steps into
//! that button's binding.

use std::time::Instant;

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_kit::component::{
    Disableable as _, Selectable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{InputEvent, InputState},
    v_flex,
};
use openlogi_core::binding::{KeyCombo, MouseButton, WorkflowStep};
use openlogi_core::config::MacroRepeat;

use crate::features::binding_editor::{
    Recording, RecordsShortcut, ShortcutRecorder, compact_panel, editor_section,
};
use crate::features::mouse::editor_mode::{append_macro_chord, append_macro_step, nudge_delay};
use crate::state::AppState;
use crate::ui::components::{MenuRow, Pill, control_button, control_input};
use crate::ui::theme::{self, Palette, Typography as _};

/// Width of the macro list column.
const LIST_MIN_W: f32 = 220.;
/// Width of the editor column.
const EDITOR_MIN_W: f32 = 360.;

/// What the editor last had to say.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Saved,
    NameRequired,
    EmptyMacro,
    NameTaken,
    InvalidValue,
}

impl Notice {
    fn text(self) -> SharedString {
        match self {
            Self::Saved => tr!("macros.saved"),
            Self::NameRequired => tr!("macros.name_required"),
            Self::EmptyMacro => tr!("macros.empty_macro"),
            Self::NameTaken => tr!("macros.name_taken"),
            Self::InvalidValue => tr!("macros.invalid_value"),
        }
    }

    fn is_error(self) -> bool {
        self != Self::Saved
    }
}

pub struct MacrosPanel {
    /// The saved macro the draft came from, if any.
    selected: Option<String>,
    name_input: Entity<InputState>,
    /// Edits the payload of the selected step.
    step_input: Entity<InputState>,
    editing_step: Option<usize>,
    steps: Vec<WorkflowStep>,
    /// How the assigned button drives the sequence.
    repeat: MacroRepeat,
    recording: Option<ShortcutRecorder>,
    record_wanted: bool,
    last: Option<Instant>,
    record_focus: FocusHandle,
    notice: Option<Notice>,
    _name_events: Subscription,
}

impl MacrosPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr!("macros.name_placeholder")));
        let name_events = cx.subscribe(&name_input, |panel, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                panel.notice = None;
                cx.notify();
            }
        });
        let step_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!("macros.step_value_placeholder"))
        });
        Self {
            selected: None,
            name_input,
            step_input,
            editing_step: None,
            steps: Vec::new(),
            repeat: MacroRepeat::default(),
            recording: None,
            record_wanted: false,
            last: None,
            record_focus: cx.focus_handle(),
            notice: None,
            _name_events: name_events,
        }
    }

    /// Show a saved macro in the editor.
    fn load(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let definition =
            AppState::try_read(cx).and_then(|state| state.macros().get(&name).cloned());
        self.selected = Some(name.clone());
        self.steps = definition
            .as_ref()
            .map_or_else(Vec::new, |definition| definition.steps.clone());
        self.repeat = definition.map_or_else(MacroRepeat::default, |definition| definition.repeat);
        self.editing_step = None;
        self.recording = None;
        self.record_wanted = false;
        self.last = None;
        self.notice = None;
        self.name_input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        cx.notify();
    }

    /// Start a blank draft under a name no saved macro uses.
    fn start_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let base = tr!("macros.new_macro_default").to_string();
        let name = AppState::try_read(cx).map_or_else(
            || base.clone(),
            |state| {
                if !state.macros().contains_key(&base) {
                    return base.clone();
                }
                (2..=99)
                    .map(|n| format!("{base} {n}"))
                    .find(|candidate| !state.macros().contains_key(candidate))
                    .unwrap_or_else(|| base.clone())
            },
        );
        self.selected = None;
        self.steps.clear();
        self.repeat = MacroRepeat::default();
        self.editing_step = None;
        self.recording = None;
        self.record_wanted = false;
        self.last = None;
        self.notice = None;
        self.name_input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        cx.notify();
    }

    /// Persist the draft under its name, renaming the saved macro when the
    /// name changed.
    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.notice = Some(Notice::NameRequired);
            cx.notify();
            return;
        }
        if self.steps.is_empty() {
            self.notice = Some(Notice::EmptyMacro);
            cx.notify();
            return;
        }
        let old = self.selected.clone();
        let taken = AppState::try_read(cx).is_some_and(|state| {
            state.macros().contains_key(&name) && old.as_deref() != Some(&name)
        });
        if taken {
            self.notice = Some(Notice::NameTaken);
            cx.notify();
            return;
        }
        let steps = self.steps.clone();
        let repeat = self.repeat;
        if let Some(old) = old.as_deref().filter(|old| *old != name) {
            AppState::apply(cx, |state| state.rename_macro(old, &name));
        }
        AppState::apply(cx, |state| state.save_macro(&name, steps, repeat));
        self.selected = Some(name);
        self.notice = Some(Notice::Saved);
        cx.notify();
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(name) = self.selected.take() {
            AppState::apply(cx, |state| state.delete_macro(&name));
        }
        self.steps.clear();
        self.editing_step = None;
        self.recording = None;
        self.record_wanted = false;
        self.last = None;
        self.notice = None;
        self.name_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// Start capturing keys into the draft, or stop the capture. Captured
    /// keys append; the draft is only persisted by Save.
    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording.is_some() {
            self.recording = None;
            self.record_wanted = false;
        } else {
            self.record_wanted = true;
            self.recording = Some(ShortcutRecorder::start(&self.record_focus, window, cx));
        }
        cx.notify();
    }

    /// Append a mouse click, resuming the key capture if the click interrupted
    /// it (the pad takes focus for an instant even though it is not focusable).
    fn push_click(&mut self, button: MouseButton, window: &mut Window, cx: &mut Context<Self>) {
        append_macro_step(
            &mut self.steps,
            &mut self.last,
            WorkflowStep::MouseClick(button),
            Instant::now(),
        );
        if self.record_wanted && self.recording.is_none() {
            let view = cx.entity();
            window.defer(cx, move |window, cx| {
                view.update(cx, |panel, cx| {
                    if panel.record_wanted && panel.recording.is_none() {
                        panel.recording =
                            Some(ShortcutRecorder::start(&panel.record_focus, window, cx));
                    }
                });
            });
        }
        cx.notify();
    }

    /// Select a step for the payload editor below the list.
    fn select_step(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.steps.get(idx) else {
            return;
        };
        let value = match step {
            WorkflowStep::PressKey(combo) => combo.rendered_label(),
            WorkflowStep::Delay { millis } => millis.to_string(),
            WorkflowStep::TypeText(text)
            | WorkflowStep::RunAppleScript(text)
            | WorkflowStep::RunShellCommand(text) => text.clone(),
            WorkflowStep::MouseClick(_) => String::new(),
        };
        self.editing_step = Some(idx);
        self.step_input
            .update(cx, |input, cx| input.set_value(value, window, cx));
        cx.notify();
    }

    /// Apply the payload field to the selected step.
    fn commit_step(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.editing_step else {
            return;
        };
        let text = self.step_input.read(cx).value().to_string();
        let Some(step) = self.steps.get_mut(idx) else {
            return;
        };
        match step {
            WorkflowStep::PressKey(_) => {
                let Ok(combo) = text.parse::<KeyCombo>() else {
                    self.notice = Some(Notice::InvalidValue);
                    cx.notify();
                    return;
                };
                *step = WorkflowStep::PressKey(combo);
            }
            WorkflowStep::Delay { millis } => {
                let Ok(ms) = text.trim().parse::<u64>() else {
                    self.notice = Some(Notice::InvalidValue);
                    cx.notify();
                    return;
                };
                *millis = ms.min(600_000);
            }
            WorkflowStep::TypeText(value)
            | WorkflowStep::RunAppleScript(value)
            | WorkflowStep::RunShellCommand(value) => *value = text,
            WorkflowStep::MouseClick(_) => {}
        }
        self.notice = None;
        cx.notify();
    }

    fn remove_step(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.steps.len() {
            self.steps.remove(idx);
        }
        self.editing_step = None;
        cx.notify();
    }

    /// Move step `idx` by `delta` (−1 up, +1 down), keeping it selected.
    fn move_step(&mut self, idx: usize, delta: isize, cx: &mut Context<Self>) {
        let Some(target) = idx
            .checked_add_signed(delta)
            .filter(|t| *t < self.steps.len())
        else {
            return;
        };
        self.steps.swap(idx, target);
        self.editing_step = Some(target);
        cx.notify();
    }

    /// The macro list: every saved name with its step count, plus New.
    fn list(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let library: Vec<(String, usize)> = AppState::try_read(cx).map_or_else(Vec::new, |state| {
            state
                .macros()
                .iter()
                .map(|(name, definition)| (name.clone(), definition.steps.len()))
                .collect()
        });
        let selected = self.selected.clone();
        let view = cx.entity();
        v_flex()
            .gap_1()
            .w_full()
            .child(editor_section(tr!("macros.title"), pal))
            .when(library.is_empty(), |column| {
                column.child(
                    div()
                        .px_2()
                        .text_caption()
                        .text_color(pal.text_muted)
                        .child(tr!("macros.no_macros")),
                )
            })
            .children(library.into_iter().enumerate().map(|(idx, (name, count))| {
                let is_selected = selected.as_deref() == Some(name.as_str());
                let load_name = name.clone();
                let load_view = view.clone();
                MenuRow::new(("macro-list", idx))
                    .debug_selector(move || format!("macro-list-{idx}"))
                    .selected(is_selected)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(name.clone()))
                            .child(
                                div()
                                    .text_caption()
                                    .text_color(pal.text_muted)
                                    .child(step_count(count)),
                            ),
                    )
                    .on_click(move |_, window, cx| {
                        let name = load_name.clone();
                        load_view.update(cx, |panel, cx| panel.load(name, window, cx));
                    })
            }))
            .child(
                Button::new("macro-new")
                    .debug_selector(|| "macro-new".to_string())
                    .compact()
                    .outline()
                    .label(tr!("macros.new"))
                    .on_click({
                        let new_view = view.clone();
                        move |_, window, cx| {
                            new_view.update(cx, |panel, cx| panel.start_new(window, cx));
                        }
                    }),
            )
    }

    /// The editor: name and save/delete, recording, the step list, and the
    /// selected step's payload.
    #[expect(
        clippy::too_many_lines,
        reason = "the editor lays out the name row, recording controls, step list and step editor inline"
    )]
    fn editor(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let has_selection = self.selected.is_some();
        let recording = self.recording.is_some();
        let editing = self.editing_step;
        let steps = self.steps.clone();
        let notice = self.notice;
        let view = cx.entity();

        v_flex()
            .gap_2()
            .w_full()
            .child(editor_section(tr!("macros.editor"), pal))
            .child(
                h_flex()
                    .gap_2()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .debug_selector(|| "macro-name-input".into())
                            .child(control_input(&self.name_input)),
                    )
                    .child(
                        Button::new("macro-save")
                            .debug_selector(|| "macro-save".to_string())
                            .compact()
                            .label(tr!("common.save"))
                            .on_click({
                                let save_view = view.clone();
                                move |_, _, cx| {
                                    save_view.update(cx, MacrosPanel::save);
                                }
                            }),
                    )
                    .child(
                        Button::new("macro-delete")
                            .debug_selector(|| "macro-delete".to_string())
                            .compact()
                            .disabled(!has_selection)
                            .label(tr!("macros.delete"))
                            .on_click({
                                let delete_view = view.clone();
                                move |_, window, cx| {
                                    delete_view.update(cx, |panel, cx| panel.delete(window, cx));
                                }
                            }),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex().gap_1().w_full().children(
                            [
                                (MacroRepeat::NoRepeat, tr!("macros.repeat_none")),
                                (MacroRepeat::WhileHeld, tr!("macros.repeat_hold")),
                                (MacroRepeat::Toggle, tr!("macros.repeat_toggle")),
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(idx, (mode, label))| {
                                let repeat_view = view.clone();
                                Pill::new(("macro-repeat", idx), label)
                                    .debug_selector(move || format!("macro-repeat-{idx}"))
                                    .selected(self.repeat == mode)
                                    .on_click(move |_event, _window, cx| {
                                        repeat_view.update(cx, |panel, cx| {
                                            panel.repeat = mode;
                                            cx.notify();
                                        });
                                    })
                            }),
                        ),
                    )
                    .child(div().text_caption().text_color(pal.text_muted).child(
                        match self.repeat {
                            MacroRepeat::NoRepeat => tr!("macros.repeat_none_hint"),
                            MacroRepeat::WhileHeld => tr!("macros.repeat_hold_hint"),
                            MacroRepeat::Toggle => tr!("macros.repeat_toggle_hint"),
                        },
                    )),
            )
            .child(
                h_flex()
                    .gap_2()
                    .w_full()
                    .child(
                        div().track_focus(&self.record_focus).child(
                            Button::new("macro-record")
                                .debug_selector(|| "macro-record".to_string())
                                .compact()
                                .selected(recording)
                                .label(if recording {
                                    tr!("macros.stop")
                                } else {
                                    tr!("macros.record")
                                })
                                .on_click({
                                    let record_view = view.clone();
                                    move |_, window, cx| {
                                        record_view.update(cx, |panel, cx| {
                                            panel.toggle_recording(window, cx);
                                        });
                                    }
                                }),
                        ),
                    )
                    .child(click_pad(pal, cx)),
            )
            .when(recording, |column| {
                column.child(
                    div()
                        .debug_selector(|| "macro-recording".into())
                        .text_caption()
                        .text_color(pal.text_muted)
                        .child(tr!("macros.recording_hint")),
                )
            })
            .child(
                v_flex()
                    .gap_0p5()
                    .w_full()
                    .when(steps.is_empty(), |column| {
                        column.child(
                            div()
                                .py_2()
                                .text_caption()
                                .text_color(pal.text_muted)
                                .child(tr!("macros.empty_editor")),
                        )
                    })
                    .children(steps.iter().enumerate().map(|(idx, step)| {
                        let selected = editing == Some(idx);
                        let minus = view.clone();
                        let plus = view.clone();
                        let remove = view.clone();
                        let select_view = view.clone();
                        h_flex()
                            .gap_1()
                            .items_center()
                            .w_full()
                            .debug_selector(move || format!("macro-step-{idx}"))
                            .child(
                                div().flex_1().min_w_0().child(
                                    MenuRow::new(("macro-step", idx))
                                        .debug_selector(move || format!("macro-step-row-{idx}"))
                                        .selected(selected)
                                        .child(format!("{}. {}", idx + 1, step_label(step)))
                                        .on_click(move |_, window, cx| {
                                            select_view.update(cx, |panel, cx| {
                                                panel.select_step(idx, window, cx);
                                            });
                                        }),
                                ),
                            )
                            .when(matches!(step, WorkflowStep::Delay { .. }), |row| {
                                row.child(
                                    Button::new(("macro-delay-minus", idx))
                                        .debug_selector(move || format!("macro-delay-minus-{idx}"))
                                        .compact()
                                        .label("−50")
                                        .on_click(move |_, _, cx| {
                                            minus.update(cx, |panel, cx| {
                                                nudge_delay(&mut panel.steps, idx, -50);
                                                cx.notify();
                                            });
                                        }),
                                )
                                .child(
                                    Button::new(("macro-delay-plus", idx))
                                        .debug_selector(move || format!("macro-delay-plus-{idx}"))
                                        .compact()
                                        .label("+50")
                                        .on_click(move |_, _, cx| {
                                            plus.update(cx, |panel, cx| {
                                                nudge_delay(&mut panel.steps, idx, 50);
                                                cx.notify();
                                            });
                                        }),
                                )
                            })
                            .child(
                                Button::new(("macro-step-remove", idx))
                                    .debug_selector(move || format!("macro-step-remove-{idx}"))
                                    .compact()
                                    .ghost()
                                    .label("×")
                                    .on_click(move |_, _, cx| {
                                        remove.update(cx, |panel, cx| panel.remove_step(idx, cx));
                                    }),
                            )
                    })),
            )
            .when_some(editing, |column, idx| {
                column.child(step_editor(idx, &steps, &self.step_input, pal, cx))
            })
            .when_some(notice, |column, notice| {
                column.child(
                    div()
                        .debug_selector(|| "macro-notice".into())
                        .text_caption()
                        .text_color(if notice.is_error() {
                            pal.text_danger
                        } else {
                            pal.text_muted
                        })
                        .child(notice.text()),
                )
            })
    }
}

impl Render for MacrosPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = theme::palette(cx);
        h_flex()
            .w_full()
            .items_start()
            .gap_4()
            .flex_wrap()
            .child(
                compact_panel(pal)
                    .min_w(px(LIST_MIN_W))
                    .max_w(px(300.))
                    .flex_1()
                    .child(self.list(pal, cx)),
            )
            .child(
                compact_panel(pal)
                    .min_w(px(EDITOR_MIN_W))
                    .flex_1()
                    .child(self.editor(pal, cx)),
            )
    }
}

impl RecordsShortcut for MacrosPanel {
    fn shortcut_recorded(
        &mut self,
        recording: Recording,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording.is_none() {
            return;
        }
        match recording {
            Recording::Chord(combo) => {
                append_macro_chord(&mut self.steps, &mut self.last, combo, Instant::now());
            }
            // Escape, or focus leaving the record area, ends the capture but
            // keeps the steps. Escape means the user is done; a click on the
            // pad is not, so it may resume.
            Recording::Cancelled => {
                self.recording = None;
                if self.record_focus.contains_focused(window, cx) {
                    self.record_wanted = false;
                }
            }
            Recording::Unsupported | Recording::ShiftedSymbol => {}
        }
        cx.notify();
    }
}

/// A pad that appends a left, right or middle click step.
fn click_pad(pal: Palette, cx: &mut Context<MacrosPanel>) -> impl IntoElement {
    let left = cx.entity();
    let right = cx.entity();
    let middle = cx.entity();
    div()
        .debug_selector(|| "macro-click-pad".into())
        .flex_1()
        .py_1p5()
        .rounded(pal.card_radius)
        .border_1()
        .border_color(pal.border)
        .text_caption()
        .text_color(pal.text_muted)
        .child(tr!("macros.click_pad"))
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            left.update(cx, |panel, cx| {
                panel.push_click(MouseButton::Left, window, cx);
            });
        })
        .on_mouse_down(gpui::MouseButton::Right, move |_, window, cx| {
            right.update(cx, |panel, cx| {
                panel.push_click(MouseButton::Right, window, cx);
            });
        })
        .on_mouse_down(gpui::MouseButton::Middle, move |_, window, cx| {
            middle.update(cx, |panel, cx| {
                panel.push_click(MouseButton::Middle, window, cx);
            });
        })
}

/// The selected step's payload field and ordering controls.
fn step_editor(
    idx: usize,
    steps: &[WorkflowStep],
    input: &Entity<InputState>,
    pal: Palette,
    cx: &mut Context<MacrosPanel>,
) -> impl IntoElement {
    let editable = !matches!(steps.get(idx), Some(WorkflowStep::MouseClick(_)));
    let up = cx.entity();
    let down = cx.entity();
    let set_view = up.clone();
    let done_view = up.clone();
    v_flex()
        .gap_1()
        .w_full()
        .child(editor_section(
            tr!("macros.step", index => (idx + 1).to_string()),
            pal,
        ))
        .when(editable, |column| {
            column.child(
                h_flex()
                    .gap_2()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .debug_selector(|| "macro-step-value".into())
                            .child(control_input(input)),
                    )
                    .child(
                        Button::new("macro-step-set")
                            .debug_selector(|| "macro-step-set".to_string())
                            .compact()
                            .label(tr!("common.set"))
                            .on_click(move |_, _, cx| {
                                set_view.update(cx, MacrosPanel::commit_step);
                            }),
                    ),
            )
        })
        .child(
            h_flex()
                .gap_1()
                .child(
                    Button::new("macro-step-up")
                        .debug_selector(|| "macro-step-up".to_string())
                        .compact()
                        .ghost()
                        .label(tr!("macros.move_up"))
                        .on_click(move |_, _, cx| {
                            up.update(cx, |panel, cx| panel.move_step(idx, -1, cx));
                        }),
                )
                .child(
                    Button::new("macro-step-down")
                        .debug_selector(|| "macro-step-down".to_string())
                        .compact()
                        .ghost()
                        .label(tr!("macros.move_down"))
                        .on_click(move |_, _, cx| {
                            down.update(cx, |panel, cx| panel.move_step(idx, 1, cx));
                        }),
                )
                .child(
                    control_button("macro-step-close")
                        .compact()
                        .ghost()
                        .label(tr!("common.done"))
                        .on_click(move |_, _, cx| {
                            done_view.update(cx, |panel, cx| {
                                panel.editing_step = None;
                                cx.notify();
                            });
                        }),
                ),
        )
}

/// One step as a list row shows it.
fn step_label(step: &WorkflowStep) -> String {
    match step {
        WorkflowStep::PressKey(combo) => combo.rendered_label(),
        WorkflowStep::Delay { millis } => format!("Wait {millis} ms"),
        WorkflowStep::TypeText(text) => format!("Type \"{text}\""),
        WorkflowStep::RunAppleScript(_) => "Run AppleScript".to_string(),
        WorkflowStep::RunShellCommand(command) => format!("Run {command}"),
        WorkflowStep::MouseClick(button) => button.action().label(),
    }
}

/// "1 step" / "N steps" for a list row.
fn step_count(count: usize) -> String {
    if count == 1 {
        tr!("macros.one_step").to_string()
    } else {
        tr!("macros.step_count", count => count.to_string()).to_string()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, px, size};
    use openlogi_core::config::{Config, MacroRepeat};

    use super::{MacrosPanel, WorkflowStep};
    use crate::services::assets::AssetResolver;
    use crate::services::i18n::LOCALE_LOCK;
    use crate::state::{AppState, Sources};

    fn install_state(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let resolver = AssetResolver::new();
            let (commands, _receiver) = tokio::sync::mpsc::unbounded_channel();
            let state = cx.new(|_| {
                AppState::new(Sources::in_memory(Config::ephemeral(), &resolver, commands))
            });
            AppState::set_global(state, cx);
        });
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    #[gpui::test]
    fn a_macro_is_recorded_saved_listed_and_deleted(cx: &mut TestAppContext) {
        let _locale = LOCALE_LOCK.lock().unwrap();
        rust_i18n::set_locale("en");
        cx.update(gpui_kit::init);
        install_state(cx);
        let (panel, cx) = cx.add_window_view(MacrosPanel::new);
        cx.simulate_resize(size(px(900.), px(800.)));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));

        click(cx, "macro-name-input");
        cx.simulate_input("my macro");
        cx.update(|window, cx| window.draw(cx).clear(cx));

        click(cx, "macro-record");
        assert!(cx.debug_bounds("macro-recording").is_some());
        cx.simulate_keystrokes("a");
        cx.simulate_keystrokes("ctrl-b");
        cx.simulate_keystrokes("escape");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("macro-recording").is_none());
        assert!(cx.debug_bounds("macro-step-0").is_some());
        panel.read_with(cx, |panel, _| {
            assert_eq!(
                panel
                    .steps
                    .iter()
                    .filter(|step| matches!(step, WorkflowStep::PressKey(_)))
                    .count(),
                2
            );
        });

        click(cx, "macro-repeat-1");
        click(cx, "macro-save");
        let saved = cx.update(|_, cx| {
            AppState::try_read(cx)
                .and_then(|state| state.macros().get("my macro").cloned())
                .expect("the macro is saved")
        });
        assert_eq!(saved.repeat, MacroRepeat::WhileHeld);
        assert!(matches!(
            saved.steps.last(),
            Some(WorkflowStep::PressKey(_))
        ));
        assert!(cx.debug_bounds("macro-list-0").is_some());

        click(cx, "macro-list-0");
        panel.read_with(cx, |panel, cx| {
            assert_eq!(panel.selected.as_deref(), Some("my macro"));
            assert_eq!(panel.name_input.read(cx).value(), "my macro");
        });

        click(cx, "macro-delete");
        cx.update(|_, cx| {
            assert!(AppState::try_read(cx).unwrap().macros().is_empty());
        });
        assert!(cx.debug_bounds("macro-list-0").is_none());
    }
}
