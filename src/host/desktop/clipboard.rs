//! Text of the clipboard (`APICA::GetClipboardText`, `APICA::SetClipboardText`).

/// Where the clipboard text is kept.
pub trait Clipboard {
    /// The text of the clipboard, `None` when it holds none.
    fn text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str) -> Result<(), String>;
}

/// A clipboard of the runtime only: the headless system and the tests.
#[derive(Debug, Default)]
pub struct MemoryClipboard {
    text: Option<String>,
}

impl Clipboard for MemoryClipboard {
    fn text(&mut self) -> Option<String> {
        self.text.clone()
    }

    fn set_text(&mut self, text: &str) -> Result<(), String> {
        self.text = Some(text.to_string());
        Ok(())
    }
}

/// The clipboard of the desktop, shared with the other programs.
#[cfg(feature = "gui")]
pub struct SystemClipboard {
    clipboard: arboard::Clipboard,
}

#[cfg(feature = "gui")]
impl SystemClipboard {
    /// `None` when the desktop has no clipboard the system can reach.
    pub fn open() -> Option<Self> {
        arboard::Clipboard::new().ok().map(|clipboard| Self { clipboard })
    }
}

#[cfg(feature = "gui")]
impl Clipboard for SystemClipboard {
    fn text(&mut self) -> Option<String> {
        self.clipboard.get_text().ok()
    }

    fn set_text(&mut self, text: &str) -> Result<(), String> {
        self.clipboard
            .set_text(text)
            .map_err(|e| format!("The clipboard cannot be written: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_clipboard() {
        let mut clipboard = MemoryClipboard::default();
        assert_eq!(clipboard.text(), None);
        clipboard.set_text("été").unwrap();
        assert_eq!(clipboard.text().as_deref(), Some("été"));
    }
}
