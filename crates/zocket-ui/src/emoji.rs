//! Emojione 2.2.7, the set Rocket.Chat 0.74.3 draws.
//!
//! `emoji/atlas.png` is the official sprite scaled to the 22px display size
//! from `emojiPicker.css` (`.emoji` / `.emojione`). Cells are decoded from
//! that atlas the first time they are shown. Artwork is CC BY 4.0
//! (EmojiOne); see `emoji/LICENSE-emojione.txt`. Category icons are the
//! fontello glyphs shipped in the 0.74.3 theme.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use image::RgbaImage;
use serde_json::{json, Value};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

const ATLAS: &[u8] = include_bytes!("../emoji/atlas.png");
const INDEX: &[u8] = include_bytes!("../emoji/index.bin");

pub const TILE: u32 = 22;

struct Name {
    text: String,
    col: u8,
    row: u8,
    flags: u8,
}

struct Catalog {
    names: Vec<Name>,
    by_name: HashMap<String, usize>,
    categories: Vec<(String, Vec<usize>)>,
    unicode: HashMap<String, usize>,
}

fn catalog() -> &'static Catalog {
    use std::sync::OnceLock;
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(load_catalog)
}

fn load_catalog() -> Catalog {
    let mut cursor = Cursor { data: INDEX, i: 4 };
    assert_eq!(&INDEX[..4], b"ZEM1", "emoji index");
    let _tile = cursor.u16();
    let _grid = cursor.u16();
    let name_count = cursor.u32() as usize;
    let mut names = Vec::with_capacity(name_count);
    let mut by_name = HashMap::with_capacity(name_count);
    for _ in 0..name_count {
        let text = cursor.str();
        let col = cursor.u8();
        let row = cursor.u8();
        let flags = cursor.u8();
        by_name.insert(text.clone(), names.len());
        names.push(Name {
            text,
            col,
            row,
            flags,
        });
    }
    let cat_count = cursor.u8() as usize;
    let mut categories = Vec::with_capacity(cat_count);
    for _ in 0..cat_count {
        let id = cursor.str();
        let count = cursor.u16() as usize;
        let mut idxs = Vec::with_capacity(count);
        for _ in 0..count {
            idxs.push(cursor.u16() as usize);
        }
        categories.push((id, idxs));
    }
    let uni_count = cursor.u32() as usize;
    let mut unicode = HashMap::with_capacity(uni_count);
    for _ in 0..uni_count {
        let text = cursor.str();
        let idx = cursor.u16() as usize;
        unicode.insert(text, idx);
    }
    Catalog {
        names,
        by_name,
        categories,
        unicode,
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    i: usize,
}

impl Cursor<'_> {
    fn u8(&mut self) -> u8 {
        let value = self.data[self.i];
        self.i += 1;
        value
    }
    fn u16(&mut self) -> u16 {
        let value = u16::from_le_bytes([self.data[self.i], self.data[self.i + 1]]);
        self.i += 2;
        value
    }
    fn u32(&mut self) -> u32 {
        let value = u32::from_le_bytes(self.data[self.i..self.i + 4].try_into().unwrap());
        self.i += 4;
        value
    }
    fn str(&mut self) -> String {
        let len = self.u8() as usize;
        let text = String::from_utf8_lossy(&self.data[self.i..self.i + len]).into_owned();
        self.i += len;
        text
    }
}

fn atlas() -> &'static RgbaImage {
    use std::sync::OnceLock;
    static PIXELS: OnceLock<RgbaImage> = OnceLock::new();
    PIXELS.get_or_init(|| {
        image::load_from_memory(ATLAS)
            .expect("emoji atlas")
            .to_rgba8()
    })
}

thread_local! {
    static CELLS: RefCell<Vec<Option<Image>>> = const { RefCell::new(Vec::new()) };
}

/// The 22px emojione cell. Cached for the rest of the process; the atlas
/// itself stays the only full-sheet decode.
pub fn cell_image(col: i32, row: i32) -> Image {
    if col < 0 || row < 0 {
        return Image::default();
    }
    let key = (row as usize) * 43 + col as usize;
    CELLS.with(|cells| {
        let mut cells = cells.borrow_mut();
        if key >= cells.len() {
            cells.resize(key + 1, None);
        }
        if let Some(image) = &cells[key] {
            return image.clone();
        }
        let image = crop(col as u32, row as u32);
        cells[key] = Some(image.clone());
        image
    })
}

fn crop(col: u32, row: u32) -> Image {
    let sheet = atlas();
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(TILE, TILE);
    let x0 = col * TILE;
    let y0 = row * TILE;
    let slice = buffer.make_mut_slice();
    for y in 0..TILE {
        for x in 0..TILE {
            let pixel = sheet.get_pixel(x0 + x, y0 + y);
            slice[(y * TILE + x) as usize] = Rgba8Pixel {
                r: pixel[0],
                g: pixel[1],
                b: pixel[2],
                a: pixel[3],
            };
        }
    }
    Image::from_rgba8(buffer)
}

fn normalize(name: &str) -> &str {
    name.trim().trim_matches(':')
}

pub fn glyph(name: &str) -> Option<(u8, u8)> {
    let cat = catalog();
    let idx = *cat.by_name.get(normalize(name))?;
    let name = &cat.names[idx];
    Some((name.col, name.row))
}

fn is_tone_base(name: &str) -> bool {
    catalog()
        .by_name
        .get(name)
        .map(|idx| catalog().names[*idx].flags & 2 != 0)
        .unwrap_or(false)
}

/// Skin tone the way `emojiPicker.js` applies it: `_toneN` on a tone-list
/// base, and never twice.
pub fn resolve(name: &str, tone: u8) -> Option<(String, u8, u8)> {
    let base = normalize(name);
    if base.is_empty() {
        return None;
    }
    let shown = if tone > 0 && is_tone_base(base) && !base.contains("_tone") {
        format!("{base}_tone{tone}")
    } else {
        base.to_string()
    };
    let (col, row) = glyph(&shown).or_else(|| glyph(base))?;
    let shown = if glyph(&shown).is_some() {
        shown
    } else {
        base.to_string()
    };
    Some((shown, col, row))
}

pub struct Cell {
    pub name: String,
    pub col: u8,
    pub row: u8,
}

/// Picker tabs in 0.74.3 order: recent, custom, then emojione.
pub struct Tab {
    pub glyph: char,
    pub i18n: &'static str,
}

pub fn tabs() -> Vec<Tab> {
    catalog()
        .categories
        .iter()
        .map(|(id, _)| Tab {
            glyph: tab_glyph(id),
            i18n: tab_i18n(id),
        })
        .collect()
}

fn tab_glyph(id: &str) -> char {
    match id {
        "recent" => '\u{e968}',
        "rocket" => '\u{e8da}',
        "people" => '\u{e969}',
        "nature" => '\u{e96b}',
        "food" => '\u{e8f8}',
        "activity" => '\u{e96d}',
        "travel" => '\u{e966}',
        "objects" => '\u{e96a}',
        "symbols" => '\u{e967}',
        "flags" => '\u{e96e}',
        _ => '\u{e969}',
    }
}

fn tab_i18n(id: &str) -> &'static str {
    match id {
        "recent" => "Frequently_Used",
        "rocket" => "Custom",
        "people" => "Smileys_and_People",
        "nature" => "Animals_and_Nature",
        "food" => "Food_and_Drink",
        "activity" => "Activity",
        "travel" => "Travel_and_Places",
        "objects" => "Objects",
        "symbols" => "Symbols",
        "flags" => "Flags",
        _ => "Custom",
    }
}

pub fn category_index(id: &str) -> usize {
    catalog()
        .categories
        .iter()
        .position(|(name, _)| name == id)
        .unwrap_or(2)
}

pub fn category_id(index: usize) -> String {
    catalog()
        .categories
        .get(index)
        .map(|(id, _)| id.clone())
        .unwrap_or_else(|| "people".into())
}

pub fn cells_for_category(id: &str, tone: u8, recent: &[String]) -> Vec<Cell> {
    let cat = catalog();
    if id == "recent" {
        return recent
            .iter()
            .filter_map(|name| resolve(name, tone).map(|(name, col, row)| Cell { name, col, row }))
            .collect();
    }
    let Some((_, idxs)) = cat.categories.iter().find(|(name, _)| name == id) else {
        return Vec::new();
    };
    idxs.iter()
        .filter_map(|idx| {
            let base = &cat.names[*idx].text;
            resolve(base, tone).map(|(name, col, row)| Cell { name, col, row })
        })
        .collect()
}

/// Shortcodes that contain `term`, in category order. Tone variants are not
/// separate hits; the active tone is applied to bases, matching the grid.
pub fn cells_for_search(term: &str, tone: u8) -> Vec<Cell> {
    let term = normalize(term).to_ascii_lowercase();
    if term.is_empty() {
        return Vec::new();
    }
    let cat = catalog();
    let mut out = Vec::new();
    for (_, idxs) in &cat.categories {
        for idx in idxs {
            let base = &cat.names[*idx].text;
            if !base.to_ascii_lowercase().contains(&term) {
                continue;
            }
            if let Some((name, col, row)) = resolve(base, tone) {
                out.push(Cell { name, col, row });
            }
        }
    }
    out
}

/// Longest emojione sequence starting at `text`, if one is in the atlas.
pub fn match_unicode(text: &str) -> Option<(usize, u8, u8)> {
    let cat = catalog();
    let mut best: Option<(usize, usize)> = None;
    for (idx, ch) in text.char_indices().take(12) {
        let end = idx + ch.len_utf8();
        if let Some(&name_idx) = cat.unicode.get(&text[..end]) {
            best = Some((end, name_idx));
        }
    }
    let (end, name_idx) = best?;
    let name = &cat.names[name_idx];
    Some((end, name.col, name.row))
}

const RECENT_CAP: usize = 40;

pub fn load_prefs() -> (u8, Vec<String>) {
    let Ok(text) = std::fs::read_to_string(prefs_path()) else {
        return (0, Vec::new());
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return (0, Vec::new());
    };
    let tone = value.get("tone").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
    let recent = value
        .get("recent")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .take(RECENT_CAP)
                .collect()
        })
        .unwrap_or_default();
    (tone.min(5), recent)
}

pub fn remember(tone: u8, recent: &mut Vec<String>, picked: &str) {
    if picked.is_empty() {
        save_prefs(tone, recent);
        return;
    }
    recent.retain(|name| name != picked);
    recent.insert(0, picked.to_string());
    recent.truncate(RECENT_CAP);
    save_prefs(tone, recent);
}

pub fn save_prefs(tone: u8, recent: &[String]) {
    let path = prefs_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, json!({ "tone": tone, "recent": recent }).to_string());
}

fn prefs_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("ZOCKET_CONFIG") {
        return PathBuf::from(dir).join("emoji.json");
    }
    #[cfg(windows)]
    {
        if let Some(dir) = std::env::var_os("APPDATA") {
            return PathBuf::from(dir).join("zocket").join("emoji.json");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".config").join("zocket").join("emoji.json")
}

#[cfg(test)]
mod tests {
    use super::{cells_for_category, cells_for_search, glyph, match_unicode, resolve};

    #[test]
    fn people_start_with_grinning() {
        let cells = cells_for_category("people", 0, &[]);
        assert!(cells.len() > 100);
        assert_eq!(cells[0].name, "grinning");
        let (col, row) = glyph("grinning").unwrap();
        assert_eq!((cells[0].col, cells[0].row), (col, row));
    }

    #[test]
    fn tone_changes_the_cell() {
        let plain = glyph("thumbsup").unwrap();
        let (name, col, row) = resolve("thumbsup", 2).unwrap();
        assert_eq!(name, "thumbsup_tone2");
        assert_ne!((col, row), plain);
        let again = resolve("thumbsup_tone2", 5).unwrap();
        assert_eq!(again.0, "thumbsup_tone2");
    }

    #[test]
    fn search_finds_shortcodes_in_category_order() {
        let cells = cells_for_search("tada", 0);
        assert!(cells.iter().any(|cell| cell.name == "tada"));
    }

    #[test]
    fn unicode_party_popper_is_tada() {
        let (end, col, row) = match_unicode("🎉 done").unwrap();
        assert_eq!(&"🎉 done"[..end], "🎉");
        assert_eq!((col, row), glyph("tada").unwrap());
    }
}
