//! Lenient KeyValues reader shared by VMT parsing and the VMF round-trip check.
//! Accepts what Source tools accept: unquoted tokens, `//` comments, `[$WIN32]`-style
//! conditionals after a value, and missing closing braces at end of file.

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Block(Vec<Node>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub key: String,
    pub value: Value,
}

impl Node {
    pub fn children(&self) -> &[Node] {
        match &self.value {
            Value::Block(c) => c,
            Value::Str(_) => &[],
        }
    }
    pub fn str(&self) -> Option<&str> {
        match &self.value {
            Value::Str(s) => Some(s),
            Value::Block(_) => None,
        }
    }
    /// First string value under `key`, case-insensitive.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.children()
            .iter()
            .find(|n| n.key.eq_ignore_ascii_case(key))
            .and_then(|n| n.str())
    }
    pub fn block(&self, key: &str) -> Option<&Node> {
        self.children()
            .iter()
            .find(|n| n.key.eq_ignore_ascii_case(key) && matches!(n.value, Value::Block(_)))
    }
}

#[derive(Debug, PartialEq)]
enum Tok<'a> {
    Str(&'a str),
    Open,
    Close,
}

struct Lexer<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        let mut i = 0;
        if src.as_bytes().starts_with(&[0xEF, 0xBB, 0xBF]) {
            i = 3;
        }
        Self { s: src.as_bytes(), src, i }
    }

    fn skip_ws(&mut self) {
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.i + 1 < self.s.len() && self.s[self.i] == b'/' && self.s[self.i + 1] == b'/' {
                while self.i < self.s.len() && self.s[self.i] != b'\n' {
                    self.i += 1;
                }
                continue;
            }
            break;
        }
    }

    /// True if the next token starts on the same line (used to drop `[$X360]` conditionals).
    fn next_on_same_line_is_cond(&self) -> bool {
        let mut j = self.i;
        while j < self.s.len() && (self.s[j] == b' ' || self.s[j] == b'\t') {
            j += 1;
        }
        j < self.s.len() && self.s[j] == b'['
    }

    fn next(&mut self) -> Option<Tok<'a>> {
        self.skip_ws();
        if self.i >= self.s.len() {
            return None;
        }
        let c = self.s[self.i];
        match c {
            b'{' => {
                self.i += 1;
                Some(Tok::Open)
            }
            b'}' => {
                self.i += 1;
                Some(Tok::Close)
            }
            b'"' => {
                let start = self.i + 1;
                let mut j = start;
                while j < self.s.len() && self.s[j] != b'"' {
                    j += 1;
                }
                self.i = (j + 1).min(self.s.len());
                Some(Tok::Str(&self.src[start..j.min(self.s.len())]))
            }
            _ => {
                let start = self.i;
                let mut j = start;
                while j < self.s.len() {
                    let b = self.s[j];
                    if b.is_ascii_whitespace() || b == b'{' || b == b'}' || b == b'"' {
                        break;
                    }
                    j += 1;
                }
                self.i = j;
                Some(Tok::Str(&self.src[start..j]))
            }
        }
    }

    fn skip_conditional(&mut self) {
        if self.next_on_same_line_is_cond() {
            self.skip_ws();
            while self.i < self.s.len() && self.s[self.i] != b']' && self.s[self.i] != b'\n' {
                self.i += 1;
            }
            if self.i < self.s.len() && self.s[self.i] == b']' {
                self.i += 1;
            }
        }
    }
}

fn parse_block(lx: &mut Lexer, top: bool) -> Vec<Node> {
    let mut out = Vec::new();
    loop {
        let Some(t) = lx.next() else { return out };
        let key = match t {
            Tok::Close => {
                if top {
                    continue;
                }
                return out;
            }
            Tok::Open => {
                // anonymous block: keep its contents under an empty key
                let c = parse_block(lx, false);
                out.push(Node { key: String::new(), value: Value::Block(c) });
                continue;
            }
            Tok::Str(s) => s,
        };
        lx.skip_conditional();
        match lx.next() {
            None => return out,
            Some(Tok::Open) => {
                let c = parse_block(lx, false);
                out.push(Node { key: key.to_string(), value: Value::Block(c) });
            }
            Some(Tok::Str(v)) => {
                lx.skip_conditional();
                out.push(Node { key: key.to_string(), value: Value::Str(v.to_string()) });
            }
            Some(Tok::Close) => {
                if !top {
                    return out;
                }
            }
        }
    }
}

/// Parses a whole file into its top-level nodes.
pub fn parse(src: &str) -> Vec<Node> {
    let mut lx = Lexer::new(src);
    parse_block(&mut lx, true)
}
