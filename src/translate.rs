//! Translation language catalog and pure helpers for Notch Island.
//!
//! This module intentionally has no external dependencies and no platform
//! APIs. The UI/network layers own persistence and provider calls; everything
//! here is deterministic data or text processing that can be unit-tested in
//! isolation.

/// One selectable translation language.
///
/// `code` is the provider-facing code (ISO 639 where practical, with the
/// variants MyMemory/Google-style providers expect, e.g. `zh-CN`, `jw`).
/// `name` is the display name, `ai_name` is the unambiguous name to put in an
/// AI prompt, `non_latin` marks languages whose usual script is not Latin,
/// and `reading` is the label for a pronunciation/reading line, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    pub ai_name: &'static str,
    pub non_latin: bool,
    pub reading: Option<&'static str>,
}

const fn latin(code: &'static str, name: &'static str) -> Language {
    Language {
        code,
        name,
        ai_name: name,
        non_latin: false,
        reading: None,
    }
}

const fn latin_ai(code: &'static str, name: &'static str, ai_name: &'static str) -> Language {
    Language {
        code,
        name,
        ai_name,
        non_latin: false,
        reading: None,
    }
}

const fn non_latin(code: &'static str, name: &'static str, reading: &'static str) -> Language {
    Language {
        code,
        name,
        ai_name: name,
        non_latin: true,
        reading: Some(reading),
    }
}

const fn non_latin_ai(
    code: &'static str,
    name: &'static str,
    ai_name: &'static str,
    reading: &'static str,
) -> Language {
    Language {
        code,
        name,
        ai_name,
        non_latin: true,
        reading: Some(reading),
    }
}

/// The pseudo-language used for automatic source-language detection.
pub const AUTO_LANGUAGE: Language = Language {
    code: "auto",
    name: "Auto detect",
    ai_name: "Auto detect",
    non_latin: false,
    reading: None,
};

/// All selectable languages (excluding [`AUTO_LANGUAGE`]), alphabetical by
/// display name.
pub const LANGUAGES: &[Language] = &[
    latin("af", "Afrikaans"),
    latin("sq", "Albanian"),
    non_latin("am", "Amharic", "Transliteration"),
    non_latin("ar", "Arabic", "Transliteration"),
    non_latin("hy", "Armenian", "Transliteration"),
    non_latin("as", "Assamese", "Transliteration"),
    latin("az", "Azerbaijani"),
    latin("eu", "Basque"),
    non_latin("be", "Belarusian", "Transliteration"),
    non_latin("bn", "Bengali", "Transliteration"),
    latin("bs", "Bosnian"),
    non_latin("bg", "Bulgarian", "Transliteration"),
    latin("ca", "Catalan"),
    latin("ceb", "Cebuano"),
    non_latin_ai("zh-CN", "Chinese (Simplified)", "Simplified Chinese", "Pinyin"),
    non_latin_ai(
        "zh-TW",
        "Chinese (Traditional)",
        "Traditional Chinese",
        "Pinyin",
    ),
    latin("co", "Corsican"),
    latin("hr", "Croatian"),
    latin("cs", "Czech"),
    latin("da", "Danish"),
    latin("nl", "Dutch"),
    latin("en", "English"),
    latin("eo", "Esperanto"),
    latin("et", "Estonian"),
    latin_ai("fil", "Filipino", "Filipino (Tagalog)"),
    latin("fi", "Finnish"),
    latin("fr", "French"),
    latin_ai("fy", "Frisian", "Western Frisian"),
    latin("gl", "Galician"),
    non_latin("ka", "Georgian", "Transliteration"),
    latin("de", "German"),
    non_latin("el", "Greek", "Transliteration"),
    non_latin("gu", "Gujarati", "Transliteration"),
    latin("ht", "Haitian Creole"),
    latin("ha", "Hausa"),
    latin("haw", "Hawaiian"),
    non_latin("he", "Hebrew", "Transliteration"),
    non_latin("hi", "Hindi", "Transliteration"),
    latin("hmn", "Hmong"),
    latin("hu", "Hungarian"),
    latin("is", "Icelandic"),
    latin("ig", "Igbo"),
    latin("id", "Indonesian"),
    latin("ga", "Irish"),
    latin("it", "Italian"),
    non_latin("ja", "Japanese", "Romaji"),
    latin("jw", "Javanese"),
    non_latin("kn", "Kannada", "Transliteration"),
    non_latin("kk", "Kazakh", "Transliteration"),
    non_latin("km", "Khmer", "Transliteration"),
    latin("rw", "Kinyarwanda"),
    non_latin("ko", "Korean", "Romanization"),
    latin("ku", "Kurdish (Kurmanji)"),
    non_latin("ckb", "Kurdish (Sorani)", "Transliteration"),
    non_latin("ky", "Kyrgyz", "Transliteration"),
    non_latin("lo", "Lao", "Transliteration"),
    latin("la", "Latin"),
    latin("lv", "Latvian"),
    latin("lt", "Lithuanian"),
    latin("lb", "Luxembourgish"),
    non_latin("mk", "Macedonian", "Transliteration"),
    latin("mg", "Malagasy"),
    latin("ms", "Malay"),
    non_latin("ml", "Malayalam", "Transliteration"),
    latin("mt", "Maltese"),
    latin("mi", "Maori"),
    non_latin("mr", "Marathi", "Transliteration"),
    non_latin("mn", "Mongolian", "Transliteration"),
    non_latin_ai("my", "Myanmar", "Burmese (Myanmar)", "Transliteration"),
    non_latin("ne", "Nepali", "Transliteration"),
    latin("no", "Norwegian"),
    non_latin_ai("or", "Odia", "Odia (Oriya)", "Transliteration"),
    non_latin("ps", "Pashto", "Transliteration"),
    non_latin_ai("fa", "Persian", "Persian (Farsi)", "Transliteration"),
    latin("pl", "Polish"),
    latin("pt", "Portuguese"),
    non_latin("pa", "Punjabi", "Transliteration"),
    latin("ro", "Romanian"),
    non_latin("ru", "Russian", "Transliteration"),
    latin("sm", "Samoan"),
    non_latin("sa", "Sanskrit", "Transliteration"),
    latin("gd", "Scottish Gaelic"),
    non_latin("sr", "Serbian", "Transliteration"),
    latin("st", "Sesotho"),
    latin("sn", "Shona"),
    non_latin("sd", "Sindhi", "Transliteration"),
    non_latin("si", "Sinhala", "Transliteration"),
    latin("sk", "Slovak"),
    latin("sl", "Slovenian"),
    latin("so", "Somali"),
    latin("es", "Spanish"),
    latin("su", "Sundanese"),
    latin("sw", "Swahili"),
    latin("sv", "Swedish"),
    non_latin("tg", "Tajik", "Transliteration"),
    non_latin("ta", "Tamil", "Transliteration"),
    non_latin("tt", "Tatar", "Transliteration"),
    non_latin("te", "Telugu", "Transliteration"),
    non_latin("th", "Thai", "Transliteration"),
    latin("tr", "Turkish"),
    latin("tk", "Turkmen"),
    non_latin("uk", "Ukrainian", "Transliteration"),
    non_latin("ur", "Urdu", "Transliteration"),
    non_latin("ug", "Uyghur", "Transliteration"),
    latin("uz", "Uzbek"),
    latin("vi", "Vietnamese"),
    latin("cy", "Welsh"),
    latin("xh", "Xhosa"),
    non_latin("yi", "Yiddish", "Transliteration"),
    latin("yo", "Yoruba"),
    latin("zu", "Zulu"),
];

/// Look up a language by provider code, case-insensitively.
///
/// Resolves `"auto"`, the legacy `"zh"` (Simplified Chinese), `"tl"`
/// (Filipino), and a few other historical aliases (`iw`, `in`, `jv`,
/// `zh-Hans`, `zh-Hant`).
pub fn language(code: &str) -> Option<&'static Language> {
    let code = code.trim();
    if code.eq_ignore_ascii_case(AUTO_LANGUAGE.code) {
        return Some(&AUTO_LANGUAGE);
    }
    let canonical = match code.to_ascii_lowercase().as_str() {
        "zh" | "zh-hans" | "zh_cn" => "zh-CN",
        "zh-hant" | "zh_tw" => "zh-TW",
        "tl" => "fil",
        "iw" => "he",
        "in" => "id",
        "jv" => "jw",
        _ => code,
    };
    LANGUAGES
        .iter()
        .find(|lang| lang.code.eq_ignore_ascii_case(canonical))
}

/// Look up a language by display/AI name, case-insensitively.
///
/// Also resolves common aliases such as `Chinese`/`Mandarin` (Simplified),
/// `Tagalog` (Filipino), `Burmese`, `Farsi`, and `Oriya`.
pub fn language_by_name(name: &str) -> Option<&'static Language> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("auto") || name.eq_ignore_ascii_case(AUTO_LANGUAGE.name) {
        return Some(&AUTO_LANGUAGE);
    }
    let alias_code = match name.to_ascii_lowercase().as_str() {
        "chinese" | "mandarin" | "simplified chinese" | "chinese simplified" => Some("zh-CN"),
        "traditional chinese" | "chinese traditional" => Some("zh-TW"),
        "tagalog" => Some("fil"),
        "burmese" => Some("my"),
        "farsi" => Some("fa"),
        "oriya" => Some("or"),
        "kurdish" => Some("ku"),
        "western frisian" => Some("fy"),
        "bahasa indonesia" => Some("id"),
        "bahasa melayu" => Some("ms"),
        _ => None,
    };
    if let Some(code) = alias_code {
        return language(code);
    }
    LANGUAGES.iter().find(|lang| {
        lang.name.eq_ignore_ascii_case(name) || lang.ai_name.eq_ignore_ascii_case(name)
    })
}

/// Map an index from the old fixed 8-language list to a modern code.
///
/// Old order: Indonesian, English, Arabic, Japanese, Korean, Chinese
/// (Simplified), Spanish, French. Out-of-range indexes fall back to
/// Indonesian, matching the old default.
pub fn legacy_language_code(index: usize) -> &'static str {
    const LEGACY: [&str; 8] = ["id", "en", "ar", "ja", "ko", "zh-CN", "es", "fr"];
    LEGACY.get(index).copied().unwrap_or("id")
}

/// Languages matching `query` (substring of name, code, or AI name,
/// case-insensitive), in catalog (alphabetical) order.
///
/// An empty query returns everything. When `include_auto` is set, Auto detect
/// comes first for an empty query and is included when it matches a query.
pub fn filter_languages(query: &str, include_auto: bool) -> Vec<&'static Language> {
    let query = query.trim().to_lowercase();
    let mut out = Vec::new();
    if include_auto
        && (query.is_empty()
            || AUTO_LANGUAGE.name.to_lowercase().contains(&query)
            || AUTO_LANGUAGE.code.contains(&query))
    {
        out.push(&AUTO_LANGUAGE);
    }
    for lang in LANGUAGES {
        if query.is_empty()
            || lang.name.to_lowercase().contains(&query)
            || lang.code.to_lowercase().contains(&query)
            || lang.ai_name.to_lowercase().contains(&query)
        {
            out.push(lang);
        }
    }
    out
}

/// Record `code` as the most recently used language.
///
/// Keeps at most 6 entries, newest first, deduplicated, stored as canonical
/// codes. Auto-detect and unknown codes are ignored (and pruned if already
/// present, so a stale persisted list heals itself).
pub fn push_recent(recent: &mut Vec<String>, code: &str) {
    let Some(lang) = language(code) else {
        return;
    };
    if lang.code == AUTO_LANGUAGE.code {
        return;
    }
    let mut next: Vec<String> = Vec::with_capacity(6);
    next.push(lang.code.to_string());
    for existing in recent.iter() {
        if next.len() >= 6 {
            break;
        }
        if let Some(existing) = language(existing) {
            if existing.code != AUTO_LANGUAGE.code
                && !next.iter().any(|kept| kept == existing.code)
            {
                next.push(existing.code.to_string());
            }
        }
    }
    *recent = next;
}

/// Swap source and target language codes.
///
/// When the source is `auto`, the detected language becomes the new target
/// and the old target becomes the source; without a valid detected language
/// that swap is impossible and this returns `None`. Identical codes return
/// the same pair. Unknown codes return `None`. Returned codes are canonical.
pub fn swap_codes(
    from: &str,
    to: &str,
    detected: Option<&str>,
) -> Option<(String, String)> {
    let from = language(from)?;
    let to = language(to)?;
    if from.code == AUTO_LANGUAGE.code {
        if to.code == AUTO_LANGUAGE.code {
            return Some((from.code.to_string(), to.code.to_string()));
        }
        let detected = language(detected?)?;
        if detected.code == AUTO_LANGUAGE.code {
            return None;
        }
        return Some((to.code.to_string(), detected.code.to_string()));
    }
    if from.code == to.code {
        return Some((from.code.to_string(), to.code.to_string()));
    }
    Some((to.code.to_string(), from.code.to_string()))
}

/// A parsed translation result, from an AI provider or assembled locally.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranslateOutcome {
    pub translation: String,
    /// Reading/pronunciation of the translation (romaji, pinyin, ...).
    pub reading: Option<String>,
    /// Reading/pronunciation of the source text, when provided.
    pub source_reading: Option<String>,
    /// Detected source language code (canonicalized when recognizable).
    pub detected_language: Option<String>,
    /// Japanese kana rendering of the translation, when provided.
    pub kana: Option<String>,
    /// Simplified-Chinese rendering, when provided.
    pub simplified: Option<String>,
    /// Traditional-Chinese rendering, when provided.
    pub traditional: Option<String>,
}

// ---------------------------------------------------------------------------
// AI response parsing
// ---------------------------------------------------------------------------

enum JsonValue {
    Str(String),
    Other,
}

/// A small, forgiving JSON-object reader: enough for flat AI responses with
/// string/null values, tolerant of single quotes, unquoted keys, trailing
/// commas, and literal newlines inside strings.
struct JsonParser {
    chars: Vec<char>,
    pos: usize,
}

impl JsonParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, want: char) -> Option<()> {
        self.skip_ws();
        if self.bump() == Some(want) {
            Some(())
        } else {
            None
        }
    }

    fn parse_hex4(&mut self) -> Option<u32> {
        let mut value: u32 = 0;
        for _ in 0..4 {
            let digit = self.bump()?.to_digit(16)?;
            value = value * 16 + digit;
        }
        Some(value)
    }

    fn parse_unicode_escape(&mut self) -> Option<char> {
        // The `\u` has already been consumed.
        let first = self.parse_hex4()?;
        if (0xD800..0xDC00).contains(&first) {
            // High surrogate: try to pair with a following `\uXXXX` low one.
            let saved = self.pos;
            if self.bump() == Some('\\') && self.bump() == Some('u') {
                if let Some(second) = self.parse_hex4() {
                    if (0xDC00..0xE000).contains(&second) {
                        let combined =
                            0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                        return char::from_u32(combined).or(Some('\u{FFFD}'));
                    }
                }
            }
            self.pos = saved;
            return Some('\u{FFFD}');
        }
        if (0xDC00..0xE000).contains(&first) {
            return Some('\u{FFFD}');
        }
        char::from_u32(first).or(Some('\u{FFFD}'))
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        let quote = self.bump()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let mut out = String::new();
        loop {
            let c = self.bump()?;
            match c {
                c if c == quote => return Some(out),
                '\\' => {
                    let esc = self.bump()?;
                    match esc {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000C}'),
                        'u' => out.push(self.parse_unicode_escape()?),
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
    }

    fn parse_key(&mut self) -> Option<String> {
        self.skip_ws();
        if matches!(self.peek(), Some('"') | Some('\'')) {
            return self.parse_string();
        }
        let start = self.pos;
        while matches!(
            self.peek(),
            Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '$'
        ) {
            self.pos += 1;
        }
        if self.pos == start {
            None
        } else {
            Some(self.chars[start..self.pos].iter().collect())
        }
    }

    fn parse_value(&mut self) -> Option<JsonValue> {
        self.skip_ws();
        match self.peek()? {
            '"' | '\'' => self.parse_string().map(JsonValue::Str),
            '{' => self.parse_object().map(|_| JsonValue::Other),
            '[' => {
                self.bump();
                self.skip_ws();
                if self.peek() == Some(']') {
                    self.bump();
                    return Some(JsonValue::Other);
                }
                loop {
                    self.parse_value()?;
                    self.skip_ws();
                    match self.bump()? {
                        ',' => {
                            self.skip_ws();
                            if self.peek() == Some(']') {
                                self.bump();
                                return Some(JsonValue::Other);
                            }
                        }
                        ']' => return Some(JsonValue::Other),
                        _ => return None,
                    }
                }
            }
            _ => {
                // Number, true, false, or null: consume the bare token.
                let start = self.pos;
                while matches!(
                    self.peek(),
                    Some(c) if c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.')
                ) {
                    self.pos += 1;
                }
                if self.pos == start {
                    None
                } else {
                    Some(JsonValue::Other)
                }
            }
        }
    }

    /// Parse an object into (key, string-value-if-any) pairs.
    fn parse_object(&mut self) -> Option<Vec<(String, Option<String>)>> {
        self.expect('{')?;
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.bump();
            return Some(pairs);
        }
        loop {
            let key = self.parse_key()?;
            self.expect(':')?;
            let value = match self.parse_value()? {
                JsonValue::Str(s) => Some(s),
                JsonValue::Other => None,
            };
            pairs.push((key, value));
            self.skip_ws();
            match self.bump()? {
                ',' => {
                    self.skip_ws();
                    if self.peek() == Some('}') {
                        self.bump();
                        return Some(pairs);
                    }
                }
                '}' => return Some(pairs),
                _ => return None,
            }
        }
    }
}

const KNOWN_KEYS: [&str; 11] = [
    "translation",
    "reading",
    "source_reading",
    "sourceReading",
    "detected_language",
    "detectedLanguage",
    "detected",
    "kana",
    "simplified",
    "traditional",
    "romanization",
];

fn clean_optional(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty()
        || value.eq_ignore_ascii_case("null")
        || value.eq_ignore_ascii_case("none")
        || value.eq_ignore_ascii_case("n/a")
    {
        None
    } else {
        Some(value.to_string())
    }
}

fn outcome_from_pairs(pairs: &[(String, Option<String>)]) -> Option<TranslateOutcome> {
    let get = |keys: &[&str]| -> Option<&str> {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| keys.contains(&key.as_str()))
            .and_then(|(_, value)| value.as_deref())
    };
    let translation = get(&["translation"])?.trim();
    if translation.is_empty() {
        return None;
    }
    let detected_language = clean_optional(get(&[
        "detected_language",
        "detectedLanguage",
        "detected",
    ]))
    .map(|detected| {
        language(&detected)
            .or_else(|| language_by_name(&detected))
            .map(|lang| lang.code.to_string())
            .unwrap_or(detected)
    });
    Some(TranslateOutcome {
        translation: translation.to_string(),
        reading: clean_optional(get(&["reading", "romanization"])),
        source_reading: clean_optional(get(&["source_reading", "sourceReading"])),
        detected_language,
        kana: clean_optional(get(&["kana"])),
        simplified: clean_optional(get(&["simplified"])),
        traditional: clean_optional(get(&["traditional"])),
    })
}

/// Parse an AI translation response.
///
/// Accepts a structured JSON object with `translation`, `reading`,
/// `source_reading`, `detected_language`, `kana`, `simplified`, and
/// `traditional` keys, possibly fenced in a code block or surrounded by
/// prose. If there is no JSON object at all, the trimmed response is treated
/// as a plain-text translation. A response that looks like JSON but has no
/// usable `translation` is an error — raw JSON is never returned as the
/// translation.
pub fn parse_ai_translation(raw: &str) -> Result<TranslateOutcome, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty translation response".to_string());
    }

    let chars: Vec<char> = raw.chars().collect();
    let mut saw_known_key = false;
    for start in 0..chars.len() {
        if chars[start] != '{' {
            continue;
        }
        let mut parser = JsonParser {
            chars: chars.clone(),
            pos: start,
        };
        if let Some(pairs) = parser.parse_object() {
            if pairs
                .iter()
                .any(|(key, _)| KNOWN_KEYS.contains(&key.as_str()))
            {
                saw_known_key = true;
            }
            if let Some(outcome) = outcome_from_pairs(&pairs) {
                return Ok(outcome);
            }
        }
    }

    let looks_like_json = saw_known_key
        || trimmed.starts_with('{')
        || trimmed.starts_with("```")
        || trimmed.contains("\"translation\"")
        || trimmed.contains("'translation'");
    if looks_like_json {
        // A fenced block whose contents are plain text is still usable.
        if let Some(inner) = strip_code_fence(trimmed) {
            let inner = inner.trim();
            if !inner.is_empty() && !inner.starts_with('{') && !saw_known_key {
                return Ok(TranslateOutcome {
                    translation: inner.to_string(),
                    ..Default::default()
                });
            }
        }
        return Err("AI response JSON has no usable \"translation\"".to_string());
    }

    Ok(TranslateOutcome {
        translation: trimmed.to_string(),
        ..Default::default()
    })
}

fn strip_code_fence(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("```")?;
    let body_start = rest.find('\n')? + 1;
    let body = &rest[body_start..];
    let body_end = body.rfind("```")?;
    Some(&body[..body_end])
}

// ---------------------------------------------------------------------------
// Local readings (deterministic transliteration)
// ---------------------------------------------------------------------------

fn is_latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic()
        || ('\u{00C0}'..='\u{024F}').contains(&c)
        || ('\u{1E00}'..='\u{1EFF}').contains(&c)
}

/// True for alphabetic characters outside Latin script: if one survives a
/// converter unconverted, the reading would be misleading, so callers bail.
fn is_unconverted_letter(c: char) -> bool {
    c.is_alphabetic() && !is_latin_letter(c)
}

/// Deterministic local reading for scripts where a letter-level
/// transliteration is feasible: Japanese kana (romaji), Korean Hangul
/// (Revised-Romanization-like), Cyrillic, and Greek.
///
/// Spaces, punctuation, digits, and Latin text are preserved. Returns `None`
/// for other languages (Chinese, Arabic, Hindi, Thai, Hebrew, ...), when
/// there is nothing convertible, and when unconvertible characters remain
/// (for example kanji in Japanese text, which needs a dictionary).
pub fn local_reading(text: &str, code: &str) -> Option<String> {
    let canonical = match language(code).or_else(|| language_by_name(code)) {
        Some(lang) => lang.code,
        None => match code.trim().to_ascii_lowercase().as_str() {
            "jp" | "jpn" => "ja",
            "kor" => "ko",
            "gr" | "ell" | "gre" => "el",
            _ => return None,
        },
    };
    match canonical {
        "ja" => japanese_reading(text),
        "ko" => korean_reading(text),
        "el" => greek_reading(text),
        "ru" | "uk" | "bg" | "sr" | "mk" | "be" | "kk" | "ky" | "mn" | "tg" | "tt" => {
            cyrillic_reading(text, canonical)
        }
        _ => None,
    }
}

// --- Japanese kana ----------------------------------------------------------

/// Normalize a kana character to its hiragana form, if it is kana at all.
fn normalize_kana(c: char) -> Option<char> {
    match c {
        '\u{3041}'..='\u{3096}' => Some(c),
        // Katakana ァ..ヶ sits exactly 0x60 above hiragana ぁ..ゖ.
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60),
        // Halfwidth katakana ｦ..ﾝ.
        '\u{FF66}'..='\u{FF9D}' => {
            const HALF: &str = "ｦｧｨｩｪｫｬｭｮｯｰｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝ";
            const FULL: &str = "ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";
            let index = HALF.chars().position(|h| h == c)?;
            let full = FULL.chars().nth(index)?;
            if full == 'ー' {
                Some('ー')
            } else {
                normalize_kana(full)
            }
        }
        _ => None,
    }
}

fn kana_base(c: char) -> Option<&'static str> {
    Some(match c {
        'あ' => "a",
        'い' => "i",
        'う' => "u",
        'え' => "e",
        'お' => "o",
        'か' => "ka",
        'き' => "ki",
        'く' => "ku",
        'け' => "ke",
        'こ' => "ko",
        'が' => "ga",
        'ぎ' => "gi",
        'ぐ' => "gu",
        'げ' => "ge",
        'ご' => "go",
        'さ' => "sa",
        'し' => "shi",
        'す' => "su",
        'せ' => "se",
        'そ' => "so",
        'ざ' => "za",
        'じ' => "ji",
        'ず' => "zu",
        'ぜ' => "ze",
        'ぞ' => "zo",
        'た' => "ta",
        'ち' => "chi",
        'つ' => "tsu",
        'て' => "te",
        'と' => "to",
        'だ' => "da",
        'ぢ' => "ji",
        'づ' => "zu",
        'で' => "de",
        'ど' => "do",
        'な' => "na",
        'に' => "ni",
        'ぬ' => "nu",
        'ね' => "ne",
        'の' => "no",
        'は' => "ha",
        'ひ' => "hi",
        'ふ' => "fu",
        'へ' => "he",
        'ほ' => "ho",
        'ば' => "ba",
        'び' => "bi",
        'ぶ' => "bu",
        'べ' => "be",
        'ぼ' => "bo",
        'ぱ' => "pa",
        'ぴ' => "pi",
        'ぷ' => "pu",
        'ぺ' => "pe",
        'ぽ' => "po",
        'ま' => "ma",
        'み' => "mi",
        'む' => "mu",
        'め' => "me",
        'も' => "mo",
        'や' => "ya",
        'ゆ' => "yu",
        'よ' => "yo",
        'ら' => "ra",
        'り' => "ri",
        'る' => "ru",
        'れ' => "re",
        'ろ' => "ro",
        'わ' => "wa",
        'ゐ' => "wi",
        'ゑ' => "we",
        'を' => "wo",
        'ぁ' => "a",
        'ぃ' => "i",
        'ぅ' => "u",
        'ぇ' => "e",
        'ぉ' => "o",
        'ゃ' => "ya",
        'ゅ' => "yu",
        'ょ' => "yo",
        'ゎ' => "wa",
        'ゕ' => "ka",
        'ゖ' => "ke",
        'ゔ' => "vu",
        _ => return None,
    })
}

/// Romaji for a kana plus a following small kana (digraph), if they combine.
fn kana_combo(base: char, base_romaji: &str, small: char) -> Option<String> {
    let small_vowel = match small {
        'ぁ' => Some("a"),
        'ぃ' => Some("i"),
        'ぅ' => Some("u"),
        'ぇ' => Some("e"),
        'ぉ' => Some("o"),
        _ => None,
    };
    if let Some(vowel) = small_vowel {
        return match base {
            'ふ' => Some(format!("f{vowel}")),
            'ゔ' => Some(format!("v{vowel}")),
            'う' => Some(format!("w{vowel}")),
            'つ' => Some(format!("ts{vowel}")),
            'く' => Some(format!("kw{vowel}")),
            'ぐ' => Some(format!("gw{vowel}")),
            'し' if small == 'ぇ' => Some("she".to_string()),
            'ち' if small == 'ぇ' => Some("che".to_string()),
            'じ' | 'ぢ' if small == 'ぇ' => Some("je".to_string()),
            'て' if small == 'ぃ' => Some("ti".to_string()),
            'で' if small == 'ぃ' => Some("di".to_string()),
            'と' if small == 'ぅ' => Some("tu".to_string()),
            'ど' if small == 'ぅ' => Some("du".to_string()),
            'す' if small == 'ぃ' => Some("si".to_string()),
            'ず' if small == 'ぃ' => Some("zi".to_string()),
            'い' if small == 'ぇ' => Some("ye".to_string()),
            // i-column + small ぇ: きぇ kye, にぇ nye, ひぇ hye, ...
            _ if small == 'ぇ' && base_romaji.ends_with('i') => {
                Some(format!("{}ye", &base_romaji[..base_romaji.len() - 1]))
            }
            _ => None,
        };
    }
    let glide = match small {
        'ゃ' => "ya",
        'ゅ' => "yu",
        'ょ' => "yo",
        _ => return None,
    };
    if base == 'ふ' {
        return Some(format!("f{glide}"));
    }
    if base == 'ゔ' {
        return Some(format!("v{glide}"));
    }
    if base == 'て' || base == 'で' {
        // てゃ tya, でゅ dyu, ...
        let stem = if base == 'て' { "t" } else { "d" };
        return Some(format!("{stem}{glide}"));
    }
    if !base_romaji.ends_with('i') || base == 'い' {
        return None;
    }
    let stem = match base_romaji {
        "shi" => "sh",
        "chi" => "ch",
        "ji" => "j",
        other => &other[..other.len() - 1],
    };
    if matches!(stem, "sh" | "ch" | "j") {
        // sha / cha / ja rather than shya / chya / jya.
        Some(format!("{stem}{}", &glide[1..]))
    } else {
        Some(format!("{stem}{glide}"))
    }
}

/// Romaji and consumed-char count for the kana unit starting at `index`
/// (excluding small-っ, ん, and ー, which the caller handles with context).
fn kana_unit(chars: &[char], index: usize) -> Option<(String, usize)> {
    let base = normalize_kana(*chars.get(index)?)?;
    let base_romaji = kana_base(base)?;
    if let Some(next) = chars.get(index + 1).and_then(|c| normalize_kana(*c)) {
        if let Some(combo) = kana_combo(base, base_romaji, next) {
            return Some((combo, 2));
        }
    }
    Some((base_romaji.to_string(), 1))
}

fn japanese_reading(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut converted = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == 'ー' || normalize_kana(c) == Some('ー') {
            // Long-vowel mark: lengthen the previous vowel (macron).
            let last = out.pop()?;
            let long = match last {
                'a' => 'ā',
                'i' => 'ī',
                'u' => 'ū',
                'e' => 'ē',
                'o' => 'ō',
                'ā' | 'ī' | 'ū' | 'ē' | 'ō' => last,
                _ => return None,
            };
            out.push(long);
            converted = true;
            i += 1;
            continue;
        }
        if let Some(kana) = normalize_kana(c) {
            match kana {
                'っ' => {
                    // Small tsu doubles the following consonant.
                    match kana_unit(&chars, i + 1) {
                        Some((next, _)) if !next.starts_with(['a', 'i', 'u', 'e', 'o']) => {
                            if next.starts_with("ch") || next.starts_with("ts") {
                                out.push('t');
                            } else {
                                out.push(next.chars().next()?);
                            }
                        }
                        _ => out.push('\''),
                    }
                    converted = true;
                    i += 1;
                }
                'ん' => {
                    // ん assimilates: m before b/p/m, n' before vowels/y.
                    let next = kana_unit(&chars, i + 1).map(|(romaji, _)| romaji);
                    match next.as_deref() {
                        Some(n) if n.starts_with(['b', 'p', 'm']) => out.push('m'),
                        Some(n) if n.starts_with(['a', 'i', 'u', 'e', 'o', 'y']) => {
                            out.push_str("n'")
                        }
                        _ => out.push('n'),
                    }
                    converted = true;
                    i += 1;
                }
                _ => {
                    let (romaji, consumed) = kana_unit(&chars, i)?;
                    out.push_str(&romaji);
                    converted = true;
                    i += consumed;
                }
            }
            continue;
        }
        match c {
            '。' => out.push('.'),
            '、' => out.push(','),
            // Fullwidth ASCII folds back to plain ASCII.
            '\u{FF01}'..='\u{FF5E}' => {
                out.push(char::from_u32(c as u32 - 0xFEE0)?);
            }
            _ if is_unconverted_letter(c) => return None,
            _ => out.push(c),
        }
        i += 1;
    }
    if converted && out.chars().any(|c| c.is_alphabetic()) {
        Some(out)
    } else {
        None
    }
}

// --- Korean Hangul ----------------------------------------------------------

const HANGUL_INITIAL: [&str; 19] = [
    "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t",
    "p", "h",
];
fn hangul_medial(index: usize) -> &'static str {
    // ㅏ ㅐ ㅑ ㅒ ㅓ ㅔ ㅕ ㅖ ㅗ ㅘ ㅙ ㅚ ㅛ ㅜ ㅝ ㅞ ㅟ ㅠ ㅡ ㅢ ㅣ
    const MEDIAL: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo",
        "we", "wi", "yu", "eu", "ui", "i",
    ];
    MEDIAL[index]
}

const HANGUL_FINAL: [&str; 28] = [
    "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p",
    "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
];

/// When a final consonant is followed by a vowel-initial syllable, part of
/// it liaises onto the next syllable (한국어 hangugeo). Returns the part that
/// stays and the part carried over, if liaison applies.
fn hangul_final_liaison(final_index: usize) -> Option<(&'static str, &'static str)> {
    Some(match final_index {
        1 => ("", "g"),    // ㄱ
        2 => ("", "kk"),   // ㄲ
        3 => ("k", "s"),   // ㄳ
        4 => ("", "n"),    // ㄴ
        5 => ("n", "j"),   // ㄵ
        6 => ("n", ""),    // ㄶ
        7 => ("", "d"),    // ㄷ
        8 => ("", "r"),    // ㄹ
        9 => ("l", "g"),   // ㄺ
        10 => ("l", "m"),  // ㄻ
        11 => ("l", "b"),  // ㄼ
        12 => ("l", "s"),  // ㄽ
        13 => ("l", "t"),  // ㄾ
        14 => ("l", "p"),  // ㄿ
        15 => ("l", ""),   // ㅀ
        16 => ("", "m"),   // ㅁ
        17 => ("", "b"),   // ㅂ
        18 => ("p", "s"),  // ㅄ
        19 => ("", "s"),   // ㅅ
        20 => ("", "ss"),  // ㅆ
        22 => ("", "j"),   // ㅈ
        23 => ("", "ch"),  // ㅊ
        24 => ("", "k"),   // ㅋ
        25 => ("", "t"),   // ㅌ
        26 => ("", "p"),   // ㅍ
        27 => ("", ""),    // ㅎ drops before a vowel
        _ => return None,  // ㅇ (21) stays as ng
    })
}

fn hangul_syllable_parts(c: char) -> Option<(usize, usize, usize)> {
    let code = c as u32;
    if !(0xAC00..=0xD7A3).contains(&code) {
        return None;
    }
    let offset = (code - 0xAC00) as usize;
    Some((offset / 588, (offset % 588) / 28, offset % 28))
}

fn korean_reading(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut converted = false;
    let mut carry: Option<&'static str> = None;
    for (i, &c) in chars.iter().enumerate() {
        if let Some((initial, medial, final_index)) = hangul_syllable_parts(c) {
            match carry.take() {
                Some(carried) => out.push_str(carried),
                None => out.push_str(HANGUL_INITIAL[initial]),
            }
            out.push_str(hangul_medial(medial));
            let next_initial = chars
                .get(i + 1)
                .and_then(|next| hangul_syllable_parts(*next))
                .map(|(next_initial, _, _)| next_initial);
            // Nasalization before ㄴ/ㅁ: 감사합니다 gamsahamnida.
            let nasalized = match (final_index, next_initial) {
                (1 | 2 | 3 | 9 | 24, Some(2 | 6)) => Some("ng"),
                (17 | 18 | 26, Some(2 | 6)) => Some("m"),
                (7 | 19 | 20 | 22 | 23 | 25 | 27, Some(2 | 6)) => Some("n"),
                _ => None,
            };
            if let Some(nasal) = nasalized {
                out.push_str(nasal);
            } else if next_initial == Some(11) {
                if let Some((stay, carried)) = hangul_final_liaison(final_index) {
                    out.push_str(stay);
                    carry = Some(carried);
                } else {
                    out.push_str(HANGUL_FINAL[final_index]);
                }
            } else {
                out.push_str(HANGUL_FINAL[final_index]);
            }
            converted = true;
            continue;
        }
        carry = None;
        // Standalone jamo (compatibility and conjoining blocks).
        let jamo: Option<&str> = match c {
            'ㄱ' => Some("g"),
            'ㄲ' => Some("kk"),
            'ㄴ' => Some("n"),
            'ㄷ' => Some("d"),
            'ㄸ' => Some("tt"),
            'ㄹ' => Some("r"),
            'ㅁ' => Some("m"),
            'ㅂ' => Some("b"),
            'ㅃ' => Some("pp"),
            'ㅅ' => Some("s"),
            'ㅆ' => Some("ss"),
            'ㅇ' => Some("ng"),
            'ㅈ' => Some("j"),
            'ㅉ' => Some("jj"),
            'ㅊ' => Some("ch"),
            'ㅋ' => Some("k"),
            'ㅌ' => Some("t"),
            'ㅍ' => Some("p"),
            'ㅎ' => Some("h"),
            'ㅏ' => Some("a"),
            'ㅐ' => Some("ae"),
            'ㅑ' => Some("ya"),
            'ㅒ' => Some("yae"),
            'ㅓ' => Some("eo"),
            'ㅔ' => Some("e"),
            'ㅕ' => Some("yeo"),
            'ㅖ' => Some("ye"),
            'ㅗ' => Some("o"),
            'ㅛ' => Some("yo"),
            'ㅜ' => Some("u"),
            'ㅠ' => Some("yu"),
            'ㅡ' => Some("eu"),
            'ㅢ' => Some("ui"),
            'ㅣ' => Some("i"),
            '\u{1100}'..='\u{1112}' => Some(HANGUL_INITIAL[(c as u32 - 0x1100) as usize]),
            '\u{1161}'..='\u{1175}' => Some(hangul_medial((c as u32 - 0x1161) as usize)),
            '\u{11A8}'..='\u{11C2}' => Some(HANGUL_FINAL[(c as u32 - 0x11A8 + 1) as usize]),
            _ => None,
        };
        if let Some(roman) = jamo {
            out.push_str(roman);
            converted = true;
        } else if is_unconverted_letter(c) {
            return None;
        } else {
            out.push(c);
        }
    }
    if converted && out.chars().any(|c| c.is_alphabetic()) {
        Some(out)
    } else {
        None
    }
}

// --- Cyrillic ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum CyrillicPrev {
    Boundary,
    Vowel,
    Consonant,
    Sign,
}

fn cyrillic_letter(lower: char, code: &str, prev: CyrillicPrev) -> Option<&'static str> {
    Some(match lower {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => {
            if code == "uk" || code == "be" {
                "h"
            } else {
                "g"
            }
        }
        'ґ' => "g",
        'д' => "d",
        'е' => {
            if code == "uk" || prev == CyrillicPrev::Consonant {
                "e"
            } else {
                "ye"
            }
        }
        'є' => "ye",
        'ё' => "yo",
        'ж' => "zh",
        'з' => "z",
        'и' => {
            if code == "uk" {
                "y"
            } else {
                "i"
            }
        }
        'і' => "i",
        'ї' => "yi",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ў' => "w",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' => {
            if code == "bg" {
                "a"
            } else {
                ""
            }
        }
        'ы' => "y",
        'ь' => "",
        'э' => "e",
        'ю' => "yu",
        'я' => "ya",
        // Serbian / Macedonian
        'ђ' => "dj",
        'ћ' => "ć",
        'џ' => "dž",
        'љ' => "lj",
        'њ' => "nj",
        'ѕ' => "dz",
        'ѓ' => "gj",
        'ќ' => "kj",
        // Kazakh / Mongolian / Tajik / Tatar extras
        'ә' => "ä",
        'ғ' => "gh",
        'қ' => "q",
        'ң' => "ng",
        'ө' => "ö",
        'ұ' => "u",
        'ү' => "ü",
        'һ' => "h",
        'ӣ' => "i",
        'ӯ' => "u",
        'ҳ' => "h",
        'ҷ' => "j",
        'җ' => "j",
        // Pre-reform letters, occasionally seen in quoted text.
        'ѣ' => "e",
        'ѳ' => "f",
        'ѵ' => "i",
        _ => return None,
    })
}

fn cyrillic_reading(text: &str, code: &str) -> Option<String> {
    let mut out = String::new();
    let mut converted = false;
    let mut prev = CyrillicPrev::Boundary;
    for c in text.chars() {
        if c == '\u{0301}' {
            // Combining stress mark: the base letter already converted.
            continue;
        }
        let lower = c.to_lowercase().next().unwrap_or(c);
        if let Some(roman) = cyrillic_letter(lower, code, prev) {
            out.push_str(roman);
            converted = true;
            prev = match lower {
                'а' | 'е' | 'є' | 'ё' | 'и' | 'і' | 'ї' | 'о' | 'у' | 'ў' | 'ы' | 'э' | 'ю'
                | 'я' | 'ә' | 'ө' | 'ұ' | 'ү' | 'ӣ' | 'ӯ' => CyrillicPrev::Vowel,
                'ъ' | 'ь' => CyrillicPrev::Sign,
                _ => CyrillicPrev::Consonant,
            };
        } else if is_unconverted_letter(c) {
            return None;
        } else {
            out.push(c);
            if !c.is_alphanumeric() {
                prev = CyrillicPrev::Boundary;
            } else {
                prev = CyrillicPrev::Consonant;
            }
        }
    }
    if converted && out.chars().any(|c| c.is_alphabetic()) {
        Some(out)
    } else {
        None
    }
}

// --- Greek ------------------------------------------------------------------

fn greek_lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn is_greek_letter(c: char) -> bool {
    ('\u{0370}'..='\u{03FF}').contains(&c) && c.is_alphabetic()
}

fn greek_single(lower: char) -> Option<&'static str> {
    Some(match lower {
        'α' => "a",
        'ά' => "á",
        'β' => "v",
        'γ' => "g",
        'δ' => "d",
        'ε' => "e",
        'έ' => "é",
        'ζ' => "z",
        'η' | 'ι' | 'υ' => "i",
        'ή' | 'ί' | 'ύ' => "í",
        'θ' => "th",
        'κ' => "k",
        'λ' => "l",
        'μ' => "m",
        'ν' => "n",
        'ξ' => "x",
        'ο' | 'ω' => "o",
        'ό' | 'ώ' => "ó",
        'π' => "p",
        'ρ' => "r",
        'σ' | 'ς' => "s",
        'τ' => "t",
        'φ' => "f",
        'χ' => "ch",
        'ψ' => "ps",
        'ϊ' | 'ϋ' => "ï",
        'ΐ' | 'ΰ' => "ḯ",
        _ => return None,
    })
}

fn greek_is_front_vowel(lower: char) -> bool {
    matches!(
        lower,
        'ε' | 'έ' | 'η' | 'ή' | 'ι' | 'ί' | 'υ' | 'ύ' | 'ϊ' | 'ϋ'
    )
}

fn greek_reading(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| greek_lower(*c)).collect();
    let mut out = String::new();
    let mut converted = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let l = lower[i];
        if !is_greek_letter(c) {
            if is_unconverted_letter(c) {
                return None;
            }
            out.push(c);
            i += 1;
            continue;
        }
        let word_initial = i == 0 || !is_greek_letter(chars[i - 1]);
        let next = lower.get(i + 1).copied();
        let after_next = lower.get(i + 2).copied();

        // γ before a front vowel is pronounced y (γεια yia, γέρος yeros);
        // an unstressed ι/ει/οι between γ and another vowel is absorbed
        // (για ya, γιος yos).
        if l == 'γ' {
            if let Some(n) = next {
                let absorbed = match (n, after_next) {
                    ('ι', Some(v))
                        if greek_single(v).is_some() && is_greek_letter(chars[i + 2]) =>
                    {
                        Some(2)
                    }
                    _ => None,
                };
                if let Some(consumed) = absorbed {
                    if matches!(after_next, Some('α' | 'ά' | 'ε' | 'έ' | 'ο' | 'ό' | 'ω' | 'ώ'))
                    {
                        out.push('y');
                        converted = true;
                        i += consumed;
                        continue;
                    }
                }
                if greek_is_front_vowel(n)
                    || (n == 'ε' && after_next == Some('ι'))
                    || (n == 'ο' && after_next == Some('ι'))
                {
                    out.push('y');
                    converted = true;
                    i += 1;
                    continue;
                }
            }
        }
        // χ before a front vowel softens to h (χέρι heri).
        if l == 'χ' && next.is_some_and(greek_is_front_vowel) {
            out.push('h');
            converted = true;
            i += 1;
            continue;
        }

        // Digraphs (modern pronunciation).
        if let Some(n) = next {
            let voiceless_after = match chars.get(i + 2) {
                None => true,
                Some(&after) => {
                    !is_greek_letter(after)
                        || matches!(
                            greek_lower(after),
                            'κ' | 'π' | 'τ' | 'φ' | 'θ' | 'χ' | 'ξ' | 'ψ' | 'σ' | 'ς'
                        )
                }
            };
            let digraph: Option<&str> = match (l, n) {
                ('ο', 'υ') => Some("ou"),
                ('ο', 'ύ') => Some("oú"),
                ('ε', 'ι') | ('ο', 'ι') | ('υ', 'ι') => Some("i"),
                ('ε', 'ί') | ('ο', 'ί') | ('υ', 'ί') => Some("í"),
                ('α', 'ι') => Some("e"),
                ('α', 'ί') => Some("é"),
                ('α', 'υ') => Some(if voiceless_after { "af" } else { "av" }),
                ('α', 'ύ') => Some(if voiceless_after { "áf" } else { "áv" }),
                ('ε', 'υ') => Some(if voiceless_after { "ef" } else { "ev" }),
                ('ε', 'ύ') => Some(if voiceless_after { "éf" } else { "év" }),
                ('η', 'υ') => Some(if voiceless_after { "if" } else { "iv" }),
                ('η', 'ύ') => Some(if voiceless_after { "íf" } else { "ív" }),
                ('μ', 'π') => Some(if word_initial { "b" } else { "mp" }),
                ('ν', 'τ') => Some(if word_initial { "d" } else { "nt" }),
                ('γ', 'κ') => Some(if word_initial { "g" } else { "ng" }),
                ('γ', 'γ') => Some("ng"),
                ('γ', 'ξ') => Some("nx"),
                ('γ', 'χ') => Some("nch"),
                ('τ', 'σ') => Some("ts"),
                ('τ', 'ζ') => Some("tz"),
                _ => None,
            };
            if let Some(roman) = digraph {
                out.push_str(roman);
                converted = true;
                i += 2;
                continue;
            }
        }

        match greek_single(l) {
            Some(roman) => {
                out.push_str(roman);
                converted = true;
                i += 1;
            }
            None => return None,
        }
    }
    if converted && out.chars().any(|c| c.is_alphabetic()) {
        Some(out)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Copy modes
// ---------------------------------------------------------------------------

/// Text to put on the clipboard for a copy mode:
/// `0` translation only, `1` reading only, `2` both (`translation\nreading`).
///
/// Returns `None` when the requested part is missing/empty or the mode is
/// unknown.
pub fn copy_text(mode: u8, translation: &str, reading: Option<&str>) -> Option<String> {
    match mode {
        0 => {
            let translation = translation.trim();
            (!translation.is_empty()).then(|| translation.to_string())
        }
        1 => {
            let reading = reading?.trim();
            (!reading.is_empty()).then(|| reading.to_string())
        }
        2 => {
            let translation = translation.trim();
            let reading = reading?.trim();
            if translation.is_empty() || reading.is_empty() {
                None
            } else {
                Some(format!("{translation}\n{reading}"))
            }
        }
        _ => None,
    }
}

/// What pressing Enter should do on the Translate page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterAction { Translate, Newline, SelectLanguage, Ignore }

pub fn enter_action(focus: &str, picker_open: bool, shift: bool,
                    input_has_text: bool) -> EnterAction {
    if picker_open { return EnterAction::SelectLanguage; }
    match focus {
        "tr_in" if shift => EnterAction::Newline,
        "tr_in" if input_has_text => EnterAction::Translate,
        "tr_in" => EnterAction::Ignore,
        "tr_out" => EnterAction::Newline,
        _ => EnterAction::Ignore,
    }
}

/// Scrollbar thumb height that can never panic on tiny/animated boxes:
/// the preferred minimum is capped by the track itself (regression:
/// track 8px with an 18px minimum used to clamp min > max and crash).
pub fn scrollbar_thumb(track_h: f32, visible_h: f32, content_h: f32,
                       min_thumb: f32) -> Option<f32> {
    if !track_h.is_finite() || !visible_h.is_finite()
        || !content_h.is_finite() || track_h <= 0.0
        || visible_h <= 0.0 || content_h <= visible_h {
        return None;
    }
    let raw = track_h * visible_h / content_h;
    if !raw.is_finite() { return None; }
    Some(raw.clamp(min_thumb.min(track_h).max(0.0), track_h))
}

pub fn safe_scroll(scroll: f32, max_scroll: f32) -> f32 {
    if !scroll.is_finite() || !max_scroll.is_finite() || max_scroll <= 0.0 {
        return 0.0;
    }
    scroll.clamp(0.0, max_scroll)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_size_uniqueness_and_order() {
        assert!(
            (100..=130).contains(&LANGUAGES.len()),
            "catalog has {} languages",
            LANGUAGES.len()
        );
        let codes: HashSet<&str> = LANGUAGES.iter().map(|l| l.code).collect();
        let names: HashSet<&str> = LANGUAGES.iter().map(|l| l.name).collect();
        assert_eq!(codes.len(), LANGUAGES.len(), "duplicate codes");
        assert_eq!(names.len(), LANGUAGES.len(), "duplicate names");
        assert!(!codes.contains("auto"), "Auto must not be in the catalog");
        let mut sorted: Vec<&str> = LANGUAGES.iter().map(|l| l.name).collect();
        sorted.sort_unstable();
        let actual: Vec<&str> = LANGUAGES.iter().map(|l| l.name).collect();
        assert_eq!(actual, sorted, "catalog must be alphabetical by name");
    }

    #[test]
    fn catalog_required_languages_and_reading_labels() {
        for code in [
            "id", "en", "ar", "ja", "ko", "zh-CN", "zh-TW", "es", "fr", "de", "pt", "it", "nl",
            "ru", "hi", "bn", "ur", "tr", "vi", "th", "ms", "fil", "jw", "su",
        ] {
            assert!(language(code).is_some(), "missing {code}");
        }
        assert_eq!(language("ja").unwrap().reading, Some("Romaji"));
        assert_eq!(language("zh-CN").unwrap().reading, Some("Pinyin"));
        assert_eq!(language("zh-TW").unwrap().reading, Some("Pinyin"));
        assert_eq!(language("ko").unwrap().reading, Some("Romanization"));
        for lang in LANGUAGES {
            if lang.non_latin {
                assert!(lang.reading.is_some(), "{} needs a reading label", lang.name);
            } else {
                assert_eq!(lang.reading, None, "{} is Latin-script", lang.name);
            }
        }
        for code in ["ar", "ja", "ko", "zh-CN", "ru", "uk", "el", "he", "hi", "th", "fa"] {
            assert!(language(code).unwrap().non_latin, "{code} is non-Latin");
        }
        assert!(!language("id").unwrap().non_latin);
    }

    #[test]
    fn lookup_by_code_and_name() {
        assert_eq!(language("auto").unwrap().code, "auto");
        assert_eq!(language("AUTO").unwrap().code, "auto");
        assert_eq!(language("zh").unwrap().code, "zh-CN");
        assert_eq!(language("ZH-tw").unwrap().code, "zh-TW");
        assert_eq!(language("tl").unwrap().code, "fil");
        assert_eq!(language(" id ").unwrap().code, "id");
        assert!(language("xx").is_none());
        assert_eq!(language_by_name("indonesian").unwrap().code, "id");
        assert_eq!(language_by_name("Chinese").unwrap().code, "zh-CN");
        assert_eq!(language_by_name("Mandarin").unwrap().code, "zh-CN");
        assert_eq!(language_by_name("Tagalog").unwrap().code, "fil");
        assert_eq!(language_by_name("Auto detect").unwrap().code, "auto");
        assert!(language_by_name("Klingon").is_none());
    }

    #[test]
    fn legacy_migration() {
        let codes: Vec<&str> = (0..8).map(legacy_language_code).collect();
        assert_eq!(codes, ["id", "en", "ar", "ja", "ko", "zh-CN", "es", "fr"]);
        assert_eq!(legacy_language_code(8), "id");
        assert_eq!(legacy_language_code(usize::MAX), "id");
    }

    #[test]
    fn filter_and_recent() {
        let all = filter_languages("", true);
        assert_eq!(all.len(), LANGUAGES.len() + 1);
        assert_eq!(all[0].code, "auto");
        assert_eq!(filter_languages("", false).len(), LANGUAGES.len());
        let chinese = filter_languages("chinese", false);
        assert_eq!(
            chinese.iter().map(|l| l.code).collect::<Vec<_>>(),
            ["zh-CN", "zh-TW"]
        );
        assert!(filter_languages("auto", true)
            .iter()
            .any(|l| l.code == "auto"));
        assert!(filter_languages("auto", false).is_empty());
        assert_eq!(filter_languages("JW", false)[0].code, "jw");
        assert!(filter_languages("zzzz", true).is_empty());

        let mut recent: Vec<String> = Vec::new();
        for code in ["en", "ja", "en", "auto", "xx", "ko", "ar", "es", "fr", "de"] {
            push_recent(&mut recent, code);
        }
        assert_eq!(recent, ["de", "fr", "es", "ar", "ko", "en"]);
        push_recent(&mut recent, "tl");
        assert_eq!(recent[0], "fil");
        assert_eq!(recent.len(), 6);
    }

    #[test]
    fn swap_including_auto() {
        assert_eq!(
            swap_codes("id", "en", None),
            Some(("en".to_string(), "id".to_string()))
        );
        assert_eq!(
            swap_codes("en", "en", None),
            Some(("en".to_string(), "en".to_string()))
        );
        // Auto source: detected becomes target, old target becomes source.
        assert_eq!(
            swap_codes("auto", "id", Some("ja")),
            Some(("id".to_string(), "ja".to_string()))
        );
        assert_eq!(
            swap_codes("auto", "id", Some("zh")),
            Some(("id".to_string(), "zh-CN".to_string()))
        );
        assert_eq!(swap_codes("auto", "id", None), None);
        assert_eq!(swap_codes("auto", "id", Some("auto")), None);
        assert_eq!(swap_codes("auto", "id", Some("xx")), None);
        assert_eq!(swap_codes("xx", "id", None), None);
    }

    #[test]
    fn parse_ai_json_variants() {
        let plain_json = parse_ai_translation(
            r#"{"translation":"Selamat pagi","reading":null,"detected_language":"Japanese","kana":"おはよう"}"#,
        )
        .unwrap();
        assert_eq!(plain_json.translation, "Selamat pagi");
        assert_eq!(plain_json.reading, None);
        assert_eq!(plain_json.detected_language.as_deref(), Some("ja"));
        assert_eq!(plain_json.kana.as_deref(), Some("おはよう"));

        let fenced = parse_ai_translation(
            "Here you go:\n```json\n{\"translation\": \"Halo\", \"reading\": \"ha-lo\"}\n```\nDone.",
        )
        .unwrap();
        assert_eq!(fenced.translation, "Halo");
        assert_eq!(fenced.reading.as_deref(), Some("ha-lo"));

        let prose = parse_ai_translation(
            "Sure! {\"translation\":\"Pergi\",\"simplified\":\"去\",\"traditional\":\"去\"} hope that helps",
        )
        .unwrap();
        assert_eq!(prose.translation, "Pergi");
        assert_eq!(prose.simplified.as_deref(), Some("去"));

        // Escapes, including a surrogate pair (😀) and \uXXXX.
        let escaped = parse_ai_translation(
            r#"{"translation":"a\nb \"q\" é 😀","source_reading":"sumber"}"#,
        )
        .unwrap();
        assert_eq!(escaped.translation, "a\nb \"q\" é \u{1F600}");
        assert_eq!(escaped.source_reading.as_deref(), Some("sumber"));
    }

    #[test]
    fn parse_ai_plain_fallback_and_json_rejection() {
        let plain = parse_ai_translation("  Selamat pagi  ").unwrap();
        assert_eq!(plain.translation, "Selamat pagi");
        assert_eq!(plain.reading, None);

        let braces = parse_ai_translation("Use {curly} braces").unwrap();
        assert_eq!(braces.translation, "Use {curly} braces");

        // JSON without a usable translation must error, never echo raw JSON.
        assert!(parse_ai_translation(r#"{"reading":"ohayou"}"#).is_err());
        assert!(parse_ai_translation(r#"{"translation":""}"#).is_err());
        assert!(parse_ai_translation(r#"{"translation":null}"#).is_err());
        assert!(parse_ai_translation("```json\n{\"kana\":\"x\"}\n```").is_err());
        assert!(parse_ai_translation("").is_err());
        assert!(parse_ai_translation("   ").is_err());
    }

    #[test]
    fn local_reading_japanese() {
        assert_eq!(
            local_reading("おはよう", "ja").as_deref(),
            Some("ohayou")
        );
        assert_eq!(
            local_reading("ありがとう", "ja").as_deref(),
            Some("arigatou")
        );
        // Digraphs, small tsu, long-vowel mark, ん assimilation.
        assert_eq!(local_reading("きょう", "ja").as_deref(), Some("kyou"));
        assert_eq!(local_reading("がっこう", "ja").as_deref(), Some("gakkou"));
        assert_eq!(local_reading("ちょっと", "ja").as_deref(), Some("chotto"));
        assert_eq!(local_reading("いっしょ", "ja").as_deref(), Some("issho"));
        assert_eq!(local_reading("ラーメン", "ja").as_deref(), Some("rāmen"));
        assert_eq!(local_reading("しんぶん", "ja").as_deref(), Some("shimbun"));
        assert_eq!(local_reading("しんよう", "ja").as_deref(), Some("shin'you"));
        assert_eq!(
            local_reading("カタカナ 123!", "ja").as_deref(),
            Some("katakana 123!")
        );
        // Kanji cannot be read locally.
        assert_eq!(local_reading("今日は", "ja"), None);
        assert_eq!(local_reading("漢字", "ja"), None);
        assert_eq!(local_reading("hello", "ja"), None);
    }

    #[test]
    fn local_reading_korean_cyrillic_greek() {
        assert_eq!(local_reading("가자", "ko").as_deref(), Some("gaja"));
        assert_eq!(
            local_reading("한국어", "ko").as_deref(),
            Some("hangugeo")
        );
        assert_eq!(
            local_reading("안녕하세요", "ko").as_deref(),
            Some("annyeonghaseyo")
        );
        assert_eq!(
            local_reading("감사합니다", "ko").as_deref(),
            Some("gamsahamnida")
        );
        assert_eq!(local_reading("hello", "ko"), None);

        assert_eq!(local_reading("Пойдём", "ru").as_deref(), Some("poydyom"));
        assert_eq!(local_reading("привет", "ru").as_deref(), Some("privet"));
        assert_eq!(
            local_reading("Москва 2027", "ru").as_deref(),
            Some("moskva 2027")
        );
        assert_eq!(local_reading("Україна", "uk").as_deref(), Some("ukrayina"));

        assert_eq!(local_reading("Πάμε", "el").as_deref(), Some("páme"));
        assert_eq!(
            local_reading("καλημέρα", "el").as_deref(),
            Some("kaliméra")
        );
        assert_eq!(
            local_reading("ευχαριστώ", "el").as_deref(),
            Some("efcharistó")
        );
    }

    #[test]
    fn local_reading_unsupported() {
        for code in ["zh-CN", "zh-TW", "ar", "hi", "th", "he", "id", "en", "auto", "xx"] {
            assert_eq!(local_reading("你好 مرحبا नमस्ते", code), None, "{code}");
        }
        assert_eq!(local_reading("", "ja"), None);
        assert_eq!(local_reading("123 !?", "ru"), None);
    }

    #[test]
    fn copy_modes() {
        assert_eq!(copy_text(0, "Halo", Some("ha-lo")).as_deref(), Some("Halo"));
        assert_eq!(copy_text(1, "Halo", Some("ha-lo")).as_deref(), Some("ha-lo"));
        assert_eq!(
            copy_text(2, "Halo", Some("ha-lo")).as_deref(),
            Some("Halo\nha-lo")
        );
        assert_eq!(copy_text(0, "  ", Some("ha-lo")), None);
        assert_eq!(copy_text(1, "Halo", None), None);
        assert_eq!(copy_text(1, "Halo", Some(" ")), None);
        assert_eq!(copy_text(2, "Halo", None), None);
        assert_eq!(copy_text(2, "", Some("ha-lo")), None);
        assert_eq!(copy_text(3, "Halo", Some("ha-lo")), None);
    }
    #[test]
    fn enter_routing() {
        assert_eq!(enter_action("tr_in", false, false, true), EnterAction::Translate);
        assert_eq!(enter_action("tr_in", false, true, true), EnterAction::Newline);
        assert_eq!(enter_action("tr_in", false, false, false), EnterAction::Ignore);
        assert_eq!(enter_action("tr_out", false, false, true), EnterAction::Newline);
        assert_eq!(enter_action("tr_search", true, false, true), EnterAction::SelectLanguage);
        assert_eq!(enter_action("ai", false, false, true), EnterAction::Ignore);
    }

    #[test]
    fn scrollbar_thumb_tiny_track_regression() {
        // v0.5.34 crash: min 18 > track 8 during small/animated box.
        assert_eq!(scrollbar_thumb(8.0, 6.0, 40.0, 18.0), Some(8.0));
        assert_eq!(scrollbar_thumb(0.0, 6.0, 40.0, 18.0), None);
        assert_eq!(scrollbar_thumb(-4.0, 6.0, 40.0, 18.0), None);
        assert_eq!(scrollbar_thumb(f32::NAN, 6.0, 40.0, 18.0), None);
        assert_eq!(scrollbar_thumb(100.0, 50.0, 40.0, 18.0), None);
        assert_eq!(scrollbar_thumb(100.0, 10.0, 1000.0, 18.0), Some(18.0));
        assert_eq!(safe_scroll(f32::NAN, 10.0), 0.0);
        assert_eq!(safe_scroll(5.0, f32::NAN), 0.0);
        assert_eq!(safe_scroll(50.0, 10.0), 10.0);
    }
}
