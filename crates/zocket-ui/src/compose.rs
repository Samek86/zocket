//! What the composer should do with Enter.
//!
//! Rocket.Chat 0.74.3 reads `sendOnEnter` (`chatMessages.keydown`, falling
//! back to `Accounts_Default_User_Preferences_sendOnEnter`, which is
//! `normal`). `normal` sends on Enter and inserts a newline when Shift, Ctrl,
//! Alt, or Meta is held. `alternative` swaps those. `desktop` follows `normal`
//! when `Meteor.Device.isDesktop()` is true, which it is for this client.
//!
//! The IME owns Enter while a composition is open. Confirming a candidate
//! must not also send the message.

/// Account preference `sendOnEnter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterMode {
    /// Enter sends. A modifier plus Enter inserts a newline. Also the unset value.
    Normal,
    /// Enter inserts a newline. A modifier plus Enter sends.
    Alternative,
    /// `normal` on a desktop, `alternative` everywhere else.
    Desktop,
}

/// Shift, Ctrl, Alt, or the Meta key. 0.74.3 treats any of them as `withModifier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

impl Modifiers {
    fn any(self) -> bool {
        self.shift || self.control || self.alt || self.meta
    }
}

/// What to do when the composer sees the Return key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterAction {
    /// Let the input method confirm the preedit. Do not change the message list.
    ConfirmComposition,
    /// Insert a newline into the composer.
    InsertNewline,
    /// Append the composer text to the message list and clear it.
    Send,
}

/// `ChatMessage.findOne({ rid }, { sort: { ts: -1 } })` over the loaded room.
///
/// Rows are oldest-first. A later row with the same timestamp is the one at
/// the bottom. An empty id is skipped. No row means the `+:` path has nothing
/// to react to.
pub fn newest_message_id<'a, I>(messages: I) -> Option<&'a str>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let mut best_id: Option<&str> = None;
    let mut best_ts = "";
    for (id, ts) in messages {
        if id.is_empty() {
            continue;
        }
        if best_id.is_none() || ts >= best_ts {
            best_ts = ts;
            best_id = Some(id);
        }
    }
    best_id
}

/// `chatMessages.send` when `msg.slice(0, 2) === '+:'`.
///
/// The shortcode is `msg.slice(1).trim()`, and it reacts only when that exact
/// string is a key of `emoji.list`. A reply permalink is already on the front
/// of `msg`, so a reply is sent as text.
pub fn plus_reaction(msg: &str) -> Option<&str> {
    if !msg.starts_with("+:") {
        return None;
    }
    let reaction = msg[1..].trim();
    if crate::emoji::in_emoji_list(reaction) {
        Some(reaction)
    } else {
        None
    }
}

/// What the composer does with one key.
///
/// Ordinary characters and IME input must reach the text field. Returning
/// `accept` from the Slint `key-pressed` handler consumes the key, so a
/// letter never appears. Enter is consumed only to send or to insert the
/// newline 0.74.3 writes itself (`insertNewLine`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerKey {
    /// The field (or the IME) handles the key. Do not send.
    PassThrough,
    /// Send the current text and do not also insert a newline.
    Send,
    /// Enter should insert `\n` at the caret and not send.
    InsertNewline,
}

/// `normal`, `alternative`, and `desktop`. Anything else, including empty, is `normal`.
pub fn enter_mode(raw: &str) -> EnterMode {
    match raw {
        "alternative" => EnterMode::Alternative,
        "desktop" => EnterMode::Desktop,
        _ => EnterMode::Normal,
    }
}

/// `true` when Enter alone sends. `desktop` is active only on a desktop client.
pub fn send_on_enter_active(mode: EnterMode, is_desktop: bool) -> bool {
    match mode {
        EnterMode::Normal => true,
        EnterMode::Alternative => false,
        EnterMode::Desktop => is_desktop,
    }
}

/// `composing` is true while the IME has a preedit. That wins over every mode.
pub fn enter_action(
    mode: EnterMode,
    mods: Modifiers,
    composing: bool,
    is_desktop: bool,
) -> EnterAction {
    if composing {
        return EnterAction::ConfirmComposition;
    }
    let active = send_on_enter_active(mode, is_desktop);
    let sending = (active && !mods.any()) || (!active && mods.any());
    if sending {
        EnterAction::Send
    } else {
        EnterAction::InsertNewline
    }
}

/// `enter` is true for the Return key. Any other key, including keys typed
/// during an IME preedit, is passed through.
pub fn composer_key(
    enter: bool,
    mode: EnterMode,
    mods: Modifiers,
    composing: bool,
    is_desktop: bool,
) -> ComposerKey {
    if !enter {
        return ComposerKey::PassThrough;
    }
    match enter_action(mode, mods, composing, is_desktop) {
        EnterAction::Send => ComposerKey::Send,
        EnterAction::InsertNewline => ComposerKey::InsertNewline,
        EnterAction::ConfirmComposition => ComposerKey::PassThrough,
    }
}

/// Insert `chunk` at the caret.
///
/// `cursor` is a UTF-8 byte offset, the same unit as Slint's
/// `TextInput.cursor-position-byte-offset`. The 0.74.3 message box reads
/// `selectionStart` and inserts `:shortcode:` there
/// (`packages/rocketchat-ui-message/client/messageBox.js`). An offset that
/// lands inside a character moves back to the character boundary so a
/// Japanese caret is not split. The caller must not use this while an IME
/// preedit is open: rewriting `text` would drop the composition.
pub fn insert_at_caret(text: &str, cursor: i32, chunk: &str) -> (String, i32) {
    let at = clamp_boundary(text, cursor);
    let mut out = String::with_capacity(text.len() + chunk.len());
    out.push_str(&text[..at]);
    out.push_str(chunk);
    out.push_str(&text[at..]);
    let caret = i32::try_from(at + chunk.len()).unwrap_or(i32::MAX);
    (out, caret)
}

/// Insert a newline, replacing the selection between anchor and cursor.
/// Windows delivers Return as `\r`, which Slint's TextInput insertion
/// ignores, so multiline fields splice through here. The caller must not
/// use this while an IME preedit is open.
pub fn insert_newline(text: &str, anchor: i32, cursor: i32) -> (String, i32) {
    insert_char(text, anchor, cursor, '\n')
}

/// Insert a tab character, replacing the selection. Slint's TextInput
/// treats Tab as focus navigation, so multiline fields splice it here;
/// Shift+Tab keeps the normal focus move and never reaches this.
pub fn insert_tab(text: &str, anchor: i32, cursor: i32) -> (String, i32) {
    insert_char(text, anchor, cursor, '\t')
}

fn insert_char(text: &str, anchor: i32, cursor: i32, ch: char) -> (String, i32) {
    let a = clamp_boundary(text, anchor);
    let b = clamp_boundary(text, cursor);
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let mut out = String::with_capacity(text.len() + 1);
    out.push_str(&text[..start]);
    out.push(ch);
    out.push_str(&text[end..]);
    let caret = i32::try_from(start + 1).unwrap_or(i32::MAX);
    (out, caret)
}

fn clamp_boundary(text: &str, offset: i32) -> usize {
    if offset <= 0 {
        return 0;
    }
    let offset = offset as usize;
    if offset >= text.len() {
        return text.len();
    }
    if text.is_char_boundary(offset) {
        return offset;
    }
    let mut at = offset;
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// One `markdownButtons` entry from `messageBox.js` `applyMd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MdButton {
    pub id: &'static str,
    pub pattern: &'static str,
    pub command: Option<char>,
}

/// The KaTeX toolbar item is a link, not an insert. `messageBox.html` `data-link`.
pub const KATEX_DOCS: &str = "https://khan.github.io/KaTeX/function-support.html";

/// Buttons whose `condition()` passes for `Markdown_Parser`.
///
/// `RocketChat.Markdown` is always loaded in 0.74.3. `original` (the default)
/// uses `*bold*`, `_italic_`, and `~strike~`. `marked` uses `**bold**` and
/// `~~strike~~`. Italic, code, and the fence stay for every parser except
/// `disabled`. An unknown parser shows those three and neither bold nor strike.
pub fn markdown_buttons(parser: &str) -> Vec<MdButton> {
    let mut buttons = Vec::new();
    if parser == "original" {
        buttons.push(MdButton {
            id: "bold",
            pattern: "*{{text}}*",
            command: Some('b'),
        });
    }
    if parser == "marked" {
        buttons.push(MdButton {
            id: "bold",
            pattern: "**{{text}}**",
            command: Some('b'),
        });
    }
    if parser != "disabled" {
        buttons.push(MdButton {
            id: "italic",
            pattern: "_{{text}}_",
            command: Some('i'),
        });
        if parser == "original" {
            buttons.push(MdButton {
                id: "strike",
                pattern: "~{{text}}~",
                command: None,
            });
        }
        if parser == "marked" {
            buttons.push(MdButton {
                id: "strike",
                pattern: "~~{{text}}~~",
                command: None,
            });
        }
        buttons.push(MdButton {
            id: "code",
            pattern: "`{{text}}`",
            command: None,
        });
        buttons.push(MdButton {
            id: "multi-line",
            pattern: "```\n{{text}}\n``` ",
            command: None,
        });
    }
    buttons
}

pub fn pattern_for_id(parser: &str, id: &str) -> Option<&'static str> {
    markdown_buttons(parser)
        .into_iter()
        .find(|button| button.id == id)
        .map(|button| button.pattern)
}

pub fn pattern_for_command(parser: &str, command: char) -> Option<&'static str> {
    markdown_buttons(parser)
        .into_iter()
        .find(|button| button.command == Some(command))
        .map(|button| button.pattern)
}

/// Mac `keydown` in `messageBox.js`: Ctrl or Command plus `b` / `i`.
///
/// `navigator.platform` must contain `Mac`. Linux and Windows do not bind the
/// shortcut. `event.key` is the letter; a Control+I that arrives as Tab is
/// included because that is ASCII 9 for the I key, not Command+Tab.
pub fn format_shortcut(key: &str, control: bool, meta: bool, is_mac: bool) -> Option<char> {
    if !is_mac || !(control || meta) {
        return None;
    }
    match key {
        "b" | "B" | "\u{2}" => Some('b'),
        "i" | "I" => Some('i'),
        "\t" if meta && !control => Some('i'),
        _ => None,
    }
}

/// Label of the KaTeX toolbar link. Empty hides it.
///
/// `katexSyntax()` prefers `$$KaTeX$$` when dollar syntax is on, otherwise
/// `\[KaTeX\]` when parenthesis syntax is on. Both off, or KaTeX disabled,
/// returns a false label, so the item is not drawn.
pub fn katex_toolbar_label(enabled: bool, dollar: bool, parenthesis: bool) -> &'static str {
    if !enabled {
        return "";
    }
    if dollar {
        "$$KaTeX$$"
    } else if parenthesis {
        "\\[KaTeX\\]"
    } else {
        ""
    }
}

/// Field after `applyMd`: the wrapped or unwrapped text and the selection.
///
/// `anchor` and `focus` are UTF-8 byte offsets. The caret is `focus`. A
/// click wraps the selection (or the caret) and selects the inner text. The
/// same button again removes those markers when they sit against the
/// selection. An offset inside a character moves back to the boundary so a
/// Japanese caret is not split. Not called while an IME preedit is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownEdit {
    pub text: String,
    pub anchor: i32,
    pub focus: i32,
}

pub fn apply_markdown(text: &str, anchor: i32, focus: i32, pattern: &str) -> MarkdownEdit {
    let start = clamp_boundary(text, anchor.min(focus));
    let end = clamp_boundary(text, anchor.max(focus)).max(start);
    let placeholder = "{{text}}";
    let Some(at) = pattern.find(placeholder) else {
        return MarkdownEdit {
            text: text.to_string(),
            anchor: byte_i32(start),
            focus: byte_i32(end),
        };
    };
    let start_pattern = &pattern[..at];
    let end_pattern = &pattern[at + placeholder.len()..];
    let selected = &text[start..end];
    if text[..start].ends_with(start_pattern) && text[end..].starts_with(end_pattern) {
        let cut_from = start - start_pattern.len();
        let cut_to = end + end_pattern.len();
        let mut out = String::with_capacity(text.len() - start_pattern.len() - end_pattern.len());
        out.push_str(&text[..cut_from]);
        out.push_str(selected);
        out.push_str(&text[cut_to..]);
        let anchor = byte_i32(cut_from);
        let focus = byte_i32(cut_from + selected.len());
        return MarkdownEdit {
            text: out,
            anchor,
            focus,
        };
    }
    let mut out = String::with_capacity(text.len() + start_pattern.len() + end_pattern.len());
    out.push_str(&text[..start]);
    out.push_str(start_pattern);
    out.push_str(selected);
    out.push_str(end_pattern);
    out.push_str(&text[end..]);
    MarkdownEdit {
        text: out,
        anchor: byte_i32(start + start_pattern.len()),
        focus: byte_i32(start + start_pattern.len() + selected.len()),
    }
}

fn byte_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::{
        composer_key, enter_action, enter_mode, send_on_enter_active, ComposerKey, EnterAction,
        EnterMode, Modifiers,
    };

    fn mods(shift: bool, control: bool, alt: bool, meta: bool) -> Modifiers {
        Modifiers {
            shift,
            control,
            alt,
            meta,
        }
    }

    fn action(
        mode: EnterMode,
        shift: bool,
        control: bool,
        alt: bool,
        meta: bool,
        composing: bool,
    ) -> EnterAction {
        enter_action(mode, mods(shift, control, alt, meta), composing, true)
    }

    #[test]
    fn preference_values_map_to_the_three_modes() {
        assert_eq!(enter_mode(""), EnterMode::Normal);
        assert_eq!(enter_mode("normal"), EnterMode::Normal);
        assert_eq!(enter_mode("other"), EnterMode::Normal);
        assert_eq!(enter_mode("alternative"), EnterMode::Alternative);
        assert_eq!(enter_mode("desktop"), EnterMode::Desktop);
    }

    #[test]
    fn desktop_mode_sends_on_enter_only_on_a_desktop() {
        assert!(send_on_enter_active(EnterMode::Normal, false));
        assert!(!send_on_enter_active(EnterMode::Alternative, true));
        assert!(send_on_enter_active(EnterMode::Desktop, true));
        assert!(!send_on_enter_active(EnterMode::Desktop, false));
    }

    #[test]
    fn normal_enter_sends_and_any_modifier_inserts_a_newline() {
        assert_eq!(
            action(EnterMode::Normal, false, false, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Normal, true, false, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Normal, false, true, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Normal, false, false, true, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Normal, false, false, false, true, false),
            EnterAction::InsertNewline
        );
    }

    #[test]
    fn alternative_enter_inserts_a_newline_and_a_modifier_sends() {
        assert_eq!(
            action(EnterMode::Alternative, false, false, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Alternative, true, false, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Alternative, false, true, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Alternative, false, false, true, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Alternative, false, false, false, true, false),
            EnterAction::Send
        );
    }

    #[test]
    fn desktop_mode_matches_normal_on_this_client() {
        assert_eq!(
            action(EnterMode::Desktop, false, false, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Desktop, true, false, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            enter_action(EnterMode::Desktop, Modifiers::default(), false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            enter_action(
                EnterMode::Desktop,
                mods(true, false, false, false),
                false,
                false
            ),
            EnterAction::Send
        );
    }

    #[test]
    fn enter_during_composition_only_confirms() {
        assert_eq!(
            action(EnterMode::Normal, false, false, false, false, true),
            EnterAction::ConfirmComposition
        );
        assert_eq!(
            action(EnterMode::Alternative, true, false, false, false, true),
            EnterAction::ConfirmComposition
        );
        assert_eq!(
            action(EnterMode::Desktop, false, true, false, false, true),
            EnterAction::ConfirmComposition
        );
    }

    #[test]
    fn letters_reach_the_field() {
        assert_eq!(
            composer_key(false, EnterMode::Normal, Modifiers::default(), false, true),
            ComposerKey::PassThrough
        );
    }

    #[test]
    fn preedit_keys_reach_the_ime() {
        assert_eq!(
            composer_key(false, EnterMode::Normal, Modifiers::default(), true, true),
            ComposerKey::PassThrough
        );
        assert_eq!(
            composer_key(true, EnterMode::Normal, Modifiers::default(), true, true),
            ComposerKey::PassThrough
        );
        assert_eq!(
            composer_key(
                true,
                EnterMode::Alternative,
                mods(true, false, false, false),
                true,
                true
            ),
            ComposerKey::PassThrough
        );
    }

    #[test]
    fn newline_enter_is_inserted_instead_of_sent() {
        assert_eq!(
            composer_key(
                true,
                EnterMode::Normal,
                mods(true, false, false, false),
                false,
                true
            ),
            ComposerKey::InsertNewline
        );
        assert_eq!(
            composer_key(
                true,
                EnterMode::Alternative,
                Modifiers::default(),
                false,
                true
            ),
            ComposerKey::InsertNewline
        );
    }

    #[test]
    fn plain_enter_sends_in_normal_mode() {
        assert_eq!(
            composer_key(true, EnterMode::Normal, Modifiers::default(), false, true),
            ComposerKey::Send
        );
        assert_eq!(
            composer_key(
                true,
                EnterMode::Alternative,
                mods(false, true, false, false),
                false,
                true
            ),
            ComposerKey::Send
        );
    }

    #[test]
    fn emoji_lands_at_the_caret() {
        let (text, caret) = super::insert_at_caret("hello world", 5, " :tada:");
        assert_eq!(text, "hello :tada: world");
        assert_eq!(caret as usize, "hello :tada:".len());
    }

    #[test]
    #[test]
    fn newline_replaces_selection() {
        let (text, caret) = super::insert_newline("abc\ndef", 1, 4);
        assert_eq!(text, "a\ndef");
        assert_eq!(caret, 2);
        let (text, caret) = super::insert_newline("あいう", 3, 3);
        assert_eq!(text, "あ\nいう");
        assert_eq!(caret, 4);
    }

    fn caret_at_either_end() {
        let (text, caret) = super::insert_at_caret("abc", 0, ":ok:");
        assert_eq!(text, ":ok:abc");
        assert_eq!(caret as usize, ":ok:".len());
        let (text, caret) = super::insert_at_caret("abc", 99, "!");
        assert_eq!(text, "abc!");
        assert_eq!(caret, 4);
    }

    #[test]
    fn japanese_caret_stays_on_a_character_boundary() {
        // あいう is 9 bytes; the caret after あい is byte 6.
        let (text, caret) = super::insert_at_caret("あいう", 6, ":tada:");
        assert_eq!(text, "あい:tada:う");
        assert_eq!(caret, 6 + ":tada:".len() as i32);
        // Byte 1 sits inside あ (E3 81 82). Insert before that character.
        let (text, caret) = super::insert_at_caret("あいう", 1, "X");
        assert_eq!(text, "Xあいう");
        assert_eq!(caret, 1);
        let (text, caret) = super::insert_at_caret("hello", 2, "あ");
        assert_eq!(text, "heあllo");
        assert_eq!(caret, 2 + "あ".len() as i32);
    }

    #[test]
    fn toolbar_patterns_follow_the_parser() {
        let original = super::markdown_buttons("original");
        assert_eq!(
            original
                .iter()
                .map(|button| (button.id, button.pattern, button.command))
                .collect::<Vec<_>>(),
            vec![
                ("bold", "*{{text}}*", Some('b')),
                ("italic", "_{{text}}_", Some('i')),
                ("strike", "~{{text}}~", None),
                ("code", "`{{text}}`", None),
                ("multi-line", "```\n{{text}}\n``` ", None),
            ]
        );
        let marked = super::markdown_buttons("marked");
        assert_eq!(
            super::pattern_for_id("marked", "bold"),
            Some("**{{text}}**")
        );
        assert_eq!(
            super::pattern_for_id("marked", "strike"),
            Some("~~{{text}}~~")
        );
        assert_eq!(
            super::pattern_for_command("marked", 'i'),
            Some("_{{text}}_")
        );
        assert!(marked.iter().any(|button| button.id == "italic"));
        assert!(super::markdown_buttons("disabled").is_empty());
        assert_eq!(super::pattern_for_id("other", "bold"), None);
        assert_eq!(super::pattern_for_id("other", "italic"), Some("_{{text}}_"));
        assert_eq!(
            super::pattern_for_id("original", "strike"),
            Some("~{{text}}~")
        );
    }

    #[test]
    fn bold_wraps_the_selection_and_a_second_click_removes_it() {
        let pattern = super::pattern_for_id("original", "bold").unwrap();
        let wrapped = super::apply_markdown("say hi now", 4, 6, pattern);
        assert_eq!(wrapped.text, "say *hi* now");
        assert_eq!((wrapped.anchor, wrapped.focus), (5, 7));
        let bare = super::apply_markdown(&wrapped.text, wrapped.anchor, wrapped.focus, pattern);
        assert_eq!(bare.text, "say hi now");
        assert_eq!((bare.anchor, bare.focus), (4, 6));
    }

    #[test]
    fn an_empty_selection_puts_the_caret_between_the_markers() {
        let pattern = super::pattern_for_command("original", 'b').unwrap();
        let edit = super::apply_markdown("hello", 5, 5, pattern);
        assert_eq!(edit.text, "hello**");
        assert_eq!((edit.anchor, edit.focus), (6, 6));
        assert_eq!(&edit.text[..edit.focus as usize], "hello*");
        let marked = super::pattern_for_command("marked", 'b').unwrap();
        let edit = super::apply_markdown("", 0, 0, marked);
        assert_eq!(edit.text, "****");
        assert_eq!((edit.anchor, edit.focus), (2, 2));
    }

    #[test]
    fn fence_keeps_the_trailing_space_and_a_backwards_selection_is_ordered() {
        let pattern = super::pattern_for_id("original", "multi-line").unwrap();
        let edit = super::apply_markdown("line", 4, 0, pattern);
        assert_eq!(edit.text, "```\nline\n``` ");
        assert_eq!((edit.anchor, edit.focus), (4, 8));
        let code = super::pattern_for_id("original", "code").unwrap();
        let edit = super::apply_markdown("ab", 0, 2, code);
        assert_eq!(edit.text, "`ab`");
        assert_eq!((edit.anchor, edit.focus), (1, 3));
    }

    #[test]
    fn japanese_selection_is_wrapped_on_character_boundaries() {
        let pattern = super::pattern_for_id("original", "italic").unwrap();
        // あいう is 9 bytes. い is bytes 3..6. Offset 4 sits inside い and clamps back.
        let edit = super::apply_markdown("あいう", 4, 6, pattern);
        assert_eq!(edit.text, "あ_い_う");
        let again = super::apply_markdown("あいう", 3, 6, pattern);
        assert_eq!(again.text, "あ_い_う");
        assert_eq!((again.anchor, again.focus), (4, 7));
        let bare = super::apply_markdown(&again.text, again.focus, again.anchor, pattern);
        assert_eq!(bare.text, "あいう");
        let tail = super::apply_markdown("あいう", 3, 9, pattern);
        assert_eq!(tail.text, "あ_いう_");
    }

    #[test]
    fn mac_shortcuts_are_b_and_i_and_other_platforms_pass_the_key() {
        assert_eq!(super::format_shortcut("b", true, false, true), Some('b'));
        assert_eq!(super::format_shortcut("B", false, true, true), Some('b'));
        assert_eq!(
            super::format_shortcut("\u{2}", true, false, true),
            Some('b')
        );
        assert_eq!(super::format_shortcut("i", true, false, true), Some('i'));
        assert_eq!(super::format_shortcut("I", false, true, true), Some('i'));
        assert_eq!(super::format_shortcut("\t", false, true, true), Some('i'));
        assert_eq!(super::format_shortcut("\t", true, false, true), None);
        assert_eq!(super::format_shortcut("b", false, false, true), None);
        assert_eq!(super::format_shortcut("b", true, false, false), None);
        assert_eq!(super::format_shortcut("i", false, true, false), None);
        assert_eq!(super::format_shortcut("k", true, true, true), None);
    }

    #[test]
    fn plus_shortcode_reacts_only_when_the_emoji_list_has_it() {
        assert_eq!(super::plus_reaction("+:grinning:"), Some(":grinning:"));
        assert_eq!(super::plus_reaction("+:grinning:  "), Some(":grinning:"));
        assert_eq!(super::plus_reaction("+:grinning:\n"), Some(":grinning:"));
        assert_eq!(super::plus_reaction("+:GRINNING:"), None);
        assert_eq!(super::plus_reaction("+:not-a-real-emoji:"), None);
        assert_eq!(super::plus_reaction("+:grinning: more"), None);
        assert_eq!(super::plus_reaction("+:)"), None);
        assert_eq!(super::plus_reaction("+ :grinning:"), None);
        assert_eq!(super::plus_reaction("hello"), None);
        assert_eq!(
            super::plus_reaction("[ ](https://chat.example/channel/general?msg=m1) +:grinning:"),
            None
        );
        assert_eq!(
            super::newest_message_id([
                ("old", "2020-01-01T00:00:00.000Z"),
                ("new", "2020-01-02T00:00:00.000Z"),
            ]),
            Some("new")
        );
        assert_eq!(
            super::newest_message_id([
                ("a", "2020-01-01T00:00:00.000Z"),
                ("b", "2020-01-01T00:00:00.000Z"),
            ]),
            Some("b")
        );
        assert_eq!(
            super::newest_message_id([
                ("", "2020-01-02T00:00:00.000Z"),
                ("keep", "2020-01-01T00:00:00.000Z")
            ]),
            Some("keep")
        );
        assert_eq!(super::newest_message_id(Vec::<(&str, &str)>::new()), None);
    }

    #[test]
    fn katex_label_follows_dollar_then_parenthesis() {
        assert_eq!(super::katex_toolbar_label(true, false, true), "\\[KaTeX\\]");
        assert_eq!(super::katex_toolbar_label(true, true, true), "$$KaTeX$$");
        assert_eq!(super::katex_toolbar_label(true, true, false), "$$KaTeX$$");
        assert_eq!(super::katex_toolbar_label(true, false, false), "");
        assert_eq!(super::katex_toolbar_label(false, true, true), "");
        assert_eq!(
            super::KATEX_DOCS,
            "https://khan.github.io/KaTeX/function-support.html"
        );
    }
}
