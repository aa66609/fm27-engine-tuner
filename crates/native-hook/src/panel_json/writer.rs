pub struct JsonBuf {
    out: String,
    first_stack: Vec<bool>,
}

impl JsonBuf {
    pub fn new() -> Self {
        Self {
            out: String::with_capacity(256),
            first_stack: Vec::new(),
        }
    }

    pub fn into_string(self) -> String {
        self.out
    }

    fn sep(&mut self) {
        if let Some(first) = self.first_stack.last_mut() {
            if *first {
                *first = false;
            } else {
                self.out.push(',');
            }
        }
    }

    fn mark_written(&mut self) {
        if let Some(first) = self.first_stack.last_mut() {
            *first = false;
        }
    }

    pub fn begin_obj(&mut self) {
        self.sep();
        self.out.push('{');
        self.first_stack.push(true);
    }

    pub fn end_obj(&mut self) {
        self.first_stack.pop();
        self.out.push('}');
    }

    pub fn begin_arr(&mut self) {
        self.sep();
        self.out.push('[');
        self.first_stack.push(true);
    }

    pub fn end_arr(&mut self) {
        self.first_stack.pop();
        self.out.push(']');
    }

    pub fn key(&mut self, k: &str) {
        self.sep();
        push_escaped(&mut self.out, k);
        self.out.push(':');
        if let Some(first) = self.first_stack.last_mut() {
            *first = true;
        }
    }

    pub fn val_str(&mut self, s: &str) {
        self.sep();
        push_escaped(&mut self.out, s);
        self.mark_written();
    }

    pub fn val_bool(&mut self, b: bool) {
        self.sep();
        self.out.push_str(if b { "true" } else { "false" });
        self.mark_written();
    }

    pub fn val_null(&mut self) {
        self.sep();
        self.out.push_str("null");
        self.mark_written();
    }

    pub fn val_i64(&mut self, n: i64) {
        self.sep();
        self.out.push_str(&n.to_string());
        self.mark_written();
    }

    pub fn val_u64(&mut self, n: u64) {
        self.sep();
        self.out.push_str(&n.to_string());
        self.mark_written();
    }

    pub fn kv_str(&mut self, k: &str, v: &str) {
        self.key(k);
        push_escaped(&mut self.out, v);
        self.mark_written();
    }

    pub fn kv_opt_str(&mut self, k: &str, v: Option<&str>) {
        match v {
            Some(s) => self.kv_str(k, s),
            None => self.kv_null(k),
        }
    }

    pub fn kv_bool(&mut self, k: &str, v: bool) {
        self.key(k);
        self.out.push_str(if v { "true" } else { "false" });
        self.mark_written();
    }

    pub fn kv_i64(&mut self, k: &str, v: i64) {
        self.key(k);
        self.out.push_str(&v.to_string());
        self.mark_written();
    }

    pub fn kv_u64(&mut self, k: &str, v: u64) {
        self.key(k);
        self.out.push_str(&v.to_string());
        self.mark_written();
    }

    pub fn kv_opt_i64(&mut self, k: &str, v: Option<i64>) {
        match v {
            Some(n) => self.kv_i64(k, n),
            None => self.kv_null(k),
        }
    }

    pub fn kv_opt_u64(&mut self, k: &str, v: Option<u64>) {
        match v {
            Some(n) => self.kv_u64(k, n),
            None => self.kv_null(k),
        }
    }

    pub fn kv_null(&mut self, k: &str) {
        self.key(k);
        self.out.push_str("null");
        self.mark_written();
    }

    pub fn kv_begin_obj(&mut self, k: &str) {
        self.key(k);
        self.out.push('{');
        self.mark_written();
        self.first_stack.push(true);
    }

    pub fn kv_begin_arr(&mut self, k: &str) {
        self.key(k);
        self.out.push('[');
        self.mark_written();
        self.first_stack.push(true);
    }
}

fn push_escaped(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
