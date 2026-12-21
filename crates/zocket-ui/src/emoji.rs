//! Emojione 2.2.7, the set Rocket.Chat 0.74.3 draws.
//!
//! `emoji/atlas-*.png` keep the official 65px sprite cells, split into
//! horizontal bands of six rows. Only the two most recently used bands are
//! decoded at a time (~4.4 MB each); the whole sheet decoded is ~29 MB and
//! most of it is never on screen. The web client
//! displays them at 22px (44px for an emoji-only line) by scaling that
//! source. zocket does the same at draw time: one Lanczos3 resample to the
//! physical pixel size, cached per cell and size. Artwork is CC BY 4.0
//! (EmojiOne); see `emoji/LICENSE-emojione.txt`. Category icons are the
//! fontello glyphs shipped in the 0.74.3 theme.

use std::cell::{Cell as StdCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use zocket_protocol::CustomEmoji;

use image::RgbaImage;
use serde_json::{json, Value};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

const ATLAS_BANDS: [&[u8]; 8] = [
    include_bytes!("../emoji/atlas-0.png"),
    include_bytes!("../emoji/atlas-1.png"),
    include_bytes!("../emoji/atlas-2.png"),
    include_bytes!("../emoji/atlas-3.png"),
    include_bytes!("../emoji/atlas-4.png"),
    include_bytes!("../emoji/atlas-5.png"),
    include_bytes!("../emoji/atlas-6.png"),
    include_bytes!("../emoji/atlas-7.png"),
];
/// Cell rows per atlas band.
const BAND_ROWS: u32 = 6;
/// Decoded bands kept resident; older ones are dropped and re-decoded.
const BANDS_KEPT: usize = 2;
const INDEX: &[u8] = include_bytes!("../emoji/index.bin");

/// Logical size of `.emoji` in emojiPicker.css.
pub const DISPLAY_PX: u32 = 22;
/// Logical size of `.emoji.big` (an emoji-only message).
pub const JUMBO_PX: u32 = 44;

/// Source cell edge stored in the atlas index (`u16 tile`).
/// Zero when the index is too short to hold the header field.
pub fn source_tile() -> u32 {
    let Some(bytes) = INDEX.get(4..6) else {
        return 0;
    };
    u16::from_le_bytes([bytes[0], bytes[1]]) as u32
}

/// Physical pixels for a logical size at the window scale. Scale 1 keeps 22 and 44.
pub fn physical_px(logical: u32, scale: f32) -> u32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    ((logical as f32) * scale).round().max(1.0) as u32
}

/// Lanczos3 resample. Callers pass the exact size the image will be drawn at
/// so neither renderer has to scale it again.
pub fn scale_rgba(src: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let width = width.max(1);
    let height = height.max(1);
    if src.width() == width && src.height() == height {
        return src.clone();
    }
    image::imageops::resize(src, width, height, image::imageops::FilterType::Lanczos3)
}

struct Name {
    text: String,
    col: u8,
    row: u8,
    flags: u8,
}

#[derive(Default)]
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
    parse_catalog(INDEX).unwrap_or_default()
}

/// Read a `ZEM1` index. A short, garbage, or inconsistent buffer is `None`
/// so a corrupt count cannot allocate from the claimed size or panic.
fn parse_catalog(data: &[u8]) -> Option<Catalog> {
    if data.len() < 4 || &data[..4] != b"ZEM1" {
        return None;
    }
    let mut cursor = Cursor { data, i: 4 };
    let _tile = cursor.u16()?;
    let _grid = cursor.u16()?;
    let name_count = cursor.u32()? as usize;
    // Each name is at least a length byte plus col/row/flags.
    if name_count > cursor.remaining() / 4 + 1 {
        return None;
    }
    let mut names = Vec::with_capacity(name_count);
    let mut by_name = HashMap::with_capacity(name_count);
    for _ in 0..name_count {
        let text = cursor.str()?;
        let col = cursor.u8()?;
        let row = cursor.u8()?;
        let flags = cursor.u8()?;
        by_name.insert(text.clone(), names.len());
        names.push(Name {
            text,
            col,
            row,
            flags,
        });
    }
    let cat_count = cursor.u8()? as usize;
    if cat_count > cursor.remaining() / 3 + 1 {
        return None;
    }
    let mut categories = Vec::with_capacity(cat_count);
    for _ in 0..cat_count {
        let id = cursor.str()?;
        let count = cursor.u16()? as usize;
        if count > cursor.remaining() / 2 + 1 {
            return None;
        }
        let mut idxs = Vec::with_capacity(count);
        for _ in 0..count {
            let idx = cursor.u16()? as usize;
            if idx < names.len() {
                idxs.push(idx);
            }
        }
        categories.push((id, idxs));
    }
    let uni_count = cursor.u32()? as usize;
    if uni_count > cursor.remaining() / 4 + 1 {
        return None;
    }
    let mut unicode = HashMap::with_capacity(uni_count);
    for _ in 0..uni_count {
        let text = cursor.str()?;
        let idx = cursor.u16()? as usize;
        if idx < names.len() {
            unicode.insert(text, idx);
        }
    }
    Some(Catalog {
        names,
        by_name,
        categories,
        unicode,
    })
}

struct Cursor<'a> {
    data: &'a [u8],
    i: usize,
}

impl Cursor<'_> {
    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.i)
    }
    fn u8(&mut self) -> Option<u8> {
        if self.remaining() < 1 {
            return None;
        }
        let value = self.data[self.i];
        self.i += 1;
        Some(value)
    }
    fn u16(&mut self) -> Option<u16> {
        if self.remaining() < 2 {
            return None;
        }
        let value = u16::from_le_bytes([self.data[self.i], self.data[self.i + 1]]);
        self.i += 2;
        Some(value)
    }
    fn u32(&mut self) -> Option<u32> {
        if self.remaining() < 4 {
            return None;
        }
        let value = u32::from_le_bytes([
            self.data[self.i],
            self.data[self.i + 1],
            self.data[self.i + 2],
            self.data[self.i + 3],
        ]);
        self.i += 4;
        Some(value)
    }
    fn str(&mut self) -> Option<String> {
        let len = self.u8()? as usize;
        if self.remaining() < len {
            return None;
        }
        let text = String::from_utf8_lossy(&self.data[self.i..self.i + len]).into_owned();
        self.i += len;
        Some(text)
    }
}

thread_local! {
    /// Decoded atlas bands, most recently used first.
    static BANDS: RefCell<Vec<(usize, RgbaImage)>> = const { RefCell::new(Vec::new()) };
}

/// Run `f` with the decoded band holding cell row `row`, decoding it first
/// if needed and dropping the least recently used band past `BANDS_KEPT`.
fn with_band<T>(row: u32, f: impl FnOnce(&RgbaImage, u32) -> T) -> Option<T> {
    let band = (row / BAND_ROWS) as usize;
    let bytes = ATLAS_BANDS.get(band)?;
    BANDS.with(|bands| {
        let mut bands = bands.borrow_mut();
        let at = match bands.iter().position(|(id, _)| *id == band) {
            Some(at) => at,
            None => {
                // A band that does not decode is skipped. The caller gets no
                // cell instead of aborting the process.
                let Ok(sheet) = image::load_from_memory(bytes) else {
                    return None;
                };
                bands.push((band, sheet.to_rgba8()));
                bands.len() - 1
            }
        };
        let entry = bands.remove(at);
        let result = f(&entry.1, row % BAND_ROWS);
        bands.insert(0, entry);
        bands.truncate(BANDS_KEPT);
        Some(result)
    })
}

thread_local! {
    static CELLS: RefCell<HashMap<(u8, u8, u32), Image>> = RefCell::new(HashMap::new());
}

/// One Lanczos3 scale from the 65px source to `logical` × `scale` pixels.
/// `logical` is 22, 44 (jumbo), or 16 (a reaction).
pub fn cell_image_at(col: i32, row: i32, logical: u32, scale: f32) -> Image {
    if col < 0 || row < 0 || col > u8::MAX as i32 || row > u8::MAX as i32 {
        return Image::default();
    }
    let px = physical_px(logical, scale);
    let key = (col as u8, row as u8, px);
    CELLS.with(|cells| {
        let mut cells = cells.borrow_mut();
        if let Some(image) = cells.get(&key) {
            return image.clone();
        }
        let Some(image) = scaled_cell(col as u32, row as u32, px) else {
            return Image::default();
        };
        // Bound the cache: a long session scrolling the picker would otherwise
        // keep every cell at every size. Clearing is cheap; cells re-scale
        // from the atlas on demand.
        if cells.len() >= 1024 {
            cells.clear();
        }
        cells.insert(key, image.clone());
        image
    })
}

fn crop_source(col: u32, row: u32) -> Option<RgbaImage> {
    let tile = source_tile();
    if tile == 0 {
        return None;
    }
    with_band(row, |sheet, local_row| {
        let x0 = col.checked_mul(tile)?;
        let y0 = local_row.checked_mul(tile)?;
        if x0 + tile > sheet.width() || y0 + tile > sheet.height() {
            return None;
        }
        Some(image::imageops::crop_imm(sheet, x0, y0, tile, tile).to_image())
    })?
}

fn scaled_cell(col: u32, row: u32, px: u32) -> Option<Image> {
    let cell = crop_source(col, row)?;
    Some(image_from_rgba(&scale_rgba(&cell, px, px)))
}

fn image_from_rgba(image: &RgbaImage) -> Image {
    let (width, height) = image.dimensions();
    Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        image.as_raw(),
        width,
        height,
    ))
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
    /// True when the cell is a server custom emoji, not an atlas glyph.
    pub custom: bool,
}

/// A `:shortcode:` that the message list should draw as an image.
#[derive(Debug)]
pub enum Shortcode {
    Standard {
        col: u8,
        row: u8,
    },
    /// `name` is the canonical custom emoji (an alias resolves to it).
    Custom {
        name: String,
    },
}

/// Standard glyph, or a custom emoji from `listEmojiCustom`. Custom wins when
/// a server emoji reuses a standard shortcode, which is how the 0.74.3
/// `emojiCustom` package treats its own list.
pub fn shortcode(name: &str) -> Option<Shortcode> {
    let name = normalize(name);
    if name.is_empty() || name.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(canonical) = custom_canonical(name) {
        return Some(Shortcode::Custom { name: canonical });
    }
    glyph(name).map(|(col, row)| Shortcode::Standard { col, row })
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
    if id == "rocket" {
        return custom_cells();
    }
    let cat = catalog();
    if id == "recent" {
        return recent
            .iter()
            .filter_map(|name| cell_for(name, tone))
            .collect();
    }
    let Some((_, idxs)) = cat.categories.iter().find(|(name, _)| name == id) else {
        return Vec::new();
    };
    idxs.iter()
        .filter_map(|idx| {
            let base = &cat.names[*idx].text;
            if custom_canonical(base).is_some() {
                return None;
            }
            resolve(base, tone).map(|(name, col, row)| Cell {
                name,
                col,
                row,
                custom: false,
            })
        })
        .collect()
}

fn cell_for(name: &str, tone: u8) -> Option<Cell> {
    if let Some(Shortcode::Custom { name }) = shortcode(name) {
        return Some(Cell {
            name,
            col: 0,
            row: 0,
            custom: true,
        });
    }
    resolve(name, tone).map(|(name, col, row)| Cell {
        name,
        col,
        row,
        custom: false,
    })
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
    let mut saw_rocket = false;
    for (id, idxs) in &cat.categories {
        if id == "rocket" {
            saw_rocket = true;
            out.extend(custom_search(&term));
            continue;
        }
        for idx in idxs {
            let base = &cat.names[*idx].text;
            if custom_canonical(base).is_some() {
                continue;
            }
            if !base.to_ascii_lowercase().contains(&term) {
                continue;
            }
            if let Some((name, col, row)) = resolve(base, tone) {
                out.push(Cell {
                    name,
                    col,
                    row,
                    custom: false,
                });
            }
        }
    }
    if !saw_rocket {
        out.extend(custom_search(&term));
    }
    out
}

/// One row of the composer `:` popup (`messagePopupEmoji`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupEmoji {
    /// `:shortcode:`, the value the popup inserts.
    pub id: String,
    /// Canonical name used to draw the glyph. An alias keeps its own `id`.
    pub name: String,
    pub custom: bool,
    pub col: u8,
    pub row: u8,
}

/// `getEmojis` in `messagePopupConfig.js`.
///
/// The popup stays closed until the filter is two characters. `useEmojis`
/// off, and an emojione ascii shortcut such as `:-)`, yield nothing. Tone
/// variants stay hidden unless the filter is the tone suffix. Recent
/// shortcodes come first. At most ten rows.
pub fn popup_emoji(filter: &str, enabled: bool, recent: &[String]) -> Vec<PopupEmoji> {
    if !enabled || filter.chars().count() < 2 {
        return Vec::new();
    }
    let key = format!(":{filter}");
    if ascii_colon(&key) {
        return Vec::new();
    }
    let needle = filter.to_lowercase();
    let mut hits = Vec::new();
    let cat = catalog();
    for name in &cat.names {
        if custom_canonical(&name.text).is_some() {
            continue;
        }
        let id = format!(":{}:", name.text);
        if !id.to_lowercase().contains(&needle) {
            continue;
        }
        if !tone_allowed(&id, &key) {
            continue;
        }
        hits.push(PopupEmoji {
            id,
            name: name.text.clone(),
            custom: false,
            col: name.col,
            row: name.row,
        });
    }
    for (label, canonical) in custom_labels() {
        let id = format!(":{label}:");
        if !id.to_lowercase().contains(&needle) {
            continue;
        }
        if !tone_allowed(&id, &key) {
            continue;
        }
        if hits.iter().any(|hit| hit.id == id) {
            continue;
        }
        hits.push(PopupEmoji {
            id,
            name: canonical,
            custom: true,
            col: 0,
            row: 0,
        });
    }
    hits.sort_by(|left, right| {
        recent_rank(&left.name, recent).cmp(&recent_rank(&right.name, recent))
    });
    hits.truncate(10);
    hits
}

fn recent_rank(name: &str, recent: &[String]) -> usize {
    recent
        .iter()
        .position(|item| item == name)
        .unwrap_or(usize::MAX)
}

fn custom_labels() -> Vec<(String, String)> {
    CUSTOM.with(|slot| {
        let slot = slot.borrow();
        let mut out = Vec::new();
        for emoji in &slot.entries {
            out.push((emoji.name.clone(), emoji.name.clone()));
            for alias in &emoji.aliases {
                out.push((alias.clone(), emoji.name.clone()));
            }
        }
        out
    })
}

/// Skin-tone rule from `getEmojis`: show `*_toneN` only while the filter is
/// that suffix (`exactFinalTone` / `seeColor` / `colorBlind`).
fn tone_allowed(id: &str, key: &str) -> bool {
    exact_final_tone(js_suffix(id, key)) || see_color(key) || !color_blind(id)
}

fn js_suffix<'a>(id: &'a str, key: &str) -> &'a str {
    let count = key.chars().count();
    for (seen, (index, _)) in id.char_indices().enumerate() {
        if seen == count {
            return &id[index..];
        }
    }
    ""
}

fn exact_final_tone(suffix: &str) -> bool {
    let Some(rest) = suffix.strip_prefix("tone") else {
        return false;
    };
    let mut chars = rest.chars();
    let Some(digit) = chars.next() else {
        return false;
    };
    matches!(digit, '1'..='5') && chars.all(|ch| ch == ':')
}

fn color_blind(id: &str) -> bool {
    let bytes = id.as_bytes();
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == b':' {
        end -= 1;
    }
    if end == 0 || !matches!(bytes[end - 1], b'1'..=b'5') {
        return false;
    }
    end -= 1;
    end >= 4 && &bytes[end - 4..end] == b"tone"
}

fn see_color(key: &str) -> bool {
    let tails = [
        "_tone1:", "_tone2:", "_tone3:", "_tone4:", "_tone5:", "_tone1", "_tone2", "_tone3",
        "_tone4", "_tone5", "_tone", "_ton", "_to", "_t",
    ];
    tails.iter().any(|tail| key.ends_with(tail))
}

/// `emojione` 2.2.7 `asciiList` keys that start with `:`. `getEmojis` returns
/// nothing when `:${filter}` is one of these, so `:-)` stays an ascii face.
fn ascii_colon(key: &str) -> bool {
    ASCII_COLON.binary_search(&key).is_ok()
}

/// emojione 2.2.6 `asciiList`, the build Rocket.Chat 0.74.3 loads
/// (`emojione:emojione@2.2.6`). Values are the unicode scalar `toImage` draws
/// when `emojione.ascii` is on.
const ASCII_FACES: &[(&str, u32)] = &[
    ("<3", 0x2764),
    ("</3", 0x1f494),
    (":')", 0x1f602),
    (":'-)", 0x1f602),
    (":D", 0x1f603),
    (":-D", 0x1f603),
    ("=D", 0x1f603),
    (":)", 0x1f642),
    (":-)", 0x1f642),
    ("=]", 0x1f642),
    ("=)", 0x1f642),
    (":]", 0x1f642),
    ("':)", 0x1f605),
    ("':-)", 0x1f605),
    ("'=)", 0x1f605),
    ("':D", 0x1f605),
    ("':-D", 0x1f605),
    ("'=D", 0x1f605),
    (">:)", 0x1f606),
    (">;)", 0x1f606),
    (">:-)", 0x1f606),
    (">=)", 0x1f606),
    (";)", 0x1f609),
    (";-)", 0x1f609),
    ("*-)", 0x1f609),
    ("*)", 0x1f609),
    (";-]", 0x1f609),
    (";]", 0x1f609),
    (";D", 0x1f609),
    (";^)", 0x1f609),
    ("':(", 0x1f613),
    ("':-(", 0x1f613),
    ("'=(", 0x1f613),
    (":*", 0x1f618),
    (":-*", 0x1f618),
    ("=*", 0x1f618),
    (":^*", 0x1f618),
    (">:P", 0x1f61c),
    ("X-P", 0x1f61c),
    ("x-p", 0x1f61c),
    (">:[", 0x1f61e),
    (":-(", 0x1f61e),
    (":(", 0x1f61e),
    (":-[", 0x1f61e),
    (":[", 0x1f61e),
    ("=(", 0x1f61e),
    (">:(", 0x1f620),
    (">:-(", 0x1f620),
    (":@", 0x1f620),
    (":'(", 0x1f622),
    (":'-(", 0x1f622),
    (";(", 0x1f622),
    (";-(", 0x1f622),
    (">.<", 0x1f623),
    ("D:", 0x1f628),
    (":$", 0x1f633),
    ("=$", 0x1f633),
    ("#-)", 0x1f635),
    ("#)", 0x1f635),
    ("%-)", 0x1f635),
    ("%)", 0x1f635),
    ("X)", 0x1f635),
    ("X-)", 0x1f635),
    ("*\\0/*", 0x1f646),
    ("\\0/", 0x1f646),
    ("*\\O/*", 0x1f646),
    ("\\O/", 0x1f646),
    ("O:-)", 0x1f607),
    ("0:-3", 0x1f607),
    ("0:3", 0x1f607),
    ("0:-)", 0x1f607),
    ("0:)", 0x1f607),
    ("0;^)", 0x1f607),
    ("O:)", 0x1f607),
    ("O;-)", 0x1f607),
    ("O=)", 0x1f607),
    ("0;-)", 0x1f607),
    ("O:-3", 0x1f607),
    ("O:3", 0x1f607),
    ("B-)", 0x1f60e),
    ("B)", 0x1f60e),
    ("8)", 0x1f60e),
    ("8-)", 0x1f60e),
    ("B-D", 0x1f60e),
    ("8-D", 0x1f60e),
    ("-_-", 0x1f611),
    ("-__-", 0x1f611),
    ("-___-", 0x1f611),
    (">:\\", 0x1f615),
    (">:/", 0x1f615),
    (":-/", 0x1f615),
    (":-.", 0x1f615),
    (":/", 0x1f615),
    (":\\", 0x1f615),
    ("=/", 0x1f615),
    ("=\\", 0x1f615),
    (":L", 0x1f615),
    ("=L", 0x1f615),
    (":P", 0x1f61b),
    (":-P", 0x1f61b),
    ("=P", 0x1f61b),
    (":-p", 0x1f61b),
    (":p", 0x1f61b),
    ("=p", 0x1f61b),
    (":-Þ", 0x1f61b),
    (":Þ", 0x1f61b),
    (":þ", 0x1f61b),
    (":-þ", 0x1f61b),
    (":-b", 0x1f61b),
    (":b", 0x1f61b),
    ("d:", 0x1f61b),
    (":-O", 0x1f62e),
    (":O", 0x1f62e),
    (":-o", 0x1f62e),
    (":o", 0x1f62e),
    ("O_O", 0x1f62e),
    (">:O", 0x1f62e),
    (":-X", 0x1f636),
    (":X", 0x1f636),
    (":-#", 0x1f636),
    (":#", 0x1f636),
    ("=X", 0x1f636),
    ("=x", 0x1f636),
    (":x", 0x1f636),
    (":-x", 0x1f636),
    ("=#", 0x1f636),
];

const ASCII_COLON: &[&str] = &[
    ":#", ":$", ":'(", ":')", ":'-(", ":'-)", ":(", ":)", ":*", ":-#", ":-(", ":-)", ":-*", ":-.",
    ":-/", ":-D", ":-O", ":-P", ":-X", ":-[", ":-b", ":-o", ":-p", ":-x", ":-Þ", ":-þ", ":/", ":@",
    ":D", ":L", ":O", ":P", ":X", ":[", ":\\", ":]", ":^*", ":b", ":o", ":p", ":x", ":Þ", ":þ",
];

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

fn ascii_tokens() -> &'static [(&'static str, char)] {
    use std::sync::OnceLock;
    static TOKENS: OnceLock<Vec<(&'static str, char)>> = OnceLock::new();
    TOKENS.get_or_init(|| {
        let mut tokens: Vec<_> = ASCII_FACES
            .iter()
            .filter_map(|(text, point)| char::from_u32(*point).map(|ch| (*text, ch)))
            .collect();
        tokens.sort_by_key(|(text, _)| std::cmp::Reverse(text.len()));
        tokens
    })
}

/// `emojione.toImage` when `ascii` is on. A face is replaced only when it is
/// at the start or after whitespace, and the next character is whitespace,
/// the end, or one of `! , . ?`. The same rule as `regAscii` in emojione 2.2.6.
/// `convertAsciiEmoji` defaults to true; callers pass `text` through unchanged
/// when the preference is false.
pub fn convert_ascii(text: &str) -> String {
    let tokens = ascii_tokens();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        let boundary = index == 0
            || text[..index]
                .chars()
                .next_back()
                .is_some_and(|ch| ch.is_whitespace());
        if boundary {
            if let Some((len, face)) = tokens.iter().find_map(|(token, face)| {
                let rest = text.get(index..)?;
                if !rest.starts_with(token) {
                    return None;
                }
                let after = index + token.len();
                let ok = match text[after..].chars().next() {
                    None => true,
                    Some(ch) if ch.is_whitespace() || matches!(ch, '!' | ',' | '.' | '?') => true,
                    Some(_) => false,
                };
                ok.then_some((token.len(), *face))
            }) {
                out.push(face);
                index += len;
                continue;
            }
        }
        let ch = text[index..].chars().next().unwrap_or('\u{fffd}');
        out.push(ch);
        index += ch.len_utf8();
    }
    out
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

struct CustomIndex {
    entries: Vec<CustomEmoji>,
    by_name: HashMap<String, usize>,
}

impl CustomIndex {
    fn empty() -> Self {
        Self {
            entries: Vec::new(),
            by_name: HashMap::new(),
        }
    }
}

thread_local! {
    /// Bumps whenever the custom list or its pixels change, so a message
    /// row fingerprint can tell whether its `:shortcode:` tiles moved
    /// without invalidating every row in the room.
    static CUSTOM_GEN: StdCell<u64> = const { StdCell::new(0) };
    static CUSTOM: RefCell<CustomIndex> = RefCell::new(CustomIndex::empty());
    static CUSTOM_SOURCES: RefCell<HashMap<String, RgbaImage>> = RefCell::new(HashMap::new());
    static CUSTOM_SCALED: RefCell<HashMap<(String, u32), Image>> = RefCell::new(HashMap::new());
}

/// What the picker already has, so a later `listEmojiCustom` can skip files
/// that are already decoded.
pub struct CustomSlot {
    pub name: String,
    pub extension: String,
    pub loaded: bool,
}

/// `updateEmojiCustom` / `deleteEmojiCustom` against the list already loaded.
pub fn apply_logged_emoji(notice: &zocket_protocol::LoggedNotice) -> bool {
    let mut list = CUSTOM.with(|slot| slot.borrow().entries.clone());
    zocket_protocol::apply_emoji_change(&mut list, notice);
    set_custom(list)
}

/// Replace the custom emoji list. Returns whether the rows changed.
/// Images for names that disappeared are dropped.
pub fn set_custom(list: Vec<CustomEmoji>) -> bool {
    let changed = CUSTOM.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.entries == list {
            return false;
        }
        *slot = index_custom(list);
        true
    });
    if changed {
        CUSTOM_GEN.with(|gen| gen.set(gen.get().wrapping_add(1)));
        let names = CUSTOM.with(|slot| {
            slot.borrow()
                .entries
                .iter()
                .map(|emoji| emoji.name.clone())
                .collect::<HashSet<_>>()
        });
        CUSTOM_SOURCES.with(|images| images.borrow_mut().retain(|name, _| names.contains(name)));
        CUSTOM_SCALED.with(|tiles| {
            tiles
                .borrow_mut()
                .retain(|(name, _), _| names.contains(name))
        });
    }
    changed
}

pub fn custom_gen() -> u64 {
    CUSTOM_GEN.with(|gen| gen.get())
}

pub fn custom_slots() -> Vec<CustomSlot> {
    CUSTOM.with(|slot| {
        let slot = slot.borrow();
        CUSTOM_SOURCES.with(|images| {
            let images = images.borrow();
            slot.entries
                .iter()
                .map(|emoji| CustomSlot {
                    name: emoji.name.clone(),
                    extension: emoji.extension.clone(),
                    loaded: images.contains_key(&emoji.name),
                })
                .collect()
        })
    })
}

/// `emoji.list[reaction]` from `chatMessages.send`.
///
/// Keys are `:shortname:` for emojione (aliases included) and for custom
/// emoji and their aliases. The string must match a key exactly: case,
/// colons, and spaces are not folded.
pub fn in_emoji_list(reaction: &str) -> bool {
    let Some(name) = reaction
        .strip_prefix(':')
        .and_then(|rest| rest.strip_suffix(':'))
    else {
        return false;
    };
    if name.is_empty() || name.contains(':') || name.chars().any(char::is_whitespace) {
        return false;
    }
    catalog().by_name.contains_key(name) || custom_has_exact(name)
}

fn custom_has_exact(name: &str) -> bool {
    CUSTOM.with(|slot| slot.borrow().by_name.contains_key(name))
}

pub fn custom_canonical(name: &str) -> Option<String> {
    let name = normalize(name);
    if name.is_empty() {
        return None;
    }
    CUSTOM.with(|slot| {
        let slot = slot.borrow();
        let index = *slot.by_name.get(name)?;
        Some(slot.entries[index].name.clone())
    })
}

fn index_custom(list: Vec<CustomEmoji>) -> CustomIndex {
    let mut by_name = HashMap::new();
    for (index, emoji) in list.iter().enumerate() {
        by_name.insert(emoji.name.clone(), index);
    }
    for (index, emoji) in list.iter().enumerate() {
        for alias in &emoji.aliases {
            by_name.entry(alias.clone()).or_insert(index);
        }
    }
    CustomIndex {
        entries: list,
        by_name,
    }
}

fn custom_cells() -> Vec<Cell> {
    CUSTOM.with(|slot| {
        slot.borrow()
            .entries
            .iter()
            .map(|emoji| Cell {
                name: emoji.name.clone(),
                col: 0,
                row: 0,
                custom: true,
            })
            .collect()
    })
}

fn custom_search(term: &str) -> Vec<Cell> {
    CUSTOM.with(|slot| {
        slot.borrow()
            .entries
            .iter()
            .filter(|emoji| {
                emoji.name.to_lowercase().contains(term)
                    || emoji
                        .aliases
                        .iter()
                        .any(|alias| alias.to_lowercase().contains(term))
            })
            .map(|emoji| Cell {
                name: emoji.name.clone(),
                col: 0,
                row: 0,
                custom: true,
            })
            .collect()
    })
}

/// Same Lanczos path as an atlas cell, from the decoded custom image.
pub fn custom_image_at(name: &str, logical: u32, scale: f32) -> Image {
    let px = physical_px(logical, scale);
    let key = (name.to_string(), px);
    if let Some(image) = CUSTOM_SCALED.with(|tiles| tiles.borrow().get(&key).cloned()) {
        return image;
    }
    let image = CUSTOM_SOURCES.with(|sources| {
        sources.borrow().get(name).map(|src| {
            let long = src.width().max(src.height()).max(1);
            let width = ((src.width() as f32) * px as f32 / long as f32)
                .round()
                .max(1.0) as u32;
            let height = ((src.height() as f32) * px as f32 / long as f32)
                .round()
                .max(1.0) as u32;
            image_from_rgba(&scale_rgba(src, width, height))
        })
    });
    let image = image.unwrap_or_else(|| paint_tile(name, px));
    CUSTOM_SCALED.with(|tiles| tiles.borrow_mut().insert(key, image.clone()));
    image
}

pub fn custom_image_loaded(name: &str) -> bool {
    CUSTOM_SOURCES.with(|sources| sources.borrow().contains_key(name))
}

/// Drop a decoded custom emoji so the next `listEmojiCustom` fetches the file again.
pub fn drop_custom_image(name: &str) {
    CUSTOM_SOURCES.with(|sources| {
        sources.borrow_mut().remove(name);
    });
    CUSTOM_SCALED.with(|tiles| {
        tiles.borrow_mut().retain(|(cached, _), _| cached != name);
    });
}

pub fn set_custom_pixels(name: &str, pixels: SharedPixelBuffer<Rgba8Pixel>) {
    let width = pixels.width();
    let height = pixels.height();
    if width == 0 || height == 0 {
        return;
    }
    let image = RgbaImage::from_raw(width, height, pixels.as_bytes().to_vec());
    let Some(image) = image else {
        return;
    };
    CUSTOM_SOURCES.with(|sources| {
        sources.borrow_mut().insert(name.to_string(), image);
    });
    CUSTOM_GEN.with(|gen| gen.set(gen.get().wrapping_add(1)));
    CUSTOM_SCALED.with(|tiles| tiles.borrow_mut().retain(|(cached, _), _| cached != name));
}

fn paint_tile(name: &str, px: u32) -> Image {
    let palette: [[u8; 3]; 6] = [
        [0xE8, 0xF1, 0xFE],
        [0xFE, 0xF3, 0xE2],
        [0xE7, 0xF6, 0xEE],
        [0xF8, 0xE8, 0xF6],
        [0xEE, 0xF2, 0xF5],
        [0xFD, 0xEE, 0xEE],
    ];
    let mut hash: u32 = 2166136261;
    for byte in name.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(16777619);
    }
    let rgb = palette[(hash as usize) % palette.len()];
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(px.max(1), px.max(1));
    for pixel in buffer.make_mut_slice() {
        *pixel = Rgba8Pixel {
            r: rgb[0],
            g: rgb[1],
            b: rgb[2],
            a: 255,
        };
    }
    Image::from_rgba8(buffer)
}

/// First frame of a custom emoji file. Huge sources are Lanczos-scaled so the
/// long side is 256px; the draw path scales that to 22 or 44. SVG placeholders
/// stay on the colored tile.
pub fn decode_custom(
    content_type: &str,
    bytes: &[u8],
) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    if content_type.contains("svg") || bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return None;
    }
    let rgba = image.into_rgba8();
    let long = width.max(height);
    let rgba = if long > 256 {
        let scale = 256.0 / long as f32;
        let next_w = ((width as f32) * scale).round().max(1.0) as u32;
        let next_h = ((height as f32) * scale).round().max(1.0) as u32;
        scale_rgba(&rgba, next_w, next_h)
    } else {
        rgba
    };
    let (width, height) = rgba.dimensions();
    Some(slint::SharedPixelBuffer::clone_from_slice(
        rgba.as_raw(),
        width,
        height,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        cells_for_category, cells_for_search, convert_ascii, decode_custom, glyph, in_emoji_list,
        match_unicode, popup_emoji, resolve, set_custom, shortcode, tabs, Shortcode, ASCII_COLON,
    };
    use zocket_protocol::CustomEmoji;

    #[test]
    fn emoji_autocomplete_offers_candidates_for_ta() {
        let hits = popup_emoji("ta", true, &[]);
        assert!(!hits.is_empty(), ":ta offers no emoji");
        assert!(hits.iter().all(|hit| hit.id.contains("ta")));
        assert!(popup_emoji("t", true, &[]).is_empty());
        assert!(popup_emoji("ta", false, &[]).is_empty());
    }

    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            let _ = set_custom(Vec::new());
        }
    }

    fn sample() -> Vec<CustomEmoji> {
        vec![CustomEmoji {
            name: "party_parrot".into(),
            aliases: vec!["parrot".into()],
            extension: "gif".into(),
        }]
    }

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
    fn composer_popup_waits_for_two_characters_and_hides_tones() {
        assert!(ASCII_COLON.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(popup_emoji("t", true, &[]).is_empty());
        assert!(popup_emoji("ta", false, &[]).is_empty());
        assert!(popup_emoji("-)", true, &[]).is_empty());
        let hits = popup_emoji("ta", true, &["tada".into()]);
        assert_eq!(hits[0].id, ":tada:");
        assert!(hits.len() <= 10);
        let thumbs = popup_emoji("thumb", true, &[]);
        assert!(thumbs.iter().any(|hit| hit.id == ":thumbsup:"));
        assert!(thumbs.iter().all(|hit| !hit.id.contains("_tone")));
        let tones = popup_emoji("thumbsup_tone", true, &[]);
        assert!(tones.iter().any(|hit| hit.id == ":thumbsup_tone1:"));
        assert!(tones.iter().all(|hit| hit.id.contains("_tone")));
    }

    #[test]
    fn composer_popup_lists_a_custom_alias() {
        let _reset = Reset;
        set_custom(sample());
        let hits = popup_emoji("par", true, &["party_parrot".into()]);
        assert!(hits
            .iter()
            .any(|hit| hit.id == ":parrot:" && hit.custom && hit.name == "party_parrot"));
        assert!(hits
            .iter()
            .any(|hit| hit.id == ":party_parrot:" && hit.custom));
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

    #[test]
    fn rocket_tab_lists_custom_emoji_and_aliases_search() {
        let _reset = Reset;
        assert!(tabs().iter().any(|tab| tab.i18n == "Custom"));
        set_custom(sample());
        let cells = cells_for_category("rocket", 0, &[]);
        assert_eq!(cells.len(), 1);
        assert!(cells[0].custom);
        assert_eq!(cells[0].name, "party_parrot");
        let found = cells_for_search("parrot", 0);
        assert!(found
            .iter()
            .any(|cell| cell.custom && cell.name == "party_parrot"));
        let recent = cells_for_category("recent", 0, &["parrot".into(), "grinning".into()]);
        assert!(recent[0].custom);
        assert_eq!(recent[0].name, "party_parrot");
        assert_eq!(recent[1].name, "grinning");
        assert!(!recent[1].custom);
    }

    #[test]
    fn emoji_list_keys_are_exact_shortcodes() {
        let _reset = Reset;
        set_custom(sample());
        assert!(in_emoji_list(":grinning:"));
        assert!(in_emoji_list(":party_parrot:"));
        assert!(in_emoji_list(":parrot:"));
        assert!(!in_emoji_list(":GRINNING:"));
        assert!(!in_emoji_list(":grinning::"));
        assert!(!in_emoji_list("::grinning:"));
        assert!(!in_emoji_list(": grinning:"));
        assert!(!in_emoji_list("grinning"));
        assert!(!in_emoji_list(":)"));
        assert!(!in_emoji_list(":not-a-real-emoji:"));
    }

    #[test]
    fn custom_shortcode_wins_and_standard_still_resolves() {
        let _reset = Reset;
        set_custom(sample());
        match shortcode("parrot") {
            Some(Shortcode::Custom { name }) => assert_eq!(name, "party_parrot"),
            other => panic!("expected custom, got {other:?}"),
        }
        assert!(matches!(
            shortcode("tada"),
            Some(Shortcode::Standard { .. })
        ));
        assert!(shortcode("not-an-emoji").is_none());
    }

    #[test]
    fn decode_scales_large_png_and_skips_svg() {
        let bytes = png(400, 200);
        let decoded = decode_custom("image/png", &bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (256, 128));
        let small = decode_custom("image/png", &png(80, 40)).unwrap();
        assert_eq!((small.width(), small.height()), (80, 40));
        assert!(decode_custom("image/svg+xml", b"<svg></svg>").is_none());
    }

    #[test]
    fn jumbo_scales_the_source_tile_with_lanczos_not_nearest() {
        use super::{cell_image_at, crop_source, scale_rgba, source_tile, JUMBO_PX};
        assert!(
            source_tile() >= 64,
            "atlas tile is the downsampled 22px sheet ({})",
            source_tile()
        );
        let (col, row) = glyph("thumbsup").unwrap();
        let src = crop_source(u32::from(col), u32::from(row)).expect("thumbsup cell");
        assert_eq!(src.width(), source_tile());
        assert_eq!(src.height(), source_tile());
        let lanczos = scale_rgba(&src, JUMBO_PX, JUMBO_PX);
        let small = image::imageops::resize(&src, 22, 22, image::imageops::FilterType::Nearest);
        let nearest = image::imageops::resize(
            &small,
            JUMBO_PX,
            JUMBO_PX,
            image::imageops::FilterType::Nearest,
        );
        let mut diff = 0u64;
        for (left, right) in lanczos.pixels().zip(nearest.pixels()) {
            for channel in 0..4 {
                diff +=
                    (i32::from(left[channel]) - i32::from(right[channel])).unsigned_abs() as u64;
            }
        }
        assert!(
            diff > 1000,
            "44px jumbo matched a nearest upsample of the 22px tile (diff {diff})"
        );
        let shown = cell_image_at(i32::from(col), i32::from(row), JUMBO_PX, 1.0);
        assert_eq!(
            (shown.size().width, shown.size().height),
            (JUMBO_PX, JUMBO_PX)
        );
        let hidpi = cell_image_at(i32::from(col), i32::from(row), JUMBO_PX, 2.0);
        assert_eq!((hidpi.size().width, hidpi.size().height), (88, 88));
    }

    #[test]
    fn atlas_bands_crop_the_right_rows_and_stay_bounded() {
        use super::{crop_source, BANDS, BANDS_KEPT};
        // First and last row of a band, the next band, and the short last band.
        for row in [0u32, 5, 6, 41, 42] {
            let cell = crop_source(0, row).expect("cell in band");
            assert_eq!((cell.width(), cell.height()), (65, 65));
        }
        assert!(crop_source(0, 48).is_none(), "past the last band");
        BANDS.with(|bands| assert!(bands.borrow().len() <= BANDS_KEPT));
    }

    #[test]
    fn ascii_faces_convert_only_on_a_boundary() {
        assert_eq!(convert_ascii("hello :)"), "hello 🙂");
        assert_eq!(convert_ascii("hello :-)"), "hello 🙂");
        assert_eq!(convert_ascii(":D"), "😃");
        assert_eq!(convert_ascii("  <3  "), "  ❤  ");
        assert_eq!(convert_ascii("</3"), "💔");
        assert_eq!(convert_ascii("no:)yes"), "no:)yes");
        assert_eq!(convert_ascii("x:) "), "x:) ");
        assert_eq!(convert_ascii("end :)."), "end 🙂.");
        assert_eq!(convert_ascii("end :),"), "end 🙂,");
        assert_eq!(convert_ascii("end :)!"), "end 🙂!");
        assert_eq!(convert_ascii("end :)?"), "end 🙂?");
        assert_eq!(convert_ascii("end :):"), "end :):");
        assert_eq!(convert_ascii("a :) b :("), "a 🙂 b 😞");
        assert_eq!(convert_ascii("http://x"), "http://x");
        assert_eq!(convert_ascii("see :/ here"), "see 😕 here");
        assert_eq!(convert_ascii("hi :d"), "hi :d");
        assert_eq!(convert_ascii("hi :P"), "hi 😛");
        assert_eq!(convert_ascii("a</3"), "a</3");
        assert_eq!(convert_ascii("(:)"), "(:)");
        assert_eq!(convert_ascii("\n:)\n"), "\n🙂\n");
        assert_eq!(convert_ascii("-___-"), "😑");
        assert_eq!(convert_ascii("plain text"), "plain text");
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let pixels = vec![255u8; (width * height * 4) as usize];
        let mut bytes = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut bytes),
            &pixels,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        bytes
    }

    fn push_str(buf: &mut Vec<u8>, text: &str) {
        let raw = text.as_bytes();
        assert!(raw.len() < 256);
        buf.push(raw.len() as u8);
        buf.extend_from_slice(raw);
    }

    #[test]
    fn parse_catalog_rejects_corrupt_input_and_reads_a_minimal_index() {
        use super::parse_catalog;
        assert!(parse_catalog(b"").is_none());
        assert!(parse_catalog(b"nope").is_none());
        assert!(parse_catalog(b"ZEM1").is_none());
        assert!(parse_catalog(&[0, 1, 2, 3, 4, 5, 6, 7]).is_none());

        let mut huge = b"ZEM1".to_vec();
        huge.extend_from_slice(&65u16.to_le_bytes());
        huge.extend_from_slice(&8u16.to_le_bytes());
        huge.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_catalog(&huge).is_none());

        let mut cut = b"ZEM1".to_vec();
        cut.extend_from_slice(&65u16.to_le_bytes());
        cut.extend_from_slice(&8u16.to_le_bytes());
        cut.extend_from_slice(&1u32.to_le_bytes());
        cut.push(4);
        cut.extend_from_slice(b"ab");
        assert!(parse_catalog(&cut).is_none());

        let mut data = b"ZEM1".to_vec();
        data.extend_from_slice(&65u16.to_le_bytes());
        data.extend_from_slice(&8u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        push_str(&mut data, "wave");
        data.extend_from_slice(&[3, 4, 0]);
        data.push(1);
        push_str(&mut data, "people");
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&9u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        push_str(&mut data, "🌊");
        data.extend_from_slice(&0u16.to_le_bytes());

        let cat = parse_catalog(&data).expect("minimal index");
        assert_eq!(cat.names.len(), 1);
        assert_eq!(cat.names[0].text, "wave");
        assert_eq!((cat.names[0].col, cat.names[0].row), (3, 4));
        assert_eq!(cat.categories.len(), 1);
        assert_eq!(cat.categories[0].0, "people");
        assert_eq!(cat.categories[0].1, vec![0]);
        assert_eq!(cat.unicode.get("🌊"), Some(&0));
    }
}
