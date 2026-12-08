//! One-screen model and reasoning effort picker.
//!
//! The picker sits on the bottom-pane view stack, so the composer draft below it is untouched and
//! returns exactly as it was on confirm or cancel.

use codex_protocol::openai_models::ReasoningEffort;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyEventKind;
use crossterm::event::KeyModifiers;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;
use ratatui::widgets::Wrap;

use super::CancellationEvent;
use super::bottom_pane_view::BottomPaneView;
use super::bottom_pane_view::ViewCompletion;
use super::list_selection_view::SelectionAction;
use crate::app_event_sender::AppEventSender;
use crate::render::renderable::Renderable;
use crate::terminal_palette::best_color;

const SELECTED: (u8, u8, u8) = (177, 185, 249);
const SUBTITLE: &str = "Switch models and effort. Applies from your next message.";

pub(crate) struct EffortChoice {
    pub(crate) effort: ReasoningEffort,
    pub(crate) actions: Vec<SelectionAction>,
}

pub(crate) struct ModelRow {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) is_current: bool,
    pub(crate) efforts: Vec<EffortChoice>,
    /// Index into `efforts` restored when the row gains focus.
    pub(crate) effort_index: usize,
    pub(crate) default_effort_index: usize,
}

pub(crate) struct ModelEffortPicker {
    rows: Vec<ModelRow>,
    selected: usize,
    completion: Option<ViewCompletion>,
    app_event_tx: AppEventSender,
}

impl ModelEffortPicker {
    pub(crate) fn new(rows: Vec<ModelRow>, app_event_tx: AppEventSender) -> Self {
        let selected = rows.iter().position(|row| row.is_current).unwrap_or(0);
        Self {
            rows,
            selected,
            completion: None,
            app_event_tx,
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.rows.len() as isize;
        if count > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(count) as usize;
        }
    }

    fn step_effort(&mut self, delta: isize) {
        let Some(row) = self.rows.get_mut(self.selected) else {
            return;
        };
        let last = row.efforts.len().saturating_sub(1) as isize;
        row.effort_index = (row.effort_index as isize + delta).clamp(0, last) as usize;
    }

    fn confirm(&mut self) {
        if let Some(row) = self.rows.get(self.selected)
            && let Some(choice) = row.efforts.get(row.effort_index)
        {
            for action in &choice.actions {
                action(&self.app_event_tx);
            }
        }
        self.completion = Some(ViewCompletion::Accepted);
    }

    fn lines(&self) -> Vec<Line<'static>> {
        let name_width = self
            .rows
            .iter()
            .map(|row| row.name.chars().count() + usize::from(row.is_current) * 2)
            .max()
            .unwrap_or(0);
        let mut lines = vec![
            Line::from("  Select model".bold()),
            Line::from(format!("  {SUBTITLE}").dim()),
            Line::default(),
        ];
        for (index, row) in self.rows.iter().enumerate() {
            let selected = index == self.selected;
            let marker = if selected { "❯" } else { " " };
            let check = if row.is_current { " ✔" } else { "" };
            let label = format!("{}{check}", row.name);
            let label = format!("  {marker} {}.  {label:<name_width$}  ", index + 1);
            let label = if selected {
                Span::from(label).fg(best_color(SELECTED))
            } else {
                Span::from(label)
            };
            lines.push(Line::from(vec![label, row.description.clone().dim()]));
        }
        lines.push(Line::default());
        if let Some(row) = self.rows.get(self.selected)
            && let Some(choice) = row.efforts.get(row.effort_index)
        {
            let suffix = if row.effort_index == row.default_effort_index {
                " (default)"
            } else {
                ""
            };
            lines.push(Line::from(vec![
                "  ".into(),
                effort_glyph(&choice.effort).fg(crate::spinner::accent()),
                format!(" {} effort{suffix} ", effort_label(&choice.effort)).into(),
                "←/→ to adjust".dim(),
            ]));
            lines.push(Line::default());
        }
        lines.push(Line::from("  Enter to confirm · Esc to cancel".dim()));
        lines
    }
}

/// Fill grows with effort so the level reads at a glance.
pub(crate) fn effort_glyph(effort: &ReasoningEffort) -> &'static str {
    match effort {
        ReasoningEffort::None | ReasoningEffort::Minimal | ReasoningEffort::Low => "○",
        ReasoningEffort::Medium => "◐",
        ReasoningEffort::High => "●",
        _ => "◉",
    }
}

fn effort_label(effort: &ReasoningEffort) -> String {
    let label = effort.to_string();
    let mut chars = label.chars();
    chars.next().map_or(label.clone(), |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

impl Renderable for ModelEffortPicker {
    fn render(&self, area: Rect, buf: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let rule = "─".repeat(usize::from(area.width));
        buf.set_string(
            area.x,
            area.y,
            rule,
            ratatui::style::Style::default().fg(crate::spinner::rule_color()),
        );
        Paragraph::new(self.lines())
            .wrap(Wrap { trim: false })
            .render(
                Rect {
                    y: area.y + 1,
                    height: area.height - 1,
                    ..area
                },
                buf,
            );
    }

    fn desired_height(&self, width: u16) -> u16 {
        let wrapped = Paragraph::new(self.lines())
            .wrap(Wrap { trim: false })
            .line_count(width);
        (wrapped as u16).saturating_add(1)
    }
}

impl BottomPaneView for ModelEffortPicker {
    fn handle_key_event(&mut self, key_event: KeyEvent) {
        if key_event.kind == KeyEventKind::Release {
            return;
        }
        let ctrl = key_event.modifiers.contains(KeyModifiers::CONTROL);
        match key_event.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Char('p') if ctrl => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Char('n') if ctrl => self.move_selection(1),
            KeyCode::Left | KeyCode::Char('h') => self.step_effort(-1),
            KeyCode::Right | KeyCode::Char('l') => self.step_effort(1),
            KeyCode::Enter => self.confirm(),
            KeyCode::Esc => self.completion = Some(ViewCompletion::Cancelled),
            KeyCode::Char('p') if key_event.modifiers.contains(KeyModifiers::ALT) => {
                self.completion = Some(ViewCompletion::Cancelled);
            }
            KeyCode::Char(digit) if digit.is_ascii_digit() => {
                let index = digit.to_digit(10).unwrap_or(0) as usize;
                if (1..=self.rows.len()).contains(&index) {
                    self.selected = index - 1;
                }
            }
            _ => {}
        }
    }

    fn is_complete(&self) -> bool {
        self.completion.is_some()
    }

    fn completion(&self) -> Option<ViewCompletion> {
        self.completion
    }

    fn on_ctrl_c(&mut self) -> CancellationEvent {
        self.completion = Some(ViewCompletion::Cancelled);
        CancellationEvent::Handled
    }

    fn prefer_esc_to_handle_key_event(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;

    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    fn row(name: &str, is_current: bool, applied: Arc<AtomicUsize>) -> ModelRow {
        let choice = |effort, value| {
            let applied = Arc::clone(&applied);
            let action: SelectionAction = Box::new(move |_| {
                applied.store(value, Ordering::SeqCst);
            });
            EffortChoice {
                effort,
                actions: vec![action],
            }
        };
        ModelRow {
            name: name.to_string(),
            description: "Fast".to_string(),
            is_current,
            efforts: vec![
                choice(ReasoningEffort::Low, 1),
                choice(ReasoningEffort::Medium, 2),
                choice(ReasoningEffort::High, 3),
            ],
            effort_index: 1,
            default_effort_index: 1,
        }
    }

    fn picker(applied: &Arc<AtomicUsize>) -> ModelEffortPicker {
        let (tx, _rx) = unbounded_channel();
        ModelEffortPicker::new(
            vec![
                row("alpha", false, Arc::clone(applied)),
                row("beta", true, Arc::clone(applied)),
            ],
            AppEventSender::new(tx),
        )
    }

    fn press(picker: &mut ModelEffortPicker, code: KeyCode) {
        picker.handle_key_event(KeyEvent::from(code));
    }

    #[test]
    fn opens_on_current_model_and_confirms_stepped_effort() {
        let applied = Arc::new(AtomicUsize::new(0));
        let mut picker = picker(&applied);
        assert_eq!(picker.selected, 1);
        press(&mut picker, KeyCode::Right);
        press(&mut picker, KeyCode::Right);
        press(&mut picker, KeyCode::Enter);
        assert_eq!(applied.load(Ordering::SeqCst), 3);
        assert_eq!(picker.completion(), Some(ViewCompletion::Accepted));
    }

    #[test]
    fn escape_applies_nothing_and_effort_marks_default() {
        let applied = Arc::new(AtomicUsize::new(0));
        let mut picker = picker(&applied);
        let text = |picker: &ModelEffortPicker| {
            picker
                .lines()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(text(&picker).contains("◐ Medium effort (default) ←/→ to adjust"));
        press(&mut picker, KeyCode::Left);
        assert!(text(&picker).contains("○ Low effort ←/→ to adjust"));
        press(&mut picker, KeyCode::Esc);
        assert_eq!(applied.load(Ordering::SeqCst), 0);
        assert_eq!(picker.completion(), Some(ViewCompletion::Cancelled));
    }
}
