//! Body face for the 0.74.3 web client and the Electron 2.17.11 shell.
//!
//! Both set the same CSS stack:
//! `-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Oxygen, Ubuntu,
//! Cantarell, 'Helvetica Neue', 'Apple Color Emoji', 'Segoe UI Emoji',
//! 'Segoe UI Symbol', 'Meiryo UI', Arial, sans-serif`.
//!
//! Slint takes one family name and then per-script fallbacks. Latin (and the
//! line box) comes from the first real face in that stack, which is Segoe UI
//! on Windows. Japanese is Meiryo UI, then Meiryo, then Yu Gothic UI, then
//! Noto Sans CJK JP. A CJK face is never the body face: its em box is taller
//! than Segoe UI and would stretch every row. The composer keeps drawing IME
//! preedit in the same `TextInput`; only the face used for kana and kanji changes.

use slint::fontique_012::fontique::{self, FallbackKey, FamilyId, Script};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

static BODY_FAMILY: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);
static COLLECTION: std::sync::Mutex<Option<fontique::Collection>> = std::sync::Mutex::new(None);

thread_local! {
    static MEASURE: RefCell<Option<(parley::FontContext, parley::LayoutContext)>> =
        const { RefCell::new(None) };
    static WIDTHS: RefCell<HashMap<(String, bool, bool, bool), f32>> = RefCell::new(HashMap::new());
}

/// Shaped width of `text` at the 14px message size, measured with the same
/// parley shaping and shared font collection the renderer draws with, so
/// selection geometry matches the glyphs on screen. `None` before
/// [`install`] ran (unit tests without a window fall back to tables).
/// `italic` has to be part of the measure. Segoe UI italic is wider than
/// roman and was clipping; Noto Sans italic M is narrower. The piece box
/// follows the italic face either way.
pub fn shaped_width(text: &str, bold: bool, italic: bool, code: bool) -> Option<f32> {
    let family = BODY_FAMILY
        .read()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| "Segoe UI".to_string());
    let family = &family;
    if text.is_empty() {
        return Some(0.0);
    }
    let key = (text.to_string(), bold, italic, code);
    if let Some(width) = WIDTHS.with(|cell| cell.borrow().get(&key).copied()) {
        return Some(width);
    }
    let width = MEASURE.with(|cell| {
        let mut slot = cell.borrow_mut();
        let (font_cx, layout_cx) = slot.get_or_insert_with(|| {
            (
                parley::FontContext {
                    // The collection install() registered with the renderer;
                    // never slint::shared_collection(), which would drag the
                    // platform into headless tests. Before install (tests),
                    // build the same collection install() would.
                    collection: COLLECTION
                        .lock()
                        .ok()
                        .and_then(|slot| slot.clone())
                        .unwrap_or_else(|| {
                            let mut collection =
                                fontique::Collection::new(fontique::CollectionOptions {
                                    shared: false,
                                    system_fonts: true,
                                });
                            prefer_japanese(&mut collection);
                            collection
                        }),
                    source_cache: Default::default(),
                },
                parley::LayoutContext::new(),
            )
        });
        let mut builder = layout_cx.ranged_builder(font_cx, text, 1.0, false);
        builder.push_default(parley::StyleProperty::FontSize(14.0));
        if code {
            // The code panel sets `font-family: Consolas` (room.slint).
            // Generic monospace here is DejaVu, ~8.4px, which is wider
            // than Consolas (~7.7px) and left a gap between tokens.
            // Monospace is only the fallback when Consolas is absent.
            builder.push_default(parley::StyleProperty::FontFamily(parley::FontFamily::List(
                vec![
                    parley::FontFamilyName::Named("Consolas".into()),
                    parley::FontFamilyName::Generic(parley::GenericFamily::Monospace),
                ]
                .into(),
            )));
        } else {
            // Name the Japanese faces explicitly: relying on collection
            // script fallbacks measured a different face than the renderer
            // drew with on Windows, so Japanese selection rects sat off
            // the glyphs while Latin aligned.
            let mut families = vec![parley::FontFamilyName::Named(family.as_str().into())];
            families.extend(
                JAPANESE
                    .iter()
                    .map(|name| parley::FontFamilyName::Named((*name).into())),
            );
            builder.push_default(parley::StyleProperty::FontFamily(parley::FontFamily::List(
                families.into(),
            )));
        }
        if italic {
            builder.push_default(parley::StyleProperty::FontStyle(parley::FontStyle::Italic));
        }
        if bold {
            builder.push_default(parley::StyleProperty::FontWeight(parley::FontWeight::new(
                700.0,
            )));
        }
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        layout.width()
    });
    WIDTHS.with(|cell| {
        let mut widths = cell.borrow_mut();
        if widths.len() > 8192 {
            widths.clear();
        }
        widths.insert(key, width);
    });
    Some(width)
}
#[cfg(test)]
use slint::fontique_012::fontique::{QueryFamily, QueryStatus};

/// Latin families, in the order the 0.74.3 stack resolves on Linux.
/// `-apple-system` is not in this list: on Linux a fontconfig alias would bind
/// it to Inter and hide Segoe UI. macOS tries it first via [`LATIN_APPLE`].
pub const LATIN_LINUX: &[&str] = &[
    "Segoe UI",
    "Roboto",
    "Oxygen",
    "Ubuntu",
    "Cantarell",
    "Helvetica Neue",
    "Arial",
    "Noto Sans",
    "Liberation Sans",
    "DejaVu Sans",
];

/// Latin families on macOS. `-apple-system` is the CSS name for the system UI face.
pub const LATIN_APPLE: &[&str] = &[
    "-apple-system",
    "BlinkMacSystemFont",
    ".AppleSystemUIFont",
    "Helvetica Neue",
    "Helvetica",
    "Segoe UI",
    "Noto Sans",
    "Arial",
];

/// Latin families on Windows. The CSS stack lands on Segoe UI.
pub const LATIN_WINDOWS: &[&str] = &["Segoe UI", "Arial", "Noto Sans", "Liberation Sans"];

/// Japanese faces. Meiryo UI is the name in the CSS stack (the UI optical size
/// that sits next to Segoe UI). Meiryo is the same design. Yu Gothic UI is the
/// Windows 10 face when Meiryo is not installed. Hiragino is the macOS UI gothic.
/// Noto Sans CJK JP is the free face used on Linux.
pub const JAPANESE: &[&str] = &[
    "Meiryo UI",
    "Meiryo",
    "Yu Gothic UI",
    "Yu Gothic",
    "YuGothic",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Hiragino Kaku Gothic Pro",
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "Source Han Sans JP",
    "Source Han Sans",
    "IPAexGothic",
    "IPAPGothic",
    "TakaoPGothic",
    "VL PGothic",
];

fn latin_candidates() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        LATIN_WINDOWS
    } else if cfg!(target_os = "macos") {
        LATIN_APPLE
    } else {
        LATIN_LINUX
    }
}

/// First installed family in `names`. When `Segoe UI` itself is missing,
/// `segoe_alias` is the fontconfig substitute (Selawik on this machine) and
/// is tried before Roboto and the rest of the stack.
pub fn first_latin(
    names: &[&str],
    mut present: impl FnMut(&str) -> bool,
    segoe_alias: Option<&str>,
) -> Option<String> {
    for name in names {
        if present(name) {
            return Some((*name).to_string());
        }
        if *name == "Segoe UI" {
            if let Some(alias) = segoe_alias {
                if alias != "Segoe UI" && present(alias) {
                    return Some(alias.to_string());
                }
            }
        }
    }
    None
}

/// Installed Japanese families, in [`JAPANESE`] order.
#[cfg(test)]
fn japanese_names(mut present: impl FnMut(&str) -> bool) -> Vec<&'static str> {
    JAPANESE
        .iter()
        .copied()
        .filter(|name| present(name))
        .collect()
}

/// Register the body collection and return the Latin family `Theme.font` should use.
///
/// `ZOCKET_FONT` overrides the Latin family and still installs the Japanese fallbacks.
/// Call this before the first Slint component so the fallbacks are in the collection
/// the window shapes with.
pub fn install() -> String {
    let override_font = std::env::var("ZOCKET_FONT")
        .ok()
        .filter(|font| !font.is_empty());
    let mut collection = fontique::Collection::new(fontique::CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    // Saved user choice (font setting) beats the default stack, but
    // only when that family is still installed; ZOCKET_FONT beats both.
    let saved = load_choice().family;
    let latin = override_font
        .or_else(|| {
            (!saved.is_empty() && collection.family_by_name(&saved).is_some())
                .then(|| saved.clone())
        })
        .unwrap_or_else(|| {
            resolve_latin(&mut collection).unwrap_or_else(|| "Noto Sans".to_string())
        });
    // Math alphabets only. These faces are not added to the Japanese fallback.
    register_katex(&mut collection);
    prefer_japanese(&mut collection);
    // Keep a clone for shaped_width before handing the collection over;
    // reading it back via shared_collection() would initialize the Slint
    // platform, which headless tests must not do.
    if let Ok(mut slot) = COLLECTION.lock() {
        *slot = Some(collection.clone());
    }
    if slint::fontique_012::set_shared_collection(collection).is_err() {
        let mut live = slint::fontique_012::shared_collection();
        register_katex(&mut live);
        prefer_japanese(&mut live);
    }
    if let Ok(mut slot) = BODY_FAMILY.write() {
        *slot = Some(latin.clone());
    }
    latin
}

/// KaTeX 0.9 faces for `\mathcal`, `\mathscr`, `\mathfrak`, `\mathbb`, and
/// `\boldsymbol`. SIL OFL, see `fonts/katex/OFL.txt`. The family names are the
/// names inside the fonts, except bold italic, which is registered under its
/// own name so it does not replace the body face.
fn register_katex(collection: &mut fontique::Collection) {
    register_katex_face(
        collection,
        include_bytes!("../fonts/katex/KaTeX_Caligraphic-Regular.ttf"),
        None,
    );
    register_katex_face(
        collection,
        include_bytes!("../fonts/katex/KaTeX_Caligraphic-Bold.ttf"),
        None,
    );
    register_katex_face(
        collection,
        include_bytes!("../fonts/katex/KaTeX_Script-Regular.ttf"),
        None,
    );
    register_katex_face(
        collection,
        include_bytes!("../fonts/katex/KaTeX_Fraktur-Regular.ttf"),
        None,
    );
    register_katex_face(
        collection,
        include_bytes!("../fonts/katex/KaTeX_Fraktur-Bold.ttf"),
        None,
    );
    register_katex_face(
        collection,
        include_bytes!("../fonts/katex/KaTeX_AMS-Regular.ttf"),
        None,
    );
    register_katex_face(
        collection,
        include_bytes!("../fonts/katex/KaTeX_Main-BoldItalic.ttf"),
        Some("KaTeX_Main-BoldItalic"),
    );
}

fn register_katex_face(collection: &mut fontique::Collection, bytes: &[u8], family: Option<&str>) {
    let blob = fontique::Blob::new(std::sync::Arc::new(bytes.to_vec()));
    let info = family.map(|family_name| fontique::FontInfoOverride {
        family_name: Some(family_name),
        ..fontique::FontInfoOverride::default()
    });
    let _ = collection.register_fonts(blob, info);
}

fn resolve_latin(collection: &mut fontique::Collection) -> Option<String> {
    let alias = segoe_substitute();
    first_latin(
        latin_candidates(),
        |name| collection.family_by_name(name).is_some(),
        alias.as_deref(),
    )
}

fn prefer_japanese(collection: &mut fontique::Collection) {
    let preferred = installed_ids(collection, JAPANESE);
    if preferred.is_empty() {
        return;
    }
    let hira = Script::from_bytes(*b"Hira");
    let kana = Script::from_bytes(*b"Kana");
    let hani = Script::from_bytes(*b"Hani");
    let mut keys = vec![
        FallbackKey::new(hira, None),
        FallbackKey::new(kana, None),
        FallbackKey::new(hani, None),
    ];
    if let Ok(ja) = fontique::Language::parse("ja") {
        // Kanji tagged `ja`. The unlocalized Hani list gets the same faces:
        // the CSS stack does not switch Meiryo UI by `lang`.
        apply_fallback(collection, FallbackKey::new(hani, Some(&ja)), &preferred);
    }
    for key in keys.drain(..) {
        apply_fallback(collection, key, &preferred);
    }
}

fn apply_fallback(collection: &mut fontique::Collection, key: FallbackKey, preferred: &[FamilyId]) {
    let mut ids = preferred.to_vec();
    for id in collection.fallback_families(key) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let _ = collection.set_fallbacks(key, ids.into_iter());
}

fn installed_ids(collection: &mut fontique::Collection, names: &[&str]) -> Vec<FamilyId> {
    let mut ids = Vec::new();
    for name in names {
        if let Some(family) = collection.family_by_name(name) {
            let id = family.id();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

/// User font setting, persisted in `font.json` in the config dir.
/// Empty family = default stack (Segoe UI + Japanese fallbacks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontChoice {
    pub family: String,
    pub size: i32,
}

impl Default for FontChoice {
    fn default() -> Self {
        Self {
            family: String::new(),
            size: 14,
        }
    }
}

pub fn parse_choice(text: &str) -> FontChoice {
    let value: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    FontChoice {
        family: value
            .get("family")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string(),
        size: value
            .get("size")
            .and_then(|v| v.as_i64())
            .unwrap_or(14)
            .clamp(12, 16) as i32,
    }
}

pub fn load_choice() -> FontChoice {
    std::fs::read_to_string(crate::hosts::config_dir().join("font.json"))
        .map(|text| parse_choice(&text))
        .unwrap_or_default()
}

pub fn save_choice(choice: &FontChoice) {
    let dir = crate::hosts::config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        dir.join("font.json"),
        serde_json::json!({"family": choice.family, "size": choice.size}).to_string(),
    );
}

/// Switch the body family at runtime (font setting). Japanese script
/// fallbacks stay registered, so kana/kanji still resolve through
/// Meiryo UI -> Yu Gothic UI -> ... when the chosen face lacks them.
/// Cached shaped widths are dropped so selection geometry follows.
pub fn set_body_family(family: &str) {
    if let Ok(mut slot) = BODY_FAMILY.write() {
        *slot = Some(family.to_string());
    }
    WIDTHS.with(|cell| cell.borrow_mut().clear());
}

/// Every installed family name, sorted, deduplicated. KaTeX faces are
/// internal and hidden from the picker.
pub fn installed_families() -> Vec<String> {
    let mut collection = COLLECTION
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| {
            fontique::Collection::new(fontique::CollectionOptions {
                shared: false,
                system_fonts: true,
            })
        });
    let mut names: Vec<String> = collection
        .family_names()
        .map(|name| name.to_string())
        .filter(|name| !name.starts_with("KaTeX"))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// Case-insensitive substring filter for the picker search box.
pub fn filter_families(names: &[String], query: &str) -> Vec<String> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return names.to_vec();
    }
    names
        .iter()
        .filter(|name| name.to_lowercase().contains(&query))
        .cloned()
        .collect()
}

/// Fontconfig substitute for `Segoe UI` when that family is not installed.
///
/// A match that is just the generic sans (the result for an unknown family)
/// is ignored, so the stack continues at Roboto. Linux only: Windows has
/// Segoe UI, and macOS resolves `-apple-system` by name.
fn segoe_substitute() -> Option<String> {
    if cfg!(not(target_os = "linux")) {
        return None;
    }
    let specific = fc_family("Segoe UI")?;
    let generic = fc_family("sans-serif")?;
    if specific.is_empty() || specific == generic || specific == "Segoe UI" {
        None
    } else {
        Some(specific)
    }
}

fn fc_family(pattern: &str) -> Option<String> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{family}", pattern])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let name = text
        .lines()
        .next()
        .unwrap_or("")
        .split(',')
        .next()
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Family a parley-style query would use for `ch`.
#[cfg(test)]
fn face_for(
    collection: &mut fontique::Collection,
    primary: &str,
    script: &[u8; 4],
    ch: char,
) -> Option<String> {
    let mut cache = fontique::SourceCache::default();
    let mut query = collection.query(&mut cache);
    query.set_families([QueryFamily::Named(primary)]);
    query.set_fallbacks(FallbackKey::new(Script::from_bytes(*script), None));
    let mut chosen = None;
    query.matches_with(|font| {
        let present = font
            .charmap()
            .and_then(|map| map.map(ch))
            .is_some_and(|glyph| glyph != 0);
        if present {
            chosen = Some(font.family.0);
            QueryStatus::Stop
        } else {
            QueryStatus::Continue
        }
    });
    drop(query);
    let id = chosen?;
    collection.family_name(id).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::{first_latin, japanese_names, LATIN_APPLE, LATIN_LINUX, LATIN_WINDOWS};

    fn has<'a>(names: &'a [&'a str]) -> impl FnMut(&str) -> bool + 'a {
        move |name| names.contains(&name)
    }

    #[test]
    fn segoe_wins_on_windows_when_it_is_installed() {
        let present = has(&["Segoe UI", "Arial"]);
        assert_eq!(
            first_latin(LATIN_WINDOWS, present, None).as_deref(),
            Some("Segoe UI")
        );
    }

    #[test]
    fn apple_system_font_wins_on_macos() {
        let present = has(&["-apple-system", "Segoe UI"]);
        assert_eq!(
            first_latin(LATIN_APPLE, present, None).as_deref(),
            Some("-apple-system")
        );
    }

    #[test]
    fn linux_uses_a_segoe_substitute_before_roboto() {
        let present = has(&["Selawik", "Roboto", "Oxygen", "Noto Sans"]);
        assert_eq!(
            first_latin(LATIN_LINUX, present, Some("Selawik")).as_deref(),
            Some("Selawik")
        );
    }

    #[test]
    fn missing_substitute_continues_down_the_stack() {
        let present = has(&["Roboto", "Noto Sans"]);
        assert_eq!(
            first_latin(LATIN_LINUX, present, Some("Selawik")).as_deref(),
            Some("Roboto")
        );
    }

    #[test]
    fn an_unknown_family_does_not_count_as_segoe() {
        let present = has(&["Noto Sans"]);
        assert_eq!(
            first_latin(LATIN_LINUX, present, None).as_deref(),
            Some("Noto Sans")
        );
    }

    #[test]
    fn japanese_order_is_meiryo_then_yu_gothic_then_noto() {
        let present = has(&[
            "Meiryo UI",
            "Meiryo",
            "Yu Gothic UI",
            "Hiragino Sans",
            "Noto Sans CJK JP",
            "Noto Sans",
        ]);
        assert_eq!(
            japanese_names(present),
            vec![
                "Meiryo UI",
                "Meiryo",
                "Yu Gothic UI",
                "Hiragino Sans",
                "Noto Sans CJK JP",
            ]
        );
    }

    #[test]
    fn linux_keeps_noto_cjk_jp_when_the_windows_faces_are_missing() {
        let present = has(&["Noto Sans CJK JP", "Noto Sans"]);
        assert_eq!(japanese_names(present), vec!["Noto Sans CJK JP"]);
    }

    #[test]
    fn shaped_width_matches_rendered_japanese_advances() {
        let full =
            super::shaped_width("新しいサンプルストアです）", false, false, false).expect("shaped");
        let prefix = super::shaped_width("新しい半", false, false, false).expect("shaped");
        let one = super::shaped_width("田", false, false, false).expect("shaped");
        assert!(full > prefix && prefix > one, "{full} {prefix} {one}");
        // One wide glyph at 14px is roughly one em, never the old 12.9px
        // approximation that left selection rects off the glyphs.
        assert!((12.0..=16.0).contains(&one), "wide advance {one}");
        let latin = super::shaped_width("handa", false, false, false).expect("shaped");
        assert!(latin > 20.0 && latin < 60.0, "latin {latin}");
    }

    #[test]
    fn this_machine_splits_latin_and_japanese() {
        let mut collection = slint::fontique_012::fontique::Collection::new(
            slint::fontique_012::fontique::CollectionOptions {
                shared: false,
                system_fonts: true,
            },
        );
        let latin = super::resolve_latin(&mut collection).expect("a Latin face");
        super::prefer_japanese(&mut collection);
        let japanese = japanese_names(|name| collection.family_by_name(name).is_some());
        assert!(
            !latin.contains("CJK") && latin != "Meiryo" && latin != "Meiryo UI",
            "body face must stay a Latin UI font, got {latin}"
        );
        let latin_a = super::face_for(&mut collection, &latin, b"Latn", 'A').expect("Latin A");
        let hira = super::face_for(&mut collection, &latin, b"Hira", 'あ').expect("hiragana");
        let hani = super::face_for(&mut collection, &latin, b"Hani", '漢').expect("kanji");
        assert_eq!(latin_a, latin, "Latin stays on the body face");
        assert_ne!(hira, latin, "hiragana must leave {latin}");
        assert_ne!(hani, latin, "kanji must leave {latin}");
        assert!(
            japanese.contains(&hira.as_str()) || hira.contains("CJK") || hira.contains("Meiryo"),
            "hiragana face {hira} is not in the Japanese list {japanese:?}"
        );
        assert_eq!(hira, hani, "kana and kanji share one Japanese face");
        if collection.family_by_name("Noto Sans CJK JP").is_some()
            && collection.family_by_name("Meiryo UI").is_none()
            && collection.family_by_name("Yu Gothic UI").is_none()
        {
            assert_eq!(hira, "Noto Sans CJK JP");
        }
    }
}

#[cfg(test)]
mod font_choice_tests {
    use super::{filter_families, parse_choice, FontChoice};

    #[test]
    fn choice_parses_and_clamps() {
        assert_eq!(parse_choice("{}"), FontChoice::default());
        assert_eq!(parse_choice("not json"), FontChoice::default());
        let choice = parse_choice(r#"{"family":" Yu Gothic UI ","size":99}"#);
        assert_eq!(choice.family, "Yu Gothic UI");
        assert_eq!(choice.size, 16);
        assert_eq!(parse_choice(r#"{"size":3}"#).size, 12);
    }

    #[test]
    fn filter_is_case_insensitive_substring() {
        let names = vec![
            "Segoe UI".to_string(),
            "Yu Gothic UI".to_string(),
            "Meiryo UI".to_string(),
        ];
        assert_eq!(filter_families(&names, ""), names);
        assert_eq!(filter_families(&names, "gothic"), vec!["Yu Gothic UI"]);
        assert_eq!(filter_families(&names, "UI").len(), 3);
        assert!(filter_families(&names, "zzz").is_empty());
    }
}
