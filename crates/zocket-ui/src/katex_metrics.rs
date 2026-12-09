//! Glyph metrics from KaTeX 0.9.0.
//!
//! Rocket.Chat 0.74.3 locks `katex` at 0.9.0
//! (`packages/rocketchat-katex/package-lock.json`). That release reads
//! `submodules/katex-fonts` commit `d7693fe99d14914c567cf47b8eebc2d6a09d38af`,
//! file `fontMetricsData.js`. Each record is
//! `[depth, height, italic, skew, width]` in ems, the same numbers
//! `fontMetrics.getCharacterMetrics` returns. The bytes in
//! `katex_metrics.bin` are those tables, scaled by 100000.

use std::sync::OnceLock;

/// Design size of `\normalsize` in this client. Script is 0.7 and
/// scriptscript is 0.5, matching KaTeX `sizeMultipliers`.
pub const TEXT_EM: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
// Discriminants are indexes into `katex_metrics.bin`. Sans, Math-Regular,
// and Main-BoldItalic stay in that order; the layout path does not select them.
#[allow(dead_code)]
pub enum MathFont {
    Ams = 0,
    Caligraphic = 1,
    Fraktur = 2,
    MainBold = 3,
    MainBoldItalic = 4,
    MainItalic = 5,
    Main = 6,
    MathBoldItalic = 7,
    MathItalic = 8,
    MathRegular = 9,
    SansBold = 10,
    SansItalic = 11,
    Sans = 12,
    Script = 13,
    Size1 = 14,
    Size2 = 15,
    Size3 = 16,
    Size4 = 17,
    Typewriter = 18,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metric {
    pub depth: f32,
    pub height: f32,
    pub italic: f32,
    pub skew: f32,
    pub width: f32,
}

/// `sigmasAndXis` for one TeX size index (0 text, 1 script, 2 scriptscript).
#[derive(Clone, Copy, Debug)]
pub struct FontParams {
    pub quad: f32,
    pub x_height: f32,
    /// `quad / 18`. A mu is this many ems of the current style.
    pub css_em_per_mu: f32,
    pub axis_height: f32,
    pub pt_per_em: f32,
}

const PARAMS: [FontParams; 3] = [
    FontParams {
        quad: 1.0,
        x_height: 0.431,
        css_em_per_mu: 1.0 / 18.0,
        axis_height: 0.25,
        pt_per_em: 10.0,
    },
    FontParams {
        quad: 1.171,
        x_height: 0.431,
        css_em_per_mu: 1.171 / 18.0,
        axis_height: 0.25,
        pt_per_em: 10.0,
    },
    FontParams {
        quad: 1.472,
        x_height: 0.431,
        css_em_per_mu: 1.472 / 18.0,
        axis_height: 0.25,
        pt_per_em: 10.0,
    },
];

pub fn params(index: usize) -> FontParams {
    PARAMS[index.min(2)]
}

struct Table {
    /// Start offset of each font's sorted records.
    starts: Vec<usize>,
    codes: Vec<u32>,
    values: Vec<[i32; 5]>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(parse_table)
}

fn parse_table() -> Table {
    let bytes = include_bytes!("katex_metrics.bin");
    assert!(bytes.starts_with(b"KMT1"), "katex metrics header");
    let mut i = 4;
    let fonts = u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
    i += 2;
    let mut starts = Vec::with_capacity(fonts + 1);
    let mut codes = Vec::new();
    let mut values = Vec::new();
    for _ in 0..fonts {
        let name_len = bytes[i] as usize;
        i += 1 + name_len;
        let count = u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
        i += 2;
        starts.push(codes.len());
        for _ in 0..count {
            let code = u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
            i += 4;
            let mut row = [0i32; 5];
            for slot in &mut row {
                *slot = i32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
                i += 4;
            }
            codes.push(code);
            values.push(row);
        }
    }
    starts.push(codes.len());
    assert_eq!(i, bytes.len());
    Table {
        starts,
        codes,
        values,
    }
}

/// `extraCharacterMap` in `fontMetrics.js`. KaTeX substitutes before lookup.
fn extra(ch: char) -> char {
    match ch {
        'Å' => 'A',
        'Ç' => 'C',
        'Ð' => 'D',
        'Þ' | 'þ' => 'o',
        'å' => 'a',
        'ç' => 'c',
        'ð' => 'd',
        'А' => 'A',
        'Б' | 'В' | 'Ъ' | 'Ь' => 'B',
        'Г' => 'F',
        'Д' => 'A',
        'Е' => 'E',
        'Ж' => 'K',
        'З' | 'Э' => '3',
        'И' | 'Й' | 'Л' | 'П' => 'N',
        'К' => 'K',
        'М' => 'M',
        'Н' => 'H',
        'О' | 'Ф' => 'O',
        'Р' => 'P',
        'С' => 'C',
        'Т' => 'T',
        'У' => 'y',
        'Х' | 'Ы' | 'Ю' => 'X',
        'Ц' => 'U',
        'Ч' => 'h',
        'Ш' | 'Щ' => 'W',
        'Я' => 'R',
        'а' | 'в' | 'ъ' | 'ь' => 'a',
        'б' | 'ф' => 'b',
        'г' => 'r',
        'д' | 'у' => 'y',
        'е' | 'з' | 'э' => 'e',
        'ж' | 'м' | 'ы' | 'ю' => 'm',
        'и' | 'й' | 'к' | 'л' | 'н' | 'п' | 'ц' | 'ч' => 'n',
        'о' | 'т' => 'o',
        'р' => 'p',
        'с' => 'c',
        'х' => 'x',
        'ш' | 'щ' => 'w',
        'я' => 'r',
        _ => ch,
    }
}

pub fn glyph(font: MathFont, ch: char) -> Option<Metric> {
    let table = table();
    let font = font as usize;
    let start = table.starts[font];
    let end = table.starts[font + 1];
    let code = extra(ch) as u32;
    let index = table.codes[start..end]
        .binary_search(&code)
        .ok()
        .map(|rel| start + rel)?;
    let row = table.values[index];
    let em = |n: i32| n as f32 / 100_000.0;
    Some(Metric {
        depth: em(row[0]),
        height: em(row[1]),
        italic: em(row[2]),
        skew: em(row[3]),
        width: em(row[4]),
    })
}

#[cfg(test)]
mod tests {
    use super::{glyph, MathFont};

    #[test]
    fn every_katex_0_9_face_is_in_the_table() {
        let faces = [
            (MathFont::Ams, 'A'),
            (MathFont::Caligraphic, 'A'),
            (MathFont::Fraktur, 'A'),
            (MathFont::MainBold, 'A'),
            (MathFont::MainBoldItalic, 'A'),
            (MathFont::MainItalic, 'A'),
            (MathFont::Main, 'A'),
            (MathFont::MathBoldItalic, 'A'),
            (MathFont::MathItalic, 'x'),
            (MathFont::MathRegular, 'A'),
            (MathFont::SansBold, 'A'),
            (MathFont::SansItalic, 'A'),
            (MathFont::Sans, 'A'),
            (MathFont::Script, 'A'),
            (MathFont::Size1, '('),
            (MathFont::Size2, '('),
            (MathFont::Size3, '('),
            (MathFont::Size4, '('),
            (MathFont::Typewriter, 'A'),
        ];
        for (face, ch) in faces {
            assert!(glyph(face, ch).is_some(), "{face:?} has no {ch}");
        }
        let x = glyph(MathFont::MathItalic, 'x').expect("math italic x");
        assert!((x.width - 0.57153).abs() < 1e-5);
    }
}
