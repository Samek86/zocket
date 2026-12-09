//! Message math from Rocket.Chat 0.74.3 `packages/rocketchat-katex`.
//!
//! `Katex.find_latex` runs before markdown (`callbacks.priority` `HIGH - 1`).
//! `\[ \]` and `\( \)` are on when `Katex_Parenthesis_Syntax` is on (the
//! default). `$$ $$` and `$ $` are on when `Katex_Dollar_Syntax` is on (the
//! default is off). `Katex_Enabled` defaults on. An empty or unclosed span
//! stays in the text. The message body here is the raw `msg`, which is what
//! remains after `escapeHTML` and `unescapeHTML`.
//!
//! Slint has no HTML renderer. A span KaTeX 0.9 can draw in this subset becomes
//! a [`Scene`]: stacked fractions, raised and lowered scripts, accent marks,
//! matrix grids, color, cancel strokes, math alphabets, link text, phantoms,
//! horizontal braces, and radicals and delimiters sized to their content.
//! Math italic uses an installed face's Mathematical Alphanumeric block.
//! Script, fraktur, blackboard, and bold italic use the bundled KaTeX faces
//! (SIL OFL) and do not replace the Japanese fallback. A parse error KaTeX
//! rejects is a `katex-error` box (red border, bold italic, centered). A
//! command KaTeX draws and this client does not stays the TeX source, with
//! markdown characters fullwidth.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Syntax {
    pub enabled: bool,
    pub dollar: bool,
    pub parenthesis: bool,
}

/// The 0.74.3 public defaults (`packages/rocketchat-katex/server/settings.js`).
pub fn defaults() -> Syntax {
    Syntax {
        enabled: true,
        dollar: false,
        parenthesis: true,
    }
}

/// One message split into text and typeset math.
///
/// `marked` is `plain` with each drawn span replaced by `\u{E000}<index>\u{E001}`
/// so the flow layout can drop the scene in without sending it through markdown.
pub struct Prepared {
    pub plain: String,
    pub marked: String,
    pub scenes: Vec<Scene>,
}

pub fn prepare(text: &str, syntax: Syntax) -> Prepared {
    if !syntax.enabled || (!syntax.dollar && !syntax.parenthesis) {
        return Prepared {
            plain: text.to_string(),
            marked: text.to_string(),
            scenes: Vec::new(),
        };
    }
    let mut plain = String::new();
    let mut marked = String::new();
    let mut scenes = Vec::new();
    let mut rest = text;
    while let Some(hit) = find_latex(rest, syntax) {
        let before = &rest[..hit.outer_start];
        plain.push_str(before);
        marked.push_str(before);
        let raw = &rest[hit.inner_start..hit.inner_end];
        let (body_plain, body_marked) = match typeset(raw, hit.display) {
            Outcome::Scene(scene) => {
                let reading = scene.plain.clone();
                let token = format!("\u{E000}{}\u{E001}", scenes.len());
                scenes.push(scene);
                (reading, token)
            }
            Outcome::Source(source) => (source.clone(), source),
        };
        if hit.display {
            while plain.ends_with(' ') {
                plain.pop();
            }
            while marked.ends_with(' ') {
                marked.pop();
            }
            if !plain.is_empty() && !plain.ends_with('\n') {
                plain.push('\n');
            }
            if !marked.is_empty() && !marked.ends_with('\n') {
                marked.push('\n');
            }
        }
        plain.push_str(&body_plain);
        marked.push_str(&body_marked);
        let mut after = &rest[hit.outer_end..];
        if hit.display {
            after = after.trim_start_matches(' ');
            if !after.is_empty() && !after.starts_with('\n') {
                plain.push('\n');
                marked.push('\n');
            }
        }
        rest = after;
    }
    plain.push_str(rest);
    marked.push_str(rest);
    Prepared {
        plain,
        marked,
        scenes,
    }
}

struct Open {
    at: usize,
    closer: &'static str,
    display: bool,
}

struct Hit {
    outer_start: usize,
    inner_start: usize,
    inner_end: usize,
    outer_end: usize,
    display: bool,
}

fn delimiters(syntax: Syntax) -> Vec<(&'static str, &'static str, bool)> {
    let mut rows = Vec::new();
    if syntax.parenthesis {
        rows.push(("\\[", "\\]", true));
        rows.push(("\\(", "\\)", false));
    }
    if syntax.dollar {
        rows.push(("$$", "$$", true));
        rows.push(("$", "$", false));
    }
    rows
}

/// Earliest enabled opener at or after `start`. A tie keeps the earlier
/// delimiter, so `$$` wins over `$` when both are on.
fn find_opening(text: &str, start: usize, syntax: Syntax) -> Option<Open> {
    let mut best: Option<Open> = None;
    for (opener, closer, display) in delimiters(syntax) {
        if let Some(rel) = text[start..].find(opener) {
            let at = start + rel;
            let earlier = match &best {
                None => true,
                Some(open) => at < open.at,
            };
            if earlier {
                best = Some(Open {
                    at,
                    closer,
                    display,
                });
            }
        }
    }
    best
}

/// `get_latex_boundaries`. The inner start uses `closer.length`, which equals
/// the opener length for every delimiter 0.74.3 registers.
fn close_of(text: &str, open: &Open) -> Option<Hit> {
    let inner_start = open.at + open.closer.len();
    if inner_start > text.len() {
        return None;
    }
    let rel = text[inner_start..].find(open.closer)?;
    let inner_end = inner_start + rel;
    let outer_end = inner_end + open.closer.len();
    Some(Hit {
        outer_start: open.at,
        inner_start,
        inner_end,
        outer_end,
        display: open.display,
    })
}

fn next_char(text: &str, index: usize) -> usize {
    match text[index..].chars().next() {
        Some(ch) => index + ch.len_utf8(),
        None => text.len().saturating_add(1),
    }
}

fn find_latex(text: &str, syntax: Syntax) -> Option<Hit> {
    let mut start = 0usize;
    while start < text.len() {
        let open = find_opening(text, start, syntax)?;
        if let Some(hit) = close_of(text, &open) {
            let inner = &text[hit.inner_start..hit.inner_end];
            if !inner.trim().is_empty() {
                return Some(hit);
            }
        }
        let next = next_char(text, open.at);
        if next <= start {
            break;
        }
        start = next;
    }
    None
}

#[path = "katex_draw.rs"]
mod draw;

pub use draw::{Outcome, Scene};

fn typeset(latex: &str, display: bool) -> Outcome {
    draw::typeset(latex, display)
}

#[cfg(test)]
mod tests {
    use super::draw::{Glyph, TAG_ACCENT, TAG_DEN, TAG_NUM, TAG_SUB, TAG_SUP};
    use super::*;

    fn render(text: &str, syntax: Syntax) -> String {
        prepare(text, syntax).plain
    }

    fn paren() -> Syntax {
        defaults()
    }

    fn dollar() -> Syntax {
        Syntax {
            enabled: true,
            dollar: true,
            parenthesis: false,
        }
    }

    fn both() -> Syntax {
        Syntax {
            enabled: true,
            dollar: true,
            parenthesis: true,
        }
    }

    #[test]
    fn disabled_and_dollar_off_leave_the_text() {
        let off = Syntax {
            enabled: false,
            ..defaults()
        };
        assert_eq!(render(r"\[ \alpha \]", off), r"\[ \alpha \]");
        assert_eq!(render("cost is $x$", paren()), "cost is $x$");
        assert_eq!(
            render(
                r"\[x\]",
                Syntax {
                    enabled: true,
                    dollar: false,
                    parenthesis: false,
                }
            ),
            r"\[x\]"
        );
    }

    #[test]
    fn parenthesis_syntax_is_the_default_and_dollar_blocks_win_ties() {
        assert_eq!(render(r"\(\alpha\)", paren()), "α");
        assert_eq!(render(r"see \[\alpha\] now", paren()), "see\nα\nnow");
        assert_eq!(render(r"$$x$$", dollar()), "x");
        assert_eq!(render(r"$x$", dollar()), "x");
        assert_eq!(render(r"$$x$$", both()), "x");
        assert_eq!(render(r"$x$", both()), "x");
    }

    #[test]
    fn unclosed_and_empty_spans_stay() {
        assert_eq!(render(r"hello \[nope", paren()), r"hello \[nope");
        assert_eq!(render(r"\[   \]", paren()), r"\[   \]");
        assert_eq!(render(r"a \(x\) b \(y\)", paren()), "a x b y");
    }

    #[test]
    fn an_empty_span_does_not_swallow_the_next_one() {
        assert_eq!(render(r"\[  \] \(x\)", paren()), "\\[  \\] x");
    }

    #[test]
    fn a_later_closer_still_matches_after_an_unclosed_opener() {
        assert_eq!(render(r"\[ no \(x\)", paren()), r"\[ no x");
    }

    #[test]
    fn feasible_math_uses_font_glyphs() {
        assert_eq!(render(r"\[E = mc^2\]", paren()), "E = mc²");
        assert_eq!(render(r"\(x^2\)", paren()), "x²");
        assert_eq!(render(r"\(x^4\)", paren()), "x⁴");
        assert_eq!(render(r"\(x^{10}\)", paren()), "x¹⁰");
        assert_eq!(render(r"\(x_i\)", paren()), "xᵢ");
        assert_eq!(render(r"\(\frac{a}{b}\)", paren()), "a/b");
        assert_eq!(render(r"\(\frac{a+1}{b}\)", paren()), "(a + 1)/(b)");
        assert_eq!(render(r"\(\sqrt{x}\)", paren()), "√x");
        assert_eq!(render(r"\(\sqrt{x+1}\)", paren()), "√(x + 1)");
        assert_eq!(render(r"\(\alpha + \beta\)", paren()), "α + β");
        assert_eq!(render(r"\(\sin x\)", paren()), "sin x");
        assert_eq!(render(r"\(f'\)", paren()), "f′");
        assert_eq!(render(r"\(\binom{n}{k}\)", paren()), "C(n, k)");
        assert_eq!(render(r"\(\text{km}\)", paren()), "km");
    }

    #[test]
    fn japanese_around_a_span_is_left_alone() {
        assert_eq!(render(r"式 \(x^2\) です", paren()), "式 x² です");
    }

    #[test]
    fn layout_decisions_stack_scripts_grids_and_accents() {
        let frac = scene(r"\frac{a+1}{b}");
        assert!(frac.frac_bars >= 1);
        let bar = frac.rules.iter().find(|rule| rule.kind == 0).unwrap();
        let above = frac
            .glyphs
            .iter()
            .find(|glyph| glyph.tag == TAG_NUM)
            .unwrap();
        let below = frac
            .glyphs
            .iter()
            .find(|glyph| glyph.tag == TAG_DEN && glyph.source == 'b')
            .unwrap();
        // The drawn em box hangs below the baseline. The math baseline stays
        // on the correct side of the bar.
        let num_base = above.y + above.size * 0.78;
        let den_base = below.y + below.size * 0.78;
        assert!(num_base < bar.y + 1.0, "numerator baseline {num_base} bar {}", bar.y);
        assert!(den_base > bar.y, "denominator baseline {den_base} bar {}", bar.y);

        let scripts = scene("x_i^2");
        assert!(scripts.sup_above && scripts.sub_below && scripts.scripts >= 1);
        let base = glyph(&scripts, 'x');
        let sup = scripts
            .glyphs
            .iter()
            .find(|glyph| glyph.tag == TAG_SUP)
            .unwrap();
        let sub = scripts
            .glyphs
            .iter()
            .find(|glyph| glyph.tag == TAG_SUB)
            .unwrap();
        assert!(sup.y < base.y);
        assert!(sub.y > base.y);
        assert!(scripts.italic_var);

        let matrix = scene(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}");
        assert_eq!(
            (matrix.grids, matrix.grid_rows, matrix.grid_cols),
            (1, 2, 2)
        );
        let a = glyph(&matrix, 'a');
        let b = glyph(&matrix, 'b');
        let c = glyph(&matrix, 'c');
        assert!((a.y - b.y).abs() < 2.0);
        assert!(c.y > a.y + 4.0);
        assert!(b.x > a.x + 2.0);

        let hat = scene(r"\hat{x}");
        assert_eq!(hat.accents, 1);
        let mark = hat
            .glyphs
            .iter()
            .find(|glyph| glyph.tag == TAG_ACCENT)
            .unwrap();
        assert!(mark.y < glyph(&hat, 'x').y);

        let root = scene(r"\sqrt[3]{x}");
        assert!(root.glyphs.iter().any(|glyph| glyph.text.contains('√')));
        assert!(root.glyphs.iter().any(|glyph| glyph.tag == TAG_SUP));

        let japanese = scene(r"\text{式}");
        assert!(japanese
            .glyphs
            .iter()
            .any(|glyph| glyph.text.contains('式')));
        assert!(japanese.glyphs.iter().all(|glyph| glyph.family.is_empty()));
    }

    #[test]
    fn katex_error_box_matches_0_74_3_text_and_style() {
        let inline = scene(r"\foo");
        assert!(inline.error && inline.bold && inline.italic && inline.center_text);
        assert_eq!(
            (inline.pad_x, inline.pad_y, inline.margin_x),
            (8.0, 2.0, 5.0)
        );
        assert!(!inline.fill_width);
        assert!(inline.rules.iter().any(|rule| rule.kind == 1));
        assert_eq!(
            inline.error_text,
            format!(
                "KaTeX parse error: Expected 'EOF', got '\\foo' at position 1: {}",
                underline(r"\foo")
            )
        );
        let block = match typeset(r"\foo", true) {
            Outcome::Scene(scene) => scene,
            Outcome::Source(source) => panic!("{source}"),
        };
        assert!(block.fill_width && block.margin_x == 0.0 && block.display);

        let missing = scene(r"\frac");
        assert!(missing.error);
        assert!(missing.error_text.contains("Expected group after '\\frac'"));
        assert!(missing.error_text.contains("at end of input"));

        let doubled = scene("a^b^c");
        assert!(doubled.error_text.contains("Double superscript"));

        let env = scene(r"\begin{align} a \end{align}");
        assert!(env.error_text.contains("No such environment: align"));

        let script = scene(r"\mathcal{R}");
        let letter = glyph(&script, 'R');
        assert_eq!(letter.family, "KaTeX_Caligraphic");
        assert_eq!(letter.text, "R");
        assert!(!script.plain.contains('\\'));
    }

    #[test]
    fn color_cancel_alphabets_href_phantom_and_braces_are_drawn() {
        let colored = scene(r"\color{red}{a+b}");
        let a = glyph(&colored, 'a');
        let b = glyph(&colored, 'b');
        assert_eq!(a.color, Some((0xff, 0, 0)));
        assert_eq!(b.color, Some((0xff, 0, 0)));
        assert!(!colored.plain.contains('\\'));
        // The switch does not add a box around the sum, so the plus stays a binary op.
        assert!(colored.plain.contains('+') || colored.plain.contains('\u{2212}'));

        let one = scene(r"a+\color{blue}b");
        assert_eq!(glyph(&one, 'a').color, None);
        assert_eq!(glyph(&one, 'b').color, Some((0, 0, 0xff)));

        let hex = scene(r"\textcolor{#0af}{x}");
        assert_eq!(glyph(&hex, 'x').color, Some((0x00, 0xaa, 0xff)));

        let named = scene(r"\red{x}");
        assert_eq!(glyph(&named, 'x').color, Some((0xdf, 0x00, 0x30)));

        let bad = scene(r"\color{nope!}");
        assert!(bad.error);
        assert!(bad.error_text.contains("Invalid color"));

        let cancelled = scene(r"\cancel{ab}");
        assert!(cancelled.glyphs.iter().any(|glyph| glyph.source == 'a'));
        let diagonals = cancelled.rules.iter().filter(|rule| rule.kind == 0).count();
        assert!(diagonals > 4, "cancel stroke rules: {diagonals}");
        let both = scene(r"\xcancel{ab}");
        let crossed = both.rules.iter().filter(|rule| rule.kind == 0).count();
        assert!(crossed > diagonals, "xcancel draws both strokes");
        assert!(scene(r"\bcancel{a}").rules.len() > 2);

        assert_eq!(glyph(&scene(r"\mathscr{F}"), 'F').family, "KaTeX_Script");
        assert_eq!(glyph(&scene(r"\mathfrak{g}"), 'g').family, "KaTeX_Fraktur");
        assert_eq!(glyph(&scene(r"\mathbb{R}"), 'R').family, "KaTeX_AMS");
        assert_eq!(
            glyph(&scene(r"\boldsymbol{x}"), 'x').family,
            "KaTeX_Main-BoldItalic"
        );
        assert_eq!(glyph(&scene(r"\bm{y}"), 'y').family, "KaTeX_Main-BoldItalic");

        let link = scene(r"\href{https://example.com/a\#b}{xy}");
        let linked = glyph(&link, 'x');
        assert_eq!(linked.href, "https://example.com/a#b");
        assert_eq!(linked.color, Some((0x13, 0x67, 0x9a)));
        assert_eq!(glyph(&link, 'y').href, linked.href);
        assert!(!link.plain.contains("example"));
        assert!(link.rules.iter().any(|rule| rule.w > 0.0));

        let ghost = scene(r"\phantom{xx}y");
        let bare = scene("y");
        assert!(ghost.width > bare.width + 4.0, "phantom keeps the width");
        assert!(
            ghost.glyphs.iter().all(|glyph| glyph.source != 'x'),
            "phantom draws no ink for the hidden letters"
        );

        let over = scene(r"\overbrace{ab}");
        let under = scene(r"\underbrace{ab}");
        let body = glyph(&over, 'a');
        assert!(
            over.rules.iter().any(|rule| rule.y < body.y),
            "overbrace sits above the body"
        );
        let under_body = glyph(&under, 'a');
        assert!(
            under
                .rules
                .iter()
                .any(|rule| rule.y > under_body.y + under_body.size * 0.5),
            "underbrace sits below the body"
        );
        let labeled = scene(r"\overbrace{ab}^{n}");
        assert!(labeled.sup_above);
        assert!(labeled.glyphs.iter().any(|glyph| glyph.tag == TAG_SUP));
    }

    #[test]
    fn tall_radicals_and_delimiters_are_not_one_scaled_glyph() {
        // A single fraction is shorter than 1.2em under KaTeX 0.9 metrics, so
        // the surd stays one glyph. A nested fraction is tall enough to grow a stem.
        let root = scene(r"\sqrt{\frac{\frac{a}{b}}{\frac{c}{d}}}");
        let radical = root
            .glyphs
            .iter()
            .find(|glyph| glyph.text.contains('\u{221A}'))
            .expect("surd");
        assert!(
            radical.size + 4.0 < root.height,
            "hook {} stays smaller than the radical {}",
            radical.size,
            root.height
        );
        let numerator = glyph(&root, 'a');
        assert!(
            root.rules
                .iter()
                .any(|rule| rule.h <= 2.0 && rule.w + 0.5 >= numerator.size * 0.4),
            "the vinculum spans the body"
        );
        assert!(
            root.rules
                .iter()
                .any(|rule| rule.h > radical.size * 0.4 && rule.w < 4.0),
            "a tall radical grows a stem"
        );

        let fenced = scene(r"\left(\frac{a}{b}\right)");
        let parens: Vec<_> = fenced
            .glyphs
            .iter()
            .filter(|glyph| glyph.text == "(" || glyph.text == ")")
            .collect();
        assert_eq!(parens.len(), 2, "a fraction fits a Size2 parenthesis");
        let size2 = crate::katex_metrics::glyph(crate::katex_metrics::MathFont::Size2, '(')
            .expect("size2 paren");
        let span = (size2.height + size2.depth) * 14.0;
        assert!(
            (parens[0].size - span).abs() < 0.05,
            "Size2 span {span}, drawn {}",
            parens[0].size
        );

        let stacked = scene(r"\left(\rule{0.1em}{3.2em}\right)");
        let hooks: Vec<_> = stacked
            .glyphs
            .iter()
            .filter(|glyph| glyph.text.chars().any(|ch| ('\u{239B}'..='\u{23AD}').contains(&ch)))
            .collect();
        assert!(
            hooks.len() >= 4,
            "a rule taller than Size4 stacks pieces, got {}",
            hooks.len()
        );
        let piece = hooks[0].size;
        assert!(
            piece + 4.0 < stacked.height,
            "a piece {piece} is not scaled to the delimiter {}",
            stacked.height
        );

        let big = scene(r"\Bigl(x\Bigr)");
        let paren = big
            .glyphs
            .iter()
            .find(|glyph| glyph.text == "(")
            .expect("bigl");
        assert!(paren.size > glyph(&big, 'x').size);
    }

    #[test]
    fn commands_ka_tex_draws_that_stay_the_source() {
        let mut left = Vec::new();
        for name in crate::katex_symbols::known_names() {
            let grouped = format!(r"\{name}{{x}}");
            let bare = format!(r"\{name}");
            let stays = |latex: &str| matches!(typeset(latex, false), Outcome::Source(_));
            if stays(&grouped) && stays(&bare) {
                left.push(*name);
            }
        }
        assert!(
            left.is_empty(),
            "commands KaTeX 0.9 draws still come back as source: {left:?}"
        );
    }

    #[test]
    fn katex_0_9_font_metrics_fix_widths_and_positions() {
        use crate::katex_metrics::{glyph, MathFont, TEXT_EM};

        let math_x = glyph(MathFont::MathItalic, 'x').expect("math italic x");
        assert!(
            (math_x.width - 0.57153).abs() < 1e-4,
            "locked KaTeX 0.9 Math-Italic x width {}",
            math_x.width
        );
        let drawn = scene("x");
        assert!((drawn.width - 2.0 - math_x.width * TEXT_EM).abs() < 0.05);

        let size1 = glyph(MathFont::Size1, '(').expect("size1 paren");
        assert!((size1.height + size1.depth - 1.20001).abs() < 1e-4);

        let plus = glyph(MathFont::Main, '+').unwrap();
        let digit = glyph(MathFont::Main, '1').unwrap();
        let spaced = scene("x+1");
        let mu = 4.0 / 18.0 * TEXT_EM;
        let expect = math_x.width * TEXT_EM + mu + plus.width * TEXT_EM + mu + digit.width * TEXT_EM + 2.0;
        assert!(
            (spaced.width - expect).abs() < 0.08,
            "x+1 width {} expected {expect}",
            spaced.width
        );

        let tight = scene(r"\scriptstyle x+1");
        let script = TEXT_EM * 0.7;
        let tight_expect =
            math_x.width * script + plus.width * script + digit.width * script + 2.0;
        assert!(
            (tight.width - tight_expect).abs() < 0.1,
            "script x+1 drops the bin space: {} vs {tight_expect}",
            tight.width
        );

        let kerned = scene(r"a\kern{1em}b");
        let a = kerned
            .glyphs
            .iter()
            .find(|item| item.source == 'a')
            .unwrap();
        let b = kerned
            .glyphs
            .iter()
            .find(|item| item.source == 'b')
            .unwrap();
        let aw = glyph(MathFont::MathItalic, 'a').unwrap().width * TEXT_EM;
        assert!((b.x - a.x - aw - TEXT_EM).abs() < 0.08);

        let logo = scene(r"\TeX");
        let tee = logo.glyphs.iter().find(|item| item.text == "T").expect("T");
        let eee = logo.glyphs.iter().find(|item| item.text == "E").expect("E");
        let drop = 0.5 * 0.431 * TEXT_EM;
        assert!(
            (eee.y - tee.y - drop).abs() < 0.2,
            "E is lowered half an ex: {} vs {}",
            eee.y,
            tee.y
        );
        assert!(eee.x > tee.x);

        let upright = glyph(MathFont::Main, 'Γ').unwrap().width * TEXT_EM + 2.0;
        let italic = glyph(MathFont::MathItalic, 'Γ').unwrap().width * TEXT_EM + 2.0;
        assert!((scene(r"\Gamma").width - upright).abs() < 0.08);
        assert!((scene(r"\varGamma").width - italic).abs() < 0.08);
        assert!((upright - italic).abs() > 0.05);

        let verb = scene(r"\verb|a b|");
        let awidth = glyph(MathFont::Typewriter, 'a').unwrap().width;
        let bwidth = glyph(MathFont::Typewriter, 'b').unwrap().width;
        let verb_expect = (awidth + 0.525 + bwidth) * TEXT_EM + 2.0;
        assert!(
            (verb.width - verb_expect).abs() < 0.08,
            "verb width {} expected {verb_expect}",
            verb.width
        );
        assert!(verb.glyphs.iter().all(|item| item.text != " "));

        let ruled = scene(r"\rule{1em}{1em}");
        assert!((ruled.width - TEXT_EM - 2.0).abs() < 0.08);
        assert!(ruled.rules.iter().any(|rule| (rule.h - TEXT_EM).abs() < 0.1));

        let choice = scene(r"\mathchoice{D}{T}{S}{SS}");
        assert!(choice.glyphs.iter().any(|item| item.source == 'T'));
        assert!(choice.glyphs.iter().all(|item| item.source != 'D' && item.source != 'S'));

        assert!(matches!(typeset(r"\relax", false), Outcome::Scene(_)));
        let bad_middle = scene(r"\middle|");
        assert!(bad_middle.error);
        assert!(bad_middle.error_text.contains("\\middle"));
        let split = scene(r"\left(a\middle|b\right)");
        assert!(!split.error);
        assert!(split.glyphs.iter().any(|item| item.text == "|"));

        let colon = scene(r"\coloneqq");
        assert!(colon.width > scene("=").width + 2.0);
        let over = scene(r"\overset{a}{=}");
        assert!(over.sup_above);

        let angstrom = scene(r"\AA");
        assert!(angstrom.error);
        assert!(angstrom.error_text.contains("\\r"));
        let text_ring = scene(r"\text{\aa}");
        assert!(!text_ring.error);
        assert!(text_ring.accents >= 1);

        let japanese = scene(r"\text{式}");
        assert!(japanese.glyphs.iter().any(|item| item.text.contains('式')));
        assert!(japanese.glyphs.iter().all(|item| item.family.is_empty()));
    }

    #[test]
    fn japanese_next_to_the_new_commands_stays_text() {
        assert_eq!(
            render(r"式 \(\color{red}{x}\) です", paren()),
            "式 x です"
        );
        assert_eq!(render(r"集合 \(\mathbb{R}\) 上", paren()), "集合 R 上");
        let prepared = prepare(r"式 \(\mathcal{A}\) です", paren());
        assert_eq!(prepared.scenes.len(), 1);
        assert!(prepared.scenes[0]
            .glyphs
            .iter()
            .all(|glyph| !glyph.text.contains('式')));
    }

    #[test]
    fn a_subscript_is_not_handed_to_markdown_as_italic() {
        let prepared = prepare(r"\(x_i\)", paren());
        assert_eq!(prepared.scenes.len(), 1);
        assert!(prepared.scenes[0].sub_below);
        assert!(!prepared.marked.contains('_'));
        let mentions = crate::markdown::Mentions {
            me: "",
            names: &[],
            channels: &[],
            use_real_name: false,
            pattern: "",
            emojis: true,
            at_mentions: false,
        };
        let styled = crate::markdown::to_styled(&prepared.marked, &mentions);
        assert!(!styled.contains('_'));
        assert!(!styled.contains('*'));
    }

    fn scene(latex: &str) -> Scene {
        match typeset(latex, false) {
            Outcome::Scene(scene) => scene,
            Outcome::Source(source) => panic!("expected a scene, got source {source}"),
        }
    }

    fn glyph(scene: &Scene, source: char) -> &Glyph {
        scene
            .glyphs
            .iter()
            .find(|glyph| glyph.source == source)
            .unwrap_or_else(|| panic!("no glyph {source}"))
    }

    fn underline(text: &str) -> String {
        text.chars().flat_map(|ch| [ch, '\u{0332}']).collect()
    }

    #[test]
    fn the_message_row_draws_a_red_error_border() {
        use slint::platform::software_renderer::PremultipliedRgbaColor;
        use slint::{ComponentHandle, ModelRc, VecModel};

        let prepared = prepare(
            r"\(\foo\) \(\frac{a+1}{b}\) \(\hat{x}\) \[\begin{pmatrix} a & b \\ c & d \end{pmatrix}\]",
            paren(),
        );
        let mentions = crate::markdown::Mentions {
            me: "",
            names: &[],
            channels: &[],
            use_real_name: false,
            pattern: "",
            emojis: false,
            at_mentions: false,
        };
        let lines =
            crate::flow::layout_math(&prepared.marked, &prepared.scenes, &mentions, 420.0, &[]);
        let height = crate::flow::height(&lines);
        let msg = crate::Msg {
            plain: "math".into(),
            flow: true,
            flow_height: height,
            lines: ModelRc::new(VecModel::from(crate::view::message_lines(lines, 1.0))),
            body: slint::StyledText::from_plain_text(""),
            ..Default::default()
        };

        let window = crate::offscreen::software_window();
        let width = 900u32;
        let tall = 700u32;
        window.set_size(slint::PhysicalSize::new(width, tall));
        let ui = crate::MessageRowProbe::new().expect("probe");
        ui.set_m0(msg);
        ui.show().expect("show");
        slint::platform::update_timers_and_animations();
        let mut buffer = vec![PremultipliedRgbaColor::default(); (width * tall) as usize];
        for _ in 0..2 {
            window.request_redraw();
            ui.window().request_redraw();
            window.draw_if_needed(|renderer| {
                renderer.render(&mut buffer, width as usize);
            });
        }
        let red = buffer
            .iter()
            .filter(|pixel| {
                pixel.red > 180 && pixel.green < 50 && pixel.blue < 50 && pixel.alpha > 200
            })
            .count();
        assert!(red > 30, "katex-error border pixels: {red}");
    }
}
