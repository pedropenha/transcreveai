//! Space between two consecutive dictations (F014).
//!
//! The pipeline trims the text it delivers, so a second dictation used to
//! glue onto the first one ("Bom dia.Tudo bem?"). In `smart` mode the
//! insertion opens with a space when the new text continues the previous
//! insertion: same window, recent, and nothing edited in between.
//!
//! The decision is pure ([`Tracker`] receives the clock and the window id).
//! The only thing remembered about the keyboard is one boolean — "something
//! was edited since the last insertion" (FR-014-04); keys are never stored.

use handy_keys::{Key, KeyEvent, Modifiers};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// FR-014-02: how long after an insertion the next one still continues it.
const CONTINUATION_WINDOW: Duration = Duration::from_secs(120);

/// Our own paste chord reaches the keyboard hook a few milliseconds after it
/// was injected. Edits seen this soon after a delivery are that echo.
const INJECTION_ECHO: Duration = Duration::from_millis(150);

/// Punctuation that attaches to the previous word: no space goes before it.
const CLOSING_PUNCTUATION: &[char] = &[
    ',', '.', ';', ':', '!', '?', ')', ']', '}', '…', '%', '”', '’', '»',
];

/// Where the previous insertion ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LastInsertion {
    window_id: usize,
    completed_at: Instant,
}

/// Everything the decision needs. `Default` is "nothing known", which never
/// adds a space.
#[derive(Debug, Default)]
struct Tracker {
    last: Option<LastInsertion>,
    edited_since: bool,
    /// The keyboard/mouse signal is running. Without it an edit could go
    /// unnoticed, so no space is added (FR-014-04).
    signal_alive: bool,
}

impl Tracker {
    /// Whether a click on `window_id` may have moved the caret. The app's own
    /// windows are left out (clicking the Flow Bar to dictate moves nothing),
    /// unless the text went to one of them: the Notes page.
    #[cfg(any(target_os = "windows", test))]
    fn click_moves_caret(&self, window_id: usize, is_own_window: bool) -> bool {
        !is_own_window || self.last.is_some_and(|last| last.window_id == window_id)
    }

    fn record_insertion(
        &mut self,
        window_id: Option<usize>,
        text: &str,
        submitted: bool,
        now: Instant,
    ) {
        let leaves_open_end = !submitted && text.chars().last().is_some_and(|c| !c.is_whitespace());
        self.last = window_id
            .filter(|_| leaves_open_end)
            .map(|window_id| LastInsertion {
                window_id,
                completed_at: now,
            });
        self.edited_since = false;
    }

    fn note_edit(&mut self, now: Instant) {
        let is_echo = self
            .last
            .is_some_and(|last| now.saturating_duration_since(last.completed_at) < INJECTION_ECHO);
        if !is_echo {
            self.edited_since = true;
        }
    }

    /// FR-014-02: whether `text`, about to enter `window_id`, continues the
    /// previous insertion and needs a space before it.
    fn continues(&self, window_id: Option<usize>, text: &str, now: Instant) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        let starts_new_word = text
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && !CLOSING_PUNCTUATION.contains(&c));
        self.signal_alive
            && !self.edited_since
            && starts_new_word
            && window_id == Some(last.window_id)
            && now.saturating_duration_since(last.completed_at) <= CONTINUATION_WINDOW
    }
}

/// Recognizes key presses that edit the text or move the caret.
///
/// Holds the key of the shortcut being pressed: Windows repeats it while it is
/// down, and after `Ctrl` is released first a held `Ctrl+Space` turns into
/// plain spaces that are not the user typing.
#[derive(Debug, Default)]
pub(crate) struct EditKeyFilter {
    shortcut_key: Option<Key>,
}

impl EditKeyFilter {
    /// `is_shortcut`: the event presses one of the app's own shortcuts.
    pub(crate) fn is_edit(&mut self, event: &KeyEvent, is_shortcut: bool) -> bool {
        let Some(key) = event.key else {
            return false;
        };
        if !event.is_key_down {
            if self.shortcut_key == Some(key) {
                self.shortcut_key = None;
            }
            return false;
        }
        if is_shortcut {
            self.shortcut_key = Some(key);
            return false;
        }
        self.shortcut_key != Some(key) && edits_or_navigates(key, event.modifiers)
    }
}

/// Typing plain letters does not count: after "bom dia" + typed text, a space
/// before the next dictation is still right. A typed space does count, so the
/// result never has two.
fn edits_or_navigates(key: Key, modifiers: Modifiers) -> bool {
    // Alt+Tab only switches windows; the caret stays where it was.
    if key == Key::Tab && modifiers.intersects(Modifiers::OPT | Modifiers::CMD) {
        return false;
    }
    // Any other chord may paste, undo, select or jump.
    if modifiers.intersects(Modifiers::CTRL | Modifiers::OPT | Modifiers::CMD) {
        return true;
    }
    matches!(
        key,
        Key::Space
            | Key::Return
            | Key::KeypadEnter
            | Key::Tab
            | Key::Escape
            | Key::Delete
            | Key::ForwardDelete
            | Key::Insert
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::LeftArrow
            | Key::RightArrow
            | Key::UpArrow
            | Key::DownArrow
    )
}

static TRACKER: Mutex<Tracker> = Mutex::new(Tracker {
    last: None,
    edited_since: false,
    signal_alive: false,
});

fn tracker() -> MutexGuard<'static, Tracker> {
    TRACKER.lock().unwrap_or_else(|e| e.into_inner())
}

/// The text to insert in `window_id`: `text`, opened by a space when it
/// continues the previous insertion.
pub(crate) fn with_continuation_space(window_id: Option<usize>, text: &str) -> String {
    if tracker().continues(window_id, text, Instant::now()) {
        format!(" {text}")
    } else {
        text.to_string()
    }
}

/// `text` landed in `window_id`. `submitted`: Enter was sent right after it.
pub(crate) fn record_insertion(window_id: Option<usize>, text: &str, submitted: bool) {
    tracker().record_insertion(window_id, text, submitted, Instant::now());
}

/// Forget the previous insertion: the text was submitted, or a failed delivery
/// left the target in an unknown state.
pub(crate) fn forget_insertion() {
    tracker().last = None;
}

/// The user edited the text or moved the caret.
pub(crate) fn note_edit() {
    tracker().note_edit(Instant::now());
}

/// The shortcut listener started or stopped watching for edits. Clicks are
/// only visible on Windows, so elsewhere the signal never counts as alive.
pub(crate) fn set_signal_alive(alive: bool) {
    let mut tracker = tracker();
    tracker.signal_alive = alive && cfg!(target_os = "windows");
    if !alive {
        tracker.last = None;
    }
}

/// A mouse button that may have moved the caret was pressed since the last
/// call. handy-keys reports left/right clicks only while a modifier is held,
/// so the button state is read directly.
#[cfg(target_os = "windows")]
pub(crate) fn clicked_away() -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetCursorPos, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
    };

    /// High bit: down now. Low bit: pressed since the previous call, which
    /// catches a touchpad tap shorter than the polling interval.
    const DOWN_OR_PRESSED: u16 = 0x8001;

    // Both buttons are always read, so neither keeps a stale low bit.
    // SAFETY: GetAsyncKeyState takes any virtual-key code and has no
    // preconditions.
    let states = [VK_LBUTTON, VK_RBUTTON].map(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16);
    if states.iter().all(|state| state & DOWN_OR_PRESSED == 0) {
        return false;
    }

    let mut point = POINT::default();
    let mut process_id = 0u32;
    let root;
    // SAFETY: `point` and `process_id` are live, writable locals for the whole
    // block; the window functions accept null and stale handles.
    unsafe {
        if GetCursorPos(&mut point).is_err() {
            return true;
        }
        // The webview's child windows belong to another process; the root
        // window is ours.
        root = GetAncestor(WindowFromPoint(point), GA_ROOT);
        GetWindowThreadProcessId(root, Some(&mut process_id));
    }
    let is_own_window = process_id == std::process::id();
    tracker().click_moves_caret(root.0 as usize, is_own_window)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn clicked_away() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDITOR: Option<usize> = Some(1);
    const BROWSER: Option<usize> = Some(2);

    fn after(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    /// A tracker that just delivered `text` to the editor at `now`.
    fn delivered(text: &str, now: Instant) -> Tracker {
        let mut tracker = Tracker {
            signal_alive: true,
            ..Tracker::default()
        };
        tracker.record_insertion(EDITOR, text, false, now);
        tracker
    }

    fn press(key: Key, modifiers: Modifiers) -> KeyEvent {
        KeyEvent {
            modifiers,
            key: Some(key),
            is_key_down: true,
            changed_modifier: None,
        }
    }

    fn release(key: Key) -> KeyEvent {
        KeyEvent {
            is_key_down: false,
            ..press(key, Modifiers::empty())
        }
    }

    /// AC-014-01.
    #[test]
    fn continues_the_previous_dictation() {
        let start = Instant::now();
        let tracker = delivered("Bom dia.", start);
        assert!(tracker.continues(EDITOR, "Tudo bem.", after(start, 5)));
    }

    /// AC-014-04.
    #[test]
    fn first_dictation_has_no_space() {
        let tracker = Tracker {
            signal_alive: true,
            ..Tracker::default()
        };
        assert!(!tracker.continues(EDITOR, "Olá.", Instant::now()));
    }

    /// AC-014-03.
    #[test]
    fn another_window_has_no_space() {
        let start = Instant::now();
        let tracker = delivered("Bom dia.", start);
        assert!(!tracker.continues(BROWSER, "Tudo bem.", after(start, 5)));
        assert!(!tracker.continues(None, "Tudo bem.", after(start, 5)));
    }

    #[test]
    fn window_expires_after_two_minutes() {
        let start = Instant::now();
        let tracker = delivered("Bom dia.", start);
        assert!(tracker.continues(EDITOR, "Tudo bem.", after(start, 120)));
        assert!(!tracker.continues(EDITOR, "Tudo bem.", after(start, 121)));
    }

    #[test]
    fn clicks_in_the_own_windows_count_only_where_the_text_went() {
        let tracker = delivered("Bom dia.", Instant::now());
        assert!(tracker.click_moves_caret(2, false));
        assert!(!tracker.click_moves_caret(2, true));
        assert!(tracker.click_moves_caret(1, true));
        assert!(!Tracker::default().click_moves_caret(1, true));
    }

    /// AC-014-02.
    #[test]
    fn editing_in_between_has_no_space() {
        let start = Instant::now();
        let mut tracker = delivered("Bom dia.", start);
        tracker.note_edit(after(start, 2));
        assert!(!tracker.continues(EDITOR, "Tudo bem.", after(start, 5)));
    }

    #[test]
    fn echo_of_the_own_paste_is_not_an_edit() {
        let start = Instant::now();
        let mut tracker = delivered("Bom dia.", start);
        tracker.note_edit(start + Duration::from_millis(20));
        assert!(tracker.continues(EDITOR, "Tudo bem.", after(start, 5)));
    }

    #[test]
    fn next_insertion_forgets_earlier_edits() {
        let start = Instant::now();
        let mut tracker = delivered("Bom dia.", start);
        tracker.note_edit(after(start, 2));
        tracker.record_insertion(EDITOR, "Tudo bem.", false, after(start, 5));
        assert!(tracker.continues(EDITOR, "Vamos lá.", after(start, 8)));
    }

    /// AC-014-05.
    #[test]
    fn submitted_text_has_no_continuation() {
        let start = Instant::now();
        let mut tracker = delivered("Oi.", start);
        tracker.record_insertion(EDITOR, "Bom dia.", true, after(start, 1));
        assert!(!tracker.continues(EDITOR, "Tudo bem.", after(start, 5)));
    }

    #[test]
    fn text_ending_in_whitespace_needs_no_space() {
        let start = Instant::now();
        for text in ["Bom dia. ", "Bom dia.\n", ""] {
            let tracker = delivered(text, start);
            assert!(!tracker.continues(EDITOR, "Tudo bem.", after(start, 5)));
        }
    }

    #[test]
    fn closing_punctuation_and_line_breaks_attach() {
        let start = Instant::now();
        let tracker = delivered("Bom dia", start);
        for text in [", tudo bem", ". Tudo", ")", "…", "\nTudo", ""] {
            assert!(
                !tracker.continues(EDITOR, text, after(start, 5)),
                "{text:?}"
            );
        }
        assert!(tracker.continues(EDITOR, "(aliás)", after(start, 5)));
        assert!(tracker.continues(EDITOR, "\"cito\"", after(start, 5)));
    }

    /// FR-014-04.
    #[test]
    fn without_the_edit_signal_there_is_no_space() {
        let start = Instant::now();
        let mut tracker = delivered("Bom dia.", start);
        tracker.signal_alive = false;
        assert!(!tracker.continues(EDITOR, "Tudo bem.", after(start, 5)));
    }

    #[test]
    fn navigation_and_editing_keys_are_edits() {
        let mut filter = EditKeyFilter::default();
        for key in [
            Key::Space,
            Key::Return,
            Key::Tab,
            Key::Escape,
            Key::Delete,
            Key::ForwardDelete,
            Key::LeftArrow,
            Key::Home,
        ] {
            assert!(filter.is_edit(&press(key, Modifiers::empty()), false));
        }
        assert!(filter.is_edit(&press(Key::V, Modifiers::CTRL_LEFT), false));
    }

    #[test]
    fn letters_modifiers_releases_and_window_switching_are_not_edits() {
        let mut filter = EditKeyFilter::default();
        assert!(!filter.is_edit(&press(Key::A, Modifiers::SHIFT_LEFT), false));
        assert!(!filter.is_edit(&release(Key::Return), false));
        assert!(!filter.is_edit(&press(Key::Tab, Modifiers::OPT_LEFT), false));
        let modifier_only = KeyEvent {
            key: None,
            ..press(Key::A, Modifiers::CTRL_LEFT)
        };
        assert!(!filter.is_edit(&modifier_only, false));
    }

    #[test]
    fn holding_the_shortcut_is_not_an_edit_even_after_ctrl_is_released() {
        let mut filter = EditKeyFilter::default();
        assert!(!filter.is_edit(&press(Key::Space, Modifiers::CTRL_LEFT), true));
        assert!(!filter.is_edit(&press(Key::Space, Modifiers::empty()), false));
        assert!(!filter.is_edit(&release(Key::Space), false));
        assert!(filter.is_edit(&press(Key::Space, Modifiers::empty()), false));
    }
}
