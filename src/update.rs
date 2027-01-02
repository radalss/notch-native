//! Auto-update helpers: GitHub release parsing, semver,
//! asset selection and SHA-256. Pure logic lives here so it
//! can be unit-tested without Windows or the network.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub sha256: Option<String>,
    pub checksum_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().rev()
                .find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self { Json::Str(s) => Some(s), _ => None }
    }
    fn as_bool(&self) -> Option<bool> {
        match self { Json::Bool(b) => Some(*b), _ => None }
    }
    fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Num(n) if *n >= 0.0 && n.fract() == 0.0 => Some(*n as u64),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self { Json::Arr(a) => Some(a), _ => None }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\n' | b'\r' | b'\t') {
            self.pos += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.bytes.get(self.pos).copied()
    }
    fn eat(&mut self, b: u8) -> Result<(), String> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected {} in JSON", b as char))
        }
    }
    fn literal(&mut self, text: &str, value: Json) -> Result<Json, String> {
        self.ws();
        if self.bytes[self.pos..].starts_with(text.as_bytes()) {
            self.pos += text.len();
            Ok(value)
        } else {
            Err("invalid JSON literal".into())
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.eat(b'"')?;
        let mut out = String::new();
        loop {
            let b = *self.bytes.get(self.pos)
                .ok_or("unterminated JSON string")?;
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = *self.bytes.get(self.pos)
                        .ok_or("unterminated JSON escape")?;
                    self.pos += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = |p: &mut Self| -> Result<u32, String> {
                                if p.pos + 4 > p.bytes.len() {
                                    return Err("short unicode escape".into());
                                }
                                let s = std::str::from_utf8(
                                    &p.bytes[p.pos..p.pos + 4])
                                    .map_err(|_| "bad unicode escape")?;
                                p.pos += 4;
                                u32::from_str_radix(s, 16)
                                    .map_err(|_| "bad unicode escape".into())
                            };
                            let mut code = hex(self)?;
                            if (0xD800..0xDC00).contains(&code)
                                && self.bytes[self.pos..].starts_with(b"\\u") {
                                self.pos += 2;
                                let lo = hex(self)?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    code = 0x10000
                                        + ((code - 0xD800) << 10)
                                        + (lo - 0xDC00);
                                }
                            }
                            out.push(char::from_u32(code)
                                .unwrap_or('\u{FFFD}'));
                        }
                        _ => return Err("invalid JSON escape".into()),
                    }
                }
                _ => {
                    // Copy one UTF-8 scalar. The input came from
                    // String::from_utf8_lossy, so it is valid UTF-8.
                    let start = self.pos - 1;
                    let width = if b < 0x80 { 1 }
                        else if b >> 5 == 0b110 { 2 }
                        else if b >> 4 == 0b1110 { 3 }
                        else { 4 };
                    let end = (start + width).min(self.bytes.len());
                    out.push_str(std::str::from_utf8(&self.bytes[start..end])
                        .map_err(|_| "invalid UTF-8 in JSON")?);
                    self.pos = end;
                }
            }
        }
    }
    fn number(&mut self) -> Result<Json, String> {
        self.ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') { self.pos += 1; }
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos],
                        b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-') {
            self.pos += 1;
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok().and_then(|s| s.parse::<f64>().ok())
            .map(Json::Num)
            .ok_or_else(|| "invalid JSON number".into())
    }
    fn value(&mut self) -> Result<Json, String> {
        match self.peek().ok_or("empty JSON")? {
            b'{' => {
                self.pos += 1;
                let mut items = Vec::new();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Ok(Json::Obj(items));
                }
                loop {
                    let key = self.string()?;
                    self.eat(b':')?;
                    let value = self.value()?;
                    items.push((key, value));
                    match self.peek() {
                        Some(b',') => { self.pos += 1; }
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(Json::Obj(items));
                        }
                        _ => return Err("expected , or } in JSON object".into()),
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    match self.peek() {
                        Some(b',') => { self.pos += 1; }
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(Json::Arr(items));
                        }
                        _ => return Err("expected , or ] in JSON array".into()),
                    }
                }
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.literal("true", Json::Bool(true)),
            b'f' => self.literal("false", Json::Bool(false)),
            b'n' => self.literal("null", Json::Null),
            _ => self.number(),
        }
    }
}

fn parse_json(text: &str) -> Result<Json, String> {
    let mut p = Parser { bytes: text.as_bytes(), pos: 0 };
    let value = p.value()?;
    if p.peek().is_some() {
        return Err("trailing data after JSON".into());
    }
    Ok(value)
}

pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim().strip_prefix('v').unwrap_or(text.trim());
    // Build metadata does not affect precedence. Prerelease
    // tags are rejected by release selection below; a local
    // version with one still parses by its numeric core.
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() { return None; }
    Some((major, minor, patch))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

pub fn installer_name(version: &str) -> String {
    format!("Notch-Island-Setup-v{version}.exe")
}

/// Parse GitHub's `/releases/latest` response. Drafts and
/// prereleases are rejected even though that endpoint already
/// excludes them. Only the exact installer asset for the tag
/// version and the official repository download path count.
pub fn parse_latest_release(json: &str) -> Result<ReleaseInfo, String> {
    let root = parse_json(json)?;
    if root.get("draft").and_then(Json::as_bool) == Some(true)
        || root.get("prerelease").and_then(Json::as_bool) == Some(true) {
        return Err("latest release is a draft or prerelease".into());
    }
    let tag = root.get("tag_name").and_then(Json::as_str)
        .ok_or("release has no tag_name")?.to_string();
    let version = tag.strip_prefix('v').unwrap_or(&tag).to_string();
    if parse_version(&version).is_none() || version.contains('-') {
        return Err(format!("release tag {tag} is not a stable version"));
    }
    let notes = root.get("body").and_then(Json::as_str)
        .unwrap_or("").to_string();
    let wanted = installer_name(&version);
    let assets = root.get("assets").and_then(Json::as_arr)
        .ok_or("release has no assets")?;
    let asset = assets.iter().find(|a| {
        a.get("name").and_then(Json::as_str) == Some(wanted.as_str())
    }).ok_or_else(|| format!("release has no {wanted} asset"))?;
    let url = asset.get("browser_download_url").and_then(Json::as_str)
        .ok_or("installer asset has no download URL")?.to_string();
    let expected_prefix = format!(
        "https://github.com/radalss/notch-native/releases/download/{tag}/");
    if !url.starts_with(&expected_prefix) {
        return Err("installer asset URL is not from the official repository".into());
    }
    let size = asset.get("size").and_then(Json::as_u64).unwrap_or(0);
    let checksum_url = assets.iter().find(|a| {
        a.get("name").and_then(Json::as_str) == Some("SHA256SUMS.txt")
    }).and_then(|a| a.get("browser_download_url").and_then(Json::as_str))
        .filter(|url| url.starts_with(&expected_prefix))
        .map(|url| url.to_string());
    let sha256 = asset.get("digest").and_then(Json::as_str)
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64
            && d.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|d| d.to_ascii_lowercase());
    Ok(ReleaseInfo {
        version,
        tag,
        notes,
        asset_name: wanted,
        asset_url: url,
        asset_size: size,
        sha256,
        checksum_url,
    })
}

/// Parse a SHA256SUMS.txt body and return the digest for one
/// exact asset name. Lines are `<hex>  <name>` (a leading `*`
/// binary marker on the name is tolerated).
pub fn parse_checksum_file(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        if name.trim_start_matches('*') == asset_name
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5,
    0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
    0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
    0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total: u64,
}

impl Default for Sha256 {
    fn default() -> Self { Self::new() }
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0; 64],
            buf_len: 0,
            total: 0,
        }
    }

    fn block(&mut self, block: &[u8]) {
        debug_assert_eq!(block.len(), 64);
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4], block[i * 4 + 1],
                block[i * 4 + 2], block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7)
                ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17)
                ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0)
                .wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] =
            self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11)
                ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch)
                .wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13)
                ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g; g = f; f = e;
            e = d.wrapping_add(t1);
            d = c; c = b; b = a;
            a = t1.wrapping_add(t2);
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take]
                .copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.block(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            self.block(&data[..64]);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finish_hex(mut self) -> String {
        let bit_len = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buf_len != 56 {
            self.update(&[0]);
        }
        // Append length without counting it in `total` again:
        // feed the final block through the buffer manually.
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.block(&block);
        self.state.iter().map(|v| format!("{v:08x}")).collect()
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finish_hex()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.5.33", "0.5.32"));
        assert!(is_newer("0.6.0", "0.5.99"));
        assert!(!is_newer("0.5.32", "0.5.32"));
        assert!(!is_newer("0.5.31", "0.5.32"));
        assert!(!is_newer("nightly", "0.5.32"));
    }

    #[test]
    fn release_parse_selects_exact_installer_and_digest() {
        let json = r#"{
          "tag_name":"v0.5.33","draft":false,"prerelease":false,
          "body":"Line one\n- Shelf drag-in",
          "assets":[
            {"name":"notch-native-prototype.exe","size":10,
             "browser_download_url":"https://github.com/radalss/notch-native/releases/download/v0.5.33/notch-native-prototype.exe",
             "digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
            {"name":"Notch-Island-Setup-v0.5.33.exe","size":1234,
             "browser_download_url":"https://github.com/radalss/notch-native/releases/download/v0.5.33/Notch-Island-Setup-v0.5.33.exe",
             "digest":"sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}
          ]}"#;
        let r = parse_latest_release(json).unwrap();
        assert_eq!(r.version, "0.5.33");
        assert_eq!(r.asset_size, 1234);
        assert_eq!(r.sha256.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
        assert!(r.notes.contains("Shelf drag-in"));
    }

    #[test]
    fn release_parse_rejects_prerelease_and_foreign_url() {
        let pre = r#"{"tag_name":"v0.6.0-beta","prerelease":true,"assets":[]}"#;
        assert!(parse_latest_release(pre).is_err());
        let foreign = r#"{"tag_name":"v0.5.33","assets":[
          {"name":"Notch-Island-Setup-v0.5.33.exe","size":1,
           "browser_download_url":"https://example.com/Notch-Island-Setup-v0.5.33.exe"}]}"#;
        assert!(parse_latest_release(foreign).is_err());
    }

    #[test]
    fn checksum_file_parse() {
        let text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  other.exe\n0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *Notch-Island-Setup-v0.5.33.exe\n";
        assert_eq!(parse_checksum_file(text, "Notch-Island-Setup-v0.5.33.exe").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
        assert_eq!(parse_checksum_file(text, "missing.exe"), None);
    }

    #[test]
    fn sha256_known_vectors_and_streaming() {
        assert_eq!(sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let data = vec![b'x'; 100_000];
        let mut h = Sha256::new();
        for chunk in data.chunks(777) { h.update(chunk); }
        assert_eq!(h.finish_hex(), sha256_hex(&data));
    }
}
