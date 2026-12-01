use crate::ui::theme;
use iced::{
    widget::{button, column, row, text, text_input},
    Alignment, Element, Renderer, Theme,
};
use iced_fonts::lucide;

#[derive(Debug, Clone)]
pub struct KeyValueEntry {
    pub id: usize,
    pub key: String,
    pub value: String,
    pub secret: bool,
}

impl KeyValueEntry {
    fn new(id: usize) -> Self {
        Self {
            id,
            key: String::new(),
            value: String::new(),
            secret: false,
        }
    }

    #[allow(dead_code)]
    fn display_value(&self) -> String {
        if self.secret {
            "••••••••".to_string()
        } else {
            self.value.clone()
        }
    }
}

#[derive(Debug, Clone)]
pub struct KeyValueEditor {
    pub entries: Vec<KeyValueEntry>,
    next_id: usize,
    button_text: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    EntryKeyChanged(usize, String),
    EntryValueChanged(usize, String),
    ToggleSecret(usize),
    AddEntry,
    RemoveEntry(usize),
}

impl Default for KeyValueEditor {
    fn default() -> Self {
        Self::new("Add Entry".to_string())
    }
}

impl KeyValueEditor {
    pub fn new(button_text: String) -> Self {
        Self {
            entries: vec![KeyValueEntry::new(0)],
            next_id: 1,
            button_text,
        }
    }
    /// Replaces every row with `pairs`, keeping ids unique. Used when an AI
    /// response is applied to the active request.
    pub fn set_pairs(&mut self, pairs: impl IntoIterator<Item = (String, String)>) {
        self.replace_entries(pairs.into_iter().map(|(key, value)| {
            let secret = crate::persistence::redact::is_sensitive_header_name(&key);
            (key, value, secret)
        }));

        if self.entries.is_empty() {
            self.entries.push(KeyValueEntry::new(self.next_id));
            self.next_id += 1;
        }
    }

    pub fn replace_entries(&mut self, entries: impl IntoIterator<Item = (String, String, bool)>) {
        self.entries.clear();
        self.next_id = 0;
        for (key, value, secret) in entries {
            self.push_entry(key, value, secret);
        }
    }

    pub fn push_entry(&mut self, key: String, value: String, secret: bool) {
        self.entries.push(KeyValueEntry {
            id: self.next_id,
            key,
            value,
            secret,
        });
        self.next_id += 1;
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::EntryKeyChanged(id, new_key) => {
                if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
                    entry.key = new_key;
                }
            }
            Message::EntryValueChanged(id, new_value) => {
                if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
                    entry.value = new_value;
                }
            }
            Message::ToggleSecret(id) => {
                if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
                    entry.secret = !entry.secret;
                }
            }
            Message::AddEntry => {
                self.entries.push(KeyValueEntry::new(self.next_id));
                self.next_id += 1;
            }
            Message::RemoveEntry(id) => {
                self.entries.retain(|entry| entry.id != id);
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let entries_view = self
            .entries
            .iter()
            .fold(column![].spacing(8), |col, entry| {
                let value_input = text_input("Value", &entry.value)
                    .on_input(move |v| Message::EntryValueChanged(entry.id, v))
                    .secure(entry.secret)
                    .size(13)
                    .padding([7, 8])
                    .style(theme::field);
                let lock_icon: Element<'_, Message, Theme, Renderer> = if entry.secret {
                    lucide::lock().size(13).into()
                } else {
                    lucide::lock_open().size(13).into()
                };
                col.push(
                    row![
                        text_input("Key", &entry.key)
                            .on_input(move |k| Message::EntryKeyChanged(entry.id, k))
                            .size(13)
                            .padding([7, 8])
                            .style(theme::field),
                        value_input,
                        button(lock_icon)
                            .padding(7)
                            .style(theme::selectable_button(entry.secret))
                            .on_press(Message::ToggleSecret(entry.id)),
                        button(lucide::x().size(13))
                            .padding(7)
                            .style(theme::secondary_button)
                            .on_press(Message::RemoveEntry(entry.id))
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
            });

        column![
            entries_view,
            button(
                row![lucide::plus().size(13), text(&self.button_text).size(13)]
                    .spacing(5)
                    .align_y(Alignment::Center)
            )
            .style(theme::secondary_button)
            .on_press(Message::AddEntry)
        ]
        .spacing(10)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_editor_has_one_empty_entry() {
        let editor = KeyValueEditor::default();
        assert_eq!(editor.entries.len(), 1);
        assert!(editor.entries[0].key.is_empty());
        assert!(editor.entries[0].value.is_empty());
    }

    #[test]
    fn add_entry_increases_count() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::AddEntry);
        assert_eq!(editor.entries.len(), 2);
        editor.update(Message::AddEntry);
        assert_eq!(editor.entries.len(), 3);
    }

    #[test]
    fn add_entry_assigns_unique_ids() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::AddEntry);
        editor.update(Message::AddEntry);
        let ids: Vec<usize> = editor.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![0, 1, 2]);
    }

    #[test]
    fn remove_entry_decreases_count() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::AddEntry);
        assert_eq!(editor.entries.len(), 2);
        editor.update(Message::RemoveEntry(0));
        assert_eq!(editor.entries.len(), 1);
    }

    #[test]
    fn remove_entry_by_id() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::AddEntry);
        editor.update(Message::AddEntry);
        editor.update(Message::RemoveEntry(1));
        let ids: Vec<usize> = editor.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![0, 2]);
    }

    #[test]
    fn change_entry_key() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::EntryKeyChanged(0, "Content-Type".to_string()));
        assert_eq!(editor.entries[0].key, "Content-Type");
    }

    #[test]
    fn change_entry_value() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::EntryValueChanged(
            0,
            "application/json".to_string(),
        ));
        assert_eq!(editor.entries[0].value, "application/json");
    }

    #[test]
    fn change_key_on_nonexistent_entry_does_not_panic() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::EntryKeyChanged(999, "key".to_string()));
        // Should not panic, just do nothing
    }

    #[test]
    fn remove_nonexistent_entry_does_not_panic() {
        let mut editor = KeyValueEditor::default();
        editor.update(Message::RemoveEntry(999));
        assert_eq!(editor.entries.len(), 1);
    }

    #[test]
    fn custom_button_text() {
        let editor = KeyValueEditor::new("Add Header".to_string());
        assert_eq!(editor.button_text, "Add Header");
    }

    #[test]
    fn set_pairs_replaces_entries_and_marks_sensitive_headers() {
        let mut editor = KeyValueEditor::default();
        editor.set_pairs([
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Authorization".to_string(), "Bearer abc".to_string()),
        ]);

        assert_eq!(editor.entries.len(), 2);
        assert_eq!(editor.entries[0].key, "Content-Type");
        assert!(!editor.entries[0].secret);
        assert_eq!(editor.entries[1].key, "Authorization");
        assert!(editor.entries[1].secret);
        assert_eq!(editor.entries[0].id, 0);
        assert_eq!(editor.entries[1].id, 1);
    }

    #[test]
    fn set_pairs_with_no_pairs_keeps_one_empty_row() {
        let mut editor = KeyValueEditor::default();
        editor.set_pairs(std::iter::empty());
        assert_eq!(editor.entries.len(), 1);
        assert!(editor.entries[0].key.is_empty());
    }
}
