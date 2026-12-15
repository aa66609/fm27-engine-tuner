use std::collections::BTreeMap;

mod writer;
pub use writer::JsonBuf;

const MAX_JSON_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Int(i64),
    Uint(u64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    pub fn as_obj(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            Self::Obj(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::Int(n) => Some(n),
            Self::Uint(n) => i64::try_from(n).ok(),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Self::Uint(n) => Some(n),
            Self::Int(n) => u64::try_from(n).ok(),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

pub fn parse_json(input: &str) -> Result<JsonVal, String> {
    let mut p = Parser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
    };
    p.skip_ws();
    let val = p.parse_val(0)?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(format!("trailing byte at offset {}", p.pos));
    }
    Ok(val)
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, expected: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + expected.len()) == Some(expected) {
            self.pos += expected.len();
            Ok(())
        } else {
            Err(format!("unexpected token at offset {}", self.pos))
        }
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("json nesting depth exceeded".to_string());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'n') => {
                self.expect(b"null")?;
                Ok(JsonVal::Null)
            }
            Some(b't') => {
                self.expect(b"true")?;
                Ok(JsonVal::Bool(true))
            }
            Some(b'f') => {
                self.expect(b"false")?;
                Ok(JsonVal::Bool(false))
            }
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b'[') => self.parse_arr(depth + 1),
            Some(b'{') => self.parse_obj(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.parse_num(),
            _ => Err(format!("unexpected byte at offset {}", self.pos)),
        }
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("json nesting depth exceeded".to_string());
        }
        self.pos += 1;
        self.skip_ws();
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(out));
        }
        loop {
            out.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(out));
                }
                _ => return Err(format!("expected ',' or ']' at offset {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("json nesting depth exceeded".to_string());
        }
        self.pos += 1;
        self.skip_ws();
        let mut map = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(format!("expected string key at offset {}", self.pos));
            }
            let key = self.parse_str()?;
            self.skip_ws();
            self.expect(b":")?;
            let val = self.parse_val(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                _ => return Err(format!("expected ',' or '}}' at offset {}", self.pos)),
            }
        }
    }

    fn parse_num(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        let neg = self.peek() == Some(b'-');
        if neg {
            self.pos += 1;
        }
        let digits_start = self.pos;
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("invalid number at offset {start}")),
        }
        if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
            return Err(format!("floating-point numbers are not accepted at offset {start}"));
        }
        let s = &self.src[start..self.pos];
        if neg {
            s.parse::<i64>()
                .map(JsonVal::Int)
                .map_err(|_| format!("integer out of range at offset {start}"))
        } else if self.pos > digits_start {
            s.parse::<u64>()
                .map(JsonVal::Uint)
                .map_err(|_| format!("unsigned integer out of range at offset {start}"))
        } else {
            Err(format!("empty number at offset {start}"))
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        let slice = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "truncated unicode escape".to_string())?;
        if !slice.iter().all(u8::is_ascii_hexdigit) {
            return Err("invalid hex escape".to_string());
        }
        let s = &self.src[self.pos..self.pos + 4];
        let code = u16::from_str_radix(s, 16).map_err(|_| "invalid hex escape".to_string())?;
        self.pos += 4;
        Ok(code)
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        while let Some(b) = self.peek() {
            match b {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                0x00..=0x1F => {
                    return Err(format!("unescaped control char at offset {}", self.pos));
                }
                b'\\' => self.parse_escape(&mut out)?,
                _ => {
                    let run_start = self.pos;
                    while let Some(&byte) = self.bytes.get(self.pos) {
                        if byte == b'"' || byte == b'\\' || byte < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                    out.push_str(&self.src[run_start..self.pos]);
                }
            }
        }
        Err("unterminated string".to_string())
    }

    fn parse_escape(&mut self, out: &mut String) -> Result<(), String> {
        self.pos += 1;
        let esc = self.peek().ok_or_else(|| "unterminated escape".to_string())?;
        self.pos += 1;
        match esc {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{0008}'),
            b'f' => out.push('\u{000C}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let hi = self.parse_hex4()?;
                if (0xD800..=0xDBFF).contains(&hi) {
                    self.expect(b"\\u")?;
                    let lo = self.parse_hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&lo) {
                        return Err("invalid low surrogate".to_string());
                    }
                    let cp = 0x10000 + (((hi as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
                    let ch = char::from_u32(cp).ok_or_else(|| "invalid unicode scalar".to_string())?;
                    out.push(ch);
                } else if (0xDC00..=0xDFFF).contains(&hi) {
                    return Err("unpaired low surrogate".to_string());
                } else {
                    let ch = char::from_u32(hi as u32)
                        .ok_or_else(|| "invalid unicode scalar".to_string())?;
                    out.push(ch);
                }
            }
            _ => return Err(format!("invalid escape '\\{}'", esc as char)),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_nested_json_unicode_and_escapes() {
        let mut b = JsonBuf::new();
        b.begin_obj();
        b.kv_str("name", "Mbappé \"10\" \\\n\t梅西");
        b.kv_u64("uid", u64::MAX);
        b.kv_i64("neg", -42);
        b.kv_bool("flag", true);
        b.kv_null("none");
        b.kv_begin_arr("items");
        b.val_i64(1);
        b.val_str("x");
        b.val_bool(false);
        b.val_null();
        b.end_arr();
        b.kv_begin_obj("nested");
        b.kv_str("k", "v");
        b.end_obj();
        b.end_obj();
        let raw = b.into_string();
        let parsed = parse_json(&raw).expect("valid json");
        let obj = parsed.as_obj().unwrap();
        assert_eq!(obj["name"].as_str(), Some("Mbappé \"10\" \\\n\t梅西"));
        assert_eq!(obj["uid"].as_u64(), Some(u64::MAX));
        assert_eq!(obj["neg"].as_i64(), Some(-42));
        assert_eq!(obj["flag"].as_bool(), Some(true));
        assert!(obj["none"].is_null());
        assert_eq!(obj["items"].as_arr().unwrap().len(), 4);
        assert_eq!(obj["nested"].as_obj().unwrap()["k"].as_str(), Some("v"));
    }

    #[test]
    fn parses_surrogate_pair_and_rejects_hostile_inputs() {
        let v = parse_json(r#"{"s":"\uD83D\uDE00\u4E2D"}"#).unwrap();
        assert_eq!(v.as_obj().unwrap()["s"].as_str(), Some("😀中"));
        assert!(parse_json("{\"a\":1} trailing").is_err());
        assert!(parse_json("{\"a\":\n\"bad\x01\"}").is_err());
        assert!(parse_json(&"[".repeat(40)).is_err());
        assert!(parse_json(r#"{"s":"\uD800"}"#).is_err());
        assert!(parse_json(r#"{"n":1.5}"#).is_err());
        assert!(parse_json(r#"{"s":"\u+041"}"#).is_err());
        assert!(parse_json(r#"{"mode":"o\u+06e"}"#).is_err());

        let d32_arr = format!("{}{}", "[".repeat(32), "]".repeat(32));
        let d33_arr = format!("{}{}", "[".repeat(33), "]".repeat(33));
        assert!(parse_json(&d32_arr).is_ok());
        assert!(parse_json(&d33_arr).is_err());

        let mut d32_obj = "{}".to_string();
        for _ in 1..32 {
            d32_obj = format!("{{\"a\":{d32_obj}}}");
        }
        let d33_obj = format!("{{\"a\":{d32_obj}}}");
        assert!(parse_json(&d32_obj).is_ok());
        assert!(parse_json(&d33_obj).is_err());
    }

    #[test]
    fn parses_large_string_in_linear_time() {
        let payload = format!("{{\"note\":\"{}\"}}", "梅".repeat(80_000));
        let start = std::time::Instant::now();
        let parsed = parse_json(&payload).expect("valid large utf8 json");
        let elapsed = start.elapsed();
        assert_eq!(parsed.as_obj().unwrap()["note"].as_str().unwrap().len(), 240_000);
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "expected linear-time parse, took {elapsed:?}"
        );
    }
}
