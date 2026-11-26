//! Message math from Rocket.Chat 0.74.3 `packages/rocketchat-katex`.
//!
//! `Katex.find_latex` runs before markdown (`callbacks.priority` `HIGH - 1`).
//! `\[ \]` and `\( \)` are on when `Katex_Parenthesis_Syntax` is on (the
//! default). `$$ $$` and `$ $` are on when `Katex_Dollar_Syntax` is on (the
//! default is off). `Katex_Enabled` defaults on. An empty or unclosed span
//! stays in the text. The message body here is the raw `msg`, which is what
//! remains after `escapeHTML` and `unescapeHTML`.
//!
//! Slint has no HTML renderer and the UI font has no math-italic alphabet, so
//! this is not KaTeX's layout. A feasible expression is Unicode the font
//! draws: Greek, the operators listed below, a linear fraction, a square
//! root, and the superscripts ¹²³⁴. Any other script is `^( )` or `_( )`.
//! Environments, matrices, accents, and unknown commands stay the TeX source.
//! Markdown characters in that source are fullwidth so the formatter does not
//! eat them. KaTeX's red `katex-error` string is not reproduced.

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

/// Replace math spans in one message body. Text outside a span is unchanged.
pub fn render(text: &str, syntax: Syntax) -> String {
    if !syntax.enabled || (!syntax.dollar && !syntax.parenthesis) {
        return text.to_string();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(hit) = find_latex(rest, syntax) {
        out.push_str(&rest[..hit.outer_start]);
        let raw = &rest[hit.inner_start..hit.inner_end];
        let body = typeset(raw)
            .filter(|drawn| !drawn.is_empty())
            .unwrap_or_else(|| show_source(raw));
        if hit.display {
            while out.ends_with(' ') {
                out.pop();
            }
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
        }
        out.push_str(&body);
        let mut after = &rest[hit.outer_end..];
        if hit.display {
            after = after.trim_start_matches(' ');
            if !after.is_empty() && !after.starts_with('\n') {
                out.push('\n');
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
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

/// TeX this client does not lay out. Fullwidth stand-ins keep `* _ ~ \` \[ \]`
/// from becoming markdown. The UI font has those fullwidth glyphs.
fn show_source(latex: &str) -> String {
    let mut out = String::new();
    for ch in latex.chars() {
        match ch {
            '_' => out.push('\u{FF3F}'),
            '*' => out.push('\u{FF0A}'),
            '~' => out.push('\u{FF5E}'),
            '`' => out.push('\u{FF40}'),
            '[' => out.push('\u{FF3B}'),
            ']' => out.push('\u{FF3D}'),
            _ => out.push(ch),
        }
    }
    out
}

fn typeset(latex: &str) -> Option<String> {
    let chars: Vec<char> = latex.chars().collect();
    let mut parser = Parser { s: &chars, i: 0 };
    let drawn = parser.sequence()?;
    parser.skip_ws();
    if parser.i != parser.s.len() {
        return None;
    }
    Some(drawn)
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn eof(&self) -> bool {
        self.i >= self.s.len()
    }

    fn skip_ws(&mut self) -> bool {
        let start = self.i;
        while self.peek().is_some_and(|ch| ch.is_whitespace()) {
            self.i += 1;
        }
        self.i > start
    }

    fn sequence(&mut self) -> Option<String> {
        let mut out = String::new();
        loop {
            let spaced = self.skip_ws();
            if self.eof() || self.peek() == Some('}') {
                break;
            }
            if spaced && !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push_str(&self.scripted()?);
        }
        while out.ends_with(' ') {
            out.pop();
        }
        Some(out)
    }

    fn scripted(&mut self) -> Option<String> {
        let mut base = self.atom()?;
        loop {
            if self.peek() == Some('\'') {
                self.i += 1;
                base.push('\u{2032}');
                continue;
            }
            let sup = match self.peek() {
                Some('^') => true,
                Some('_') => false,
                _ => break,
            };
            self.i += 1;
            let exp = self.script_arg()?;
            base = apply_script(&base, &exp, sup);
        }
        Some(base)
    }

    fn script_arg(&mut self) -> Option<String> {
        self.skip_ws();
        let exp = if self.peek() == Some('{') {
            self.group()?
        } else {
            self.atom()?
        };
        if exp.is_empty() {
            None
        } else {
            Some(exp)
        }
    }

    fn group(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() != Some('{') {
            return None;
        }
        self.i += 1;
        let inner = self.sequence()?;
        if self.peek() != Some('}') {
            return None;
        }
        self.i += 1;
        Some(inner)
    }

    fn atom(&mut self) -> Option<String> {
        self.skip_ws();
        match self.peek() {
            Some('{') => self.group(),
            Some('\\') => self.command(),
            Some(ch) if !matches!(ch, '}' | '^' | '_' | '&' | '%') => {
                self.i += 1;
                Some(ch.to_string())
            }
            _ => None,
        }
    }

    fn command(&mut self) -> Option<String> {
        if self.peek() != Some('\\') {
            return None;
        }
        self.i += 1;
        let ch = self.peek()?;
        if !ch.is_ascii_alphabetic() {
            self.i += 1;
            return symbol_char(ch);
        }
        let start = self.i;
        while self.peek().is_some_and(|ch| ch.is_ascii_alphabetic()) {
            self.i += 1;
        }
        let name: String = self.s[start..self.i].iter().collect();
        self.named(&name)
    }

    fn named(&mut self, name: &str) -> Option<String> {
        match name {
            "frac" | "dfrac" | "tfrac" => self.frac(),
            "sqrt" => self.sqrt(),
            "binom" => self.binom(),
            "text" | "textrm" | "mathrm" | "operatorname" | "mathbf" | "textbf" | "textit"
            | "mathit" => self.group(),
            "left" | "right" => self.delimiter(),
            "quad" => Some("  ".into()),
            "qquad" => Some("    ".into()),
            "begin" | "end" | "not" | "hat" | "bar" | "overline" | "vec" | "dot" | "ddot"
            | "tilde" | "widehat" | "widetilde" => None,
            other => command_symbol(other)
                .map(str::to_string)
                .or_else(|| function_name(other).map(str::to_string)),
        }
    }

    fn frac(&mut self) -> Option<String> {
        let num = self.group()?;
        let den = self.group()?;
        if num.is_empty() || den.is_empty() {
            return None;
        }
        let simple =
            |part: &str| part.chars().count() == 1 && !part.contains('/') && !part.contains('(');
        if simple(&num) && simple(&den) {
            Some(format!("{num}/{den}"))
        } else {
            Some(format!("({num})/({den})"))
        }
    }

    fn sqrt(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() == Some('[') {
            return None;
        }
        let body = if self.peek() == Some('{') {
            self.group()?
        } else {
            self.atom()?
        };
        if body.is_empty() {
            return None;
        }
        if body.chars().count() == 1 {
            Some(format!("√{body}"))
        } else {
            Some(format!("√({body})"))
        }
    }

    fn binom(&mut self) -> Option<String> {
        let n = self.group()?;
        let k = self.group()?;
        if n.is_empty() || k.is_empty() {
            return None;
        }
        Some(format!("C({n}, {k})"))
    }

    fn delimiter(&mut self) -> Option<String> {
        self.skip_ws();
        match self.peek() {
            Some('.') => {
                self.i += 1;
                Some(String::new())
            }
            Some('\\') => self.command(),
            Some(ch) => {
                self.i += 1;
                Some(ch.to_string())
            }
            None => None,
        }
    }
}

fn apply_script(base: &str, exp: &str, sup: bool) -> String {
    if sup {
        if let Some(mapped) = superscript(exp) {
            return format!("{base}{mapped}");
        }
        return format!("{base}^({exp})");
    }
    format!("{base}_({exp})")
}

/// Superscripts the UI font draws are only ¹²³⁴. `0` and `5`–`9` are missing,
/// so a mixed exponent such as `10` stays `^(10)`. Subscripts have no glyphs,
/// so they are `_( )`. Variant Greek the font lacks (`vartheta`, `varphi`,
/// `varpi`) uses the primary letter.
fn superscript(exp: &str) -> Option<String> {
    let mut out = String::new();
    for ch in exp.chars() {
        let mapped = match ch {
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            _ => return None,
        };
        out.push(mapped);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn symbol_char(ch: char) -> Option<String> {
    Some(match ch {
        '{' => "{".into(),
        '}' => "}".into(),
        '%' => "%".into(),
        '$' => "$".into(),
        '&' => "&".into(),
        '#' => "#".into(),
        '_' => "_".into(),
        ',' | ':' | ';' | ' ' => " ".into(),
        '!' => String::new(),
        '|' => "‖".into(),
        '\'' => "′".into(),
        _ => return None,
    })
}

fn command_symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" | "varpi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "times" => "×",
        "cdot" => "·",
        "pm" => "±",
        "mp" => "∓",
        "div" => "÷",
        "leq" | "le" => "≤",
        "geq" | "ge" => "≥",
        "neq" | "ne" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "～",
        "ll" => "≪",
        "gg" => "≫",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "supset" => "⊃",
        "subseteq" => "⊆",
        "supseteq" => "⊇",
        "rightarrow" | "to" => "→",
        "leftarrow" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" => "⇒",
        "Leftarrow" => "⇐",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "forall" => "∀",
        "exists" => "∃",
        "neg" | "lnot" => "¬",
        "land" | "wedge" => "∧",
        "lor" | "vee" => "∨",
        "oplus" => "⊕",
        "otimes" => "⊗",
        "bullet" => "•",
        "degree" => "°",
        "prime" => "′",
        "hbar" => "ℏ",
        "ell" => "ℓ",
        "emptyset" | "varnothing" => "∅",
        "angle" => "∠",
        "perp" => "⊥",
        "parallel" => "∥",
        "cap" => "∩",
        "cup" => "∪",
        "langle" => "〈",
        "rangle" => "〉",
        "mid" | "vert" => "∣",
        "Vert" => "‖",
        _ => return None,
    })
}

fn function_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "cot" => "cot",
        "sec" => "sec",
        "csc" => "csc",
        "arcsin" => "arcsin",
        "arccos" => "arccos",
        "arctan" => "arctan",
        "sinh" => "sinh",
        "cosh" => "cosh",
        "tanh" => "tanh",
        "log" => "log",
        "ln" => "ln",
        "exp" => "exp",
        "lim" => "lim",
        "min" => "min",
        "max" => "max",
        "sup" => "sup",
        "inf" => "inf",
        "det" => "det",
        "dim" => "dim",
        "ker" => "ker",
        "gcd" => "gcd",
        "deg" => "deg",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(render(r"\(x^{10}\)", paren()), "x^(10)");
        assert_eq!(render(r"\(x_i\)", paren()), "x_(i)");
        assert_eq!(render(r"\(\frac{a}{b}\)", paren()), "a/b");
        assert_eq!(render(r"\(\frac{a+1}{b}\)", paren()), "(a+1)/(b)");
        assert_eq!(render(r"\(\sqrt{x}\)", paren()), "√x");
        assert_eq!(render(r"\(\sqrt{x+1}\)", paren()), "√(x+1)");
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
    fn layout_outside_the_subset_stays_source() {
        let matrix = render(r"\[\begin{matrix} a & b \end{matrix}\]", paren());
        assert!(matrix.contains("begin"));
        assert!(!matrix.contains('_'));
        assert!(!matrix.contains('['));
        let unknown = render(r"\(\foo_bar\)", paren());
        assert!(unknown.contains("foo"));
        assert!(unknown.contains('\u{FF3F}'));
        assert!(!unknown.contains('_'));
        assert!(render(r"\(\hat{x}\)", paren()).contains("hat"));
        assert!(render(r"\(\sqrt[3]{x}\)", paren()).contains("sqrt"));
        assert!(!render(r"\(\sqrt[3]{x}\)", paren()).contains('['));
    }

    #[test]
    fn styled_output_does_not_turn_a_subscript_into_italic() {
        let drawn = render(r"\(x_i\)", paren());
        let mentions = crate::markdown::Mentions {
            me: "",
            names: &[],
            channels: &[],
            use_real_name: false,
            pattern: "",
            emojis: true,
            at_mentions: false,
        };
        let styled = crate::markdown::to_styled(&drawn, &mentions);
        assert_eq!(styled, r"x\_\(i\)");
        assert!(!styled.contains('*'));
    }
}
