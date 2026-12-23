use super::config::Keyword;
use crate::census::HeaderRecord;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub enum Test {
    True,
    False,
    All(Vec<Test>),
    Any(Vec<Test>),
    Not(Box<Test>),
    Exists(String),
    Count(String),
    Address {
        field: String,
        part: String,
        mode: String,
        value: String,
    },
    Header {
        field: String,
        mode: String,
        value: String,
    },
    Duplicate(String),
    /// Whether the message or any MIME part declares exactly this content type.
    MimeType(String),
    Envelope {
        part: String,
        mode: String,
        value: String,
    },
}
#[derive(Clone, Debug)]
pub enum Action {
    Keep,
    File(String),
    Copy(String),
    Seen,
    AddKeyword(Keyword),
    Stop,
}
#[derive(Clone, Debug)]
pub struct Statement {
    pub id: String,
    pub test: Test,
    pub actions: Vec<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Truth {
    Match,
    NoMatch,
    Unknown,
}
impl Truth {
    pub fn matched(self) -> bool {
        self == Self::Match
    }
    fn from_bool(value: bool) -> Self {
        if value { Self::Match } else { Self::NoMatch }
    }
    fn not(self) -> Self {
        match self {
            Self::Match => Self::NoMatch,
            Self::NoMatch => Self::Match,
            Self::Unknown => Self::Unknown,
        }
    }
}
pub struct MessageView<'a> {
    pub headers: &'a HeaderRecord,
    pub envelope: Option<&'a str>,
    /// Lowercase content types of every MIME part, when the message's structure is known.
    pub media_types: Option<&'a BTreeSet<String>>,
}

/// The header that names a mailing list. Its fields are counted, not its addresses.
const LIST: &str = "list-id";
pub fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}
impl Test {
    pub fn render(&self) -> String {
        match self {
            Self::True => "true".into(),
            Self::False => "false".into(),
            Self::All(t) | Self::Any(t) => format!(
                "{} ({})",
                if matches!(self, Self::All(_)) {
                    "allof"
                } else {
                    "anyof"
                },
                t.iter().map(Self::render).collect::<Vec<_>>().join(", ")
            ),
            Self::Not(t) => format!("not {}", t.render()),
            Self::Exists(f) => format!("exists {}", quote(f)),
            Self::Count(f) => format!(
                "{} :count \"eq\" :comparator \"i;ascii-numeric\" {} \"1\"",
                if f == LIST { "header" } else { "address" },
                quote(f)
            ),
            Self::Address {
                field,
                part,
                mode,
                value,
            } => format!(
                "address :{part} :{mode} :comparator \"i;ascii-casemap\" {} {}",
                quote(field),
                quote(value)
            ),
            Self::Header { field, mode, value } => format!(
                "header :{mode} :comparator \"i;ascii-casemap\" {} {}",
                quote(field),
                quote(value)
            ),
            Self::Envelope { part, mode, value } => format!(
                "envelope :{part} :{mode} :comparator \"i;ascii-casemap\" \"to\" {}",
                quote(value)
            ),
            Self::Duplicate(handle) => {
                format!("duplicate :header \"message-id\" :handle {}", quote(handle))
            }
            Self::MimeType(value) => format!(
                "header :mime :anychild :contenttype :is :comparator \"i;ascii-casemap\" \"content-type\" {}",
                quote(value)
            ),
        }
    }
    pub fn uses_mime(&self) -> bool {
        match self {
            Self::MimeType(_) => true,
            Self::All(t) | Self::Any(t) => t.iter().any(Self::uses_mime),
            Self::Not(t) => t.uses_mime(),
            _ => false,
        }
    }
    pub fn evaluate(&self, message: &MessageView<'_>, duplicates: &BTreeSet<String>) -> Truth {
        let h = message.headers;
        let addresses = |field: &str| match field {
            "from" => &h.from,
            "to" => &h.to,
            "cc" => &h.cc,
            "delivered-to" => &h.delivered_to,
            "x-original-to" => &h.original_to,
            _ => unreachable!("validated Sieve header"),
        };
        Truth::from_bool(match self {
            Self::True => true,
            Self::False => false,
            Self::All(t) | Self::Any(t) => {
                let all = matches!(self, Self::All(_));
                let values: Vec<_> = t.iter().map(|t| t.evaluate(message, duplicates)).collect();
                return if all && values.contains(&Truth::NoMatch) {
                    Truth::NoMatch
                } else if !all && values.contains(&Truth::Match) {
                    Truth::Match
                } else if values.contains(&Truth::Unknown) {
                    Truth::Unknown
                } else {
                    Truth::from_bool(all)
                };
            }
            Self::Not(t) => return t.evaluate(message, duplicates).not(),
            Self::MimeType(value) => {
                return match message.media_types {
                    Some(types) => Truth::from_bool(types.contains(&value.to_ascii_lowercase())),
                    None => Truth::Unknown,
                };
            }
            Self::Envelope { part, mode, value } => {
                return match message.envelope {
                    Some(recipient) => Truth::from_bool(compare(
                        if part == "domain" {
                            recipient.rsplit_once('@').map(|(_, d)| d).unwrap_or("")
                        } else {
                            recipient
                        },
                        value,
                        mode,
                    )),
                    None => Truth::Unknown,
                };
            }
            Self::Exists(f) if f == "message-id" => h.message_id_hash.is_some(),
            Self::Exists(f) => h.evidence.contains_key(f),
            Self::Count(f) if f == LIST => h.evidence.get(f).is_some_and(|v| v.len() == 1),
            Self::Count(f) => addresses(f).len() == 1,
            Self::Address {
                field,
                part,
                mode,
                value,
            } => addresses(field).iter().any(|a| {
                let v = if part == "domain" {
                    a.address.rsplit_once('@').map(|(_, d)| d).unwrap_or("")
                } else {
                    &a.address
                };
                compare(v, value, mode)
            }),
            Self::Header { field, mode, value } if field == "subject" => {
                compare(&h.subject, value, mode)
            }
            Self::Header { field, mode, value } => h.evidence.get(field).is_some_and(|values| {
                values.iter().any(|raw| {
                    let line = format!("{field}: {raw}");
                    let decoded = mailparse::parse_header(line.as_bytes())
                        .map(|(h, _)| h.get_value())
                        .unwrap_or_default();
                    compare(&decoded, value, mode)
                })
            }),
            Self::Duplicate(handle) => h
                .message_id_hash
                .as_ref()
                .is_some_and(|hash| duplicates.contains(&format!("{handle}/{hash}"))),
        })
    }
}

fn compare(value: &str, pattern: &str, mode: &str) -> bool {
    let value = value.to_ascii_lowercase();
    let pattern = pattern.to_ascii_lowercase();
    match mode {
        "is" => value == pattern,
        "contains" => value.contains(&pattern),
        "matches" => glob(value.as_bytes(), pattern.as_bytes()),
        _ => unreachable!("validated Sieve match type"),
    }
}
/// Whether an extension such as `variables` or `encoded-character` would read
/// something else in `text` than its characters. The user's own `require` can turn
/// these on for a whole script, and no escape works both with and without them.
pub(crate) fn reinterpreted(text: &str) -> bool {
    text.contains("${")
}
/// `text` for a `:matches` pattern that takes every character of it as it is.
pub(crate) fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '*' | '?' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
/// What `mode` says about every value that contains `known`, when any text can stand
/// `before` it or `after` it.
pub(crate) fn compare_within(
    known: &str,
    before: bool,
    after: bool,
    pattern: &str,
    mode: &str,
) -> Truth {
    let pattern = match mode {
        "is" => literal(pattern),
        "contains" => format!("*{}*", literal(pattern)),
        _ => pattern.to_owned(),
    }
    .to_ascii_lowercase();
    let known = known.to_ascii_lowercase();
    let tokens = tokens(pattern.as_bytes());
    // A wildcard at an open end takes whatever stands there.
    let wild = |token: Option<&Token>| token == Some(&Token::Any);
    if (!before || wild(tokens.first()))
        && (!after || wild(tokens.last()))
        && glob(known.as_bytes(), pattern.as_bytes())
    {
        return Truth::Match;
    }
    // Every place in the pattern that some text before `known` leads to.
    let mut at: BTreeSet<usize> = if before {
        (0..=tokens.len()).collect()
    } else {
        [0].into()
    };
    let skip = |at: &mut BTreeSet<usize>| {
        for (i, token) in tokens.iter().enumerate() {
            if *token == Token::Any && at.contains(&i) {
                at.insert(i + 1);
            }
        }
    };
    skip(&mut at);
    for byte in known.bytes() {
        at = (at.iter())
            .filter_map(|&i| match tokens.get(i)? {
                Token::Any => Some(i),
                Token::One => Some(i + 1),
                Token::Byte(b) => (*b == byte).then_some(i + 1),
            })
            .collect();
        skip(&mut at);
    }
    if at.contains(&tokens.len()) || (after && !at.is_empty()) {
        Truth::Unknown
    } else {
        Truth::NoMatch
    }
}
#[derive(PartialEq, Eq)]
enum Token {
    Any,
    One,
    Byte(u8),
}
fn tokens(pattern: &[u8]) -> Vec<Token> {
    let mut pattern = pattern.iter().copied();
    let mut out = vec![];
    while let Some(p) = pattern.next() {
        out.push(match p {
            b'*' => Token::Any,
            b'?' => Token::One,
            b'\\' => Token::Byte(pattern.next().unwrap_or(b'\\')),
            p => Token::Byte(p),
        });
    }
    out
}
/// Sieve's `:matches`. A backslash takes the next character as it is.
fn glob(value: &[u8], pattern: &[u8]) -> bool {
    let mut row = vec![false; value.len() + 1];
    row[0] = true;
    let mut pattern = pattern.iter().copied();
    while let Some(p) = pattern.next() {
        let escaped = if p == b'\\' { pattern.next() } else { None };
        let mut next = vec![false; row.len()];
        if let Some(p) = escaped {
            for i in 1..row.len() {
                next[i] = row[i - 1] && p == value[i - 1];
            }
            row = next;
            continue;
        }
        if p == b'*' {
            next[0] = row[0];
        }
        for i in 1..row.len() {
            next[i] = if p == b'*' {
                row[i] || next[i - 1]
            } else {
                row[i - 1] && (p == b'?' || p == value[i - 1])
            };
        }
        row = next;
    }
    row[value.len()]
}

pub fn render(statements: &[Statement], extensions: &BTreeSet<String>) -> String {
    let mut text = "# Local proof artifact. Provider deployment remains locked.\n".to_owned();
    if !extensions.is_empty() {
        text.push_str(&format!(
            "require [{}];\n",
            extensions
                .iter()
                .map(|s| quote(s))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for s in statements {
        text.push_str(&s.render());
    }
    text
}
impl Statement {
    /// One marked rule as `render` emits it: `\n#@ id\nif test {\n  action;\n}\n`.
    pub fn render(&self) -> String {
        let mut text = format!("\n#@ {}\nif {} {{\n", self.id, self.test.render());
        for a in &self.actions {
            let command = match a {
                Action::Keep => "keep".into(),
                Action::File(f) => format!("fileinto {}", quote(f)),
                Action::Copy(t) => format!("redirect :copy {}", quote(t)),
                Action::Seen => "addflag \"\\\\Seen\"".into(),
                Action::AddKeyword(k) => format!("addflag {}", quote(k.as_str())),
                Action::Stop => "stop".into(),
            };
            text.push_str(&format!("  {command};\n"));
        }
        text.push_str("}\n");
        text
    }
}

// This parser consumes executable Sieve, never the source rule matcher.
pub fn parse(text: &str) -> Result<Vec<Statement>, String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        if c == '#' {
            let line: String = chars.by_ref().take_while(|c| *c != '\n').collect();
            if let Some(id) = line.strip_prefix("@ ") {
                tokens.push(format!("@{id}"));
            }
        } else if c == '"' {
            let mut value = String::from("\"");
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == '"' {
                    closed = true;
                    break;
                }
                value.push(if c == '\\' {
                    chars.next().ok_or("Invalid Sieve escape")?
                } else {
                    c
                });
            }
            if !closed {
                return Err("Unclosed Sieve string".into());
            }
            tokens.push(value);
        } else if "[](){},;".contains(c) {
            tokens.push(c.to_string());
        } else {
            let mut value = c.to_string();
            while chars
                .peek()
                .is_some_and(|c| !c.is_whitespace() && !"[](){},;".contains(*c))
            {
                value.push(chars.next().unwrap());
            }
            tokens.push(value);
        }
    }
    let mut p = Parser { tokens, offset: 0 };
    if p.peek() == Some("require") {
        p.expect("require")?;
        p.expect("[")?;
        while p.peek() != Some("]") {
            p.string()?;
            if p.peek() == Some(",") {
                p.next()?;
            } else {
                break;
            }
        }
        p.expect("]")?;
        p.expect(";")?;
    }
    let mut statements = Vec::new();
    while p.peek().is_some() {
        let id = p
            .next()?
            .strip_prefix('@')
            .ok_or("Missing Sieve rule marker")?
            .to_owned();
        p.expect("if")?;
        let test = p.test()?;
        p.expect("{")?;
        let mut actions = Vec::new();
        while p.peek() != Some("}") {
            let a = match p.next()?.as_str() {
                "keep" => Action::Keep,
                "stop" => Action::Stop,
                "fileinto" => Action::File(p.string()?),
                "redirect" => {
                    p.expect(":copy")?;
                    Action::Copy(p.string()?)
                }
                "addflag" => {
                    let value = p.string()?;
                    if value == "\\Seen" {
                        Action::Seen
                    } else {
                        Action::AddKeyword(Keyword::try_from(value)?)
                    }
                }
                _ => return Err("Unsupported Sieve action".into()),
            };
            p.expect(";")?;
            actions.push(a);
        }
        p.expect("}")?;
        statements.push(Statement { id, test, actions });
    }
    Ok(statements)
}
struct Parser {
    tokens: Vec<String>,
    offset: usize,
}
impl Parser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.offset).map(String::as_str)
    }
    fn next(&mut self) -> Result<String, String> {
        let v = self
            .tokens
            .get(self.offset)
            .cloned()
            .ok_or("Incomplete Sieve output")?;
        self.offset += 1;
        Ok(v)
    }
    fn expect(&mut self, expected: &str) -> Result<(), String> {
        if self.next()? == expected {
            Ok(())
        } else {
            Err("Unsupported or malformed Sieve output".into())
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.next()?
            .strip_prefix('"')
            .map(str::to_owned)
            .ok_or("Expected Sieve string".into())
    }
    fn field(&mut self) -> Result<String, String> {
        let field = self.string()?;
        if !["from", "to", "cc", "delivered-to", "x-original-to"].contains(&field.as_str()) {
            return Err("Unsupported Sieve address field".into());
        }
        Ok(field)
    }
    fn mode(&mut self) -> Result<String, String> {
        match self.next()?.as_str() {
            ":is" => Ok("is".into()),
            ":contains" => Ok("contains".into()),
            ":matches" => Ok("matches".into()),
            _ => Err("Unsupported Sieve match type".into()),
        }
    }
    fn comparator(&mut self, value: &str) -> Result<(), String> {
        self.expect(":comparator")?;
        if self.string()? == value {
            Ok(())
        } else {
            Err("Unsupported Sieve comparator".into())
        }
    }
    /// The rest of a `:count` test after its tag, for a `field` that is there once.
    fn count_of_one(
        &mut self,
        field: impl FnOnce(&mut Self) -> Result<String, String>,
    ) -> Result<String, String> {
        let unsupported = || Err("Unsupported Sieve count".to_owned());
        if self.string()? != "eq" {
            return unsupported();
        }
        self.comparator("i;ascii-numeric")?;
        let field = field(self)?;
        if self.string()? != "1" {
            return unsupported();
        }
        Ok(field)
    }
    fn test(&mut self) -> Result<Test, String> {
        Ok(match self.next()?.as_str() {
            "true" => Test::True,
            "false" => Test::False,
            "not" => Test::Not(Box::new(self.test()?)),
            word @ ("allof" | "anyof") => {
                let all = word == "allof";
                self.expect("(")?;
                let mut tests = vec![self.test()?];
                while self.peek() == Some(",") {
                    self.next()?;
                    tests.push(self.test()?);
                }
                self.expect(")")?;
                if all {
                    Test::All(tests)
                } else {
                    Test::Any(tests)
                }
            }
            "exists" => Test::Exists(self.string()?),
            "duplicate" => {
                self.expect(":header")?;
                if self.string()? != "message-id" {
                    return Err("Unsupported duplicate key".into());
                }
                self.expect(":handle")?;
                Test::Duplicate(self.string()?)
            }
            "header" if self.peek() == Some(":mime") => {
                for tag in [":mime", ":anychild", ":contenttype", ":is"] {
                    self.expect(tag)?;
                }
                self.comparator("i;ascii-casemap")?;
                if self.string()? != "content-type" {
                    return Err("Unsupported MIME header".into());
                }
                Test::MimeType(self.string()?)
            }
            "header" if self.peek() == Some(":count") => {
                self.next()?;
                Test::Count(self.count_of_one(|p| match p.string()? {
                    field if field == LIST => Ok(field),
                    _ => Err("Unsupported Sieve header count".into()),
                })?)
            }
            "header" => {
                let mode = self.mode()?;
                self.comparator("i;ascii-casemap")?;
                Test::Header {
                    field: self.string()?,
                    mode,
                    value: self.string()?,
                }
            }
            "envelope" => {
                let part = self.next()?;
                if part != ":all" && part != ":domain" {
                    return Err("Unsupported envelope address part".into());
                }
                let mode = self.mode()?;
                self.comparator("i;ascii-casemap")?;
                if self.string()? != "to" {
                    return Err("Only current delivery envelope-to is supported".into());
                }
                Test::Envelope {
                    part: part[1..].into(),
                    mode,
                    value: self.string()?,
                }
            }
            "address" => {
                let part = self.next()?;
                if part == ":count" {
                    Test::Count(self.count_of_one(Self::field)?)
                } else {
                    if part != ":all" && part != ":domain" {
                        return Err("Unsupported address part".into());
                    }
                    let mode = self.mode()?;
                    self.comparator("i;ascii-casemap")?;
                    Test::Address {
                        field: self.field()?,
                        part: part[1..].into(),
                        mode,
                        value: self.string()?,
                    }
                }
            }
            _ => return Err("Unsupported Sieve test".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mime_content_type_tests_round_trip_and_unknown_structure_stays_unknown() {
        let test = Test::MimeType("application/pdf".into());
        let text = format!(
            "require [\"mime\"];\n#@ forward.keywords\nif {} {{ keep; }}",
            test.render()
        );
        let parsed = parse(&text).unwrap();
        assert!(matches!(&parsed[0].test, Test::MimeType(t) if t == "application/pdf"));
        let headers = crate::census::parse_headers(
            b"From: a@example.test\r\n\r\n",
            crate::census::Direction::Received,
        )
        .unwrap();
        let types: BTreeSet<String> = ["text/plain".into(), "application/pdf".into()].into();
        let none = BTreeSet::new();
        for (media_types, expected) in [
            (None, Truth::Unknown),
            (Some(&types), Truth::Match),
            (Some(&none), Truth::NoMatch),
        ] {
            let view = MessageView {
                headers: &headers,
                envelope: None,
                media_types,
            };
            assert_eq!(parsed[0].test.evaluate(&view, &BTreeSet::new()), expected);
            assert_eq!(
                Test::Not(Box::new(parsed[0].test.clone())).evaluate(&view, &BTreeSet::new()),
                expected.not()
            );
        }
        for other in [
            "header :mime :anychild :type :is :comparator \"i;ascii-casemap\" \"content-type\" \"application\"",
            "header :mime :contenttype :is :comparator \"i;ascii-casemap\" \"content-type\" \"application/pdf\"",
            "header :mime :anychild :contenttype :is :comparator \"i;ascii-casemap\" \"content-disposition\" \"attachment\"",
        ] {
            assert!(
                parse(&format!("#@ x\nif {other} {{ keep; }}")).is_err(),
                "{other}"
            );
        }
    }
    #[test]
    fn parsed_compound_envelope_unknown_never_becomes_positive_negation() {
        let headers = crate::census::parse_headers(b"From: invented@example.test\r\nTo: route@business.test\r\nDelivered-To: route@business.test\r\n\r\n",crate::census::Direction::Received).unwrap();
        let view = MessageView {
            headers: &headers,
            envelope: None,
            media_types: None,
        };
        let e = "envelope :all :is :comparator \"i;ascii-casemap\" \"to\" \"route@business.test\"";
        for (test, expected) in [
            (e.to_owned(), Truth::Unknown),
            (format!("not {e}"), Truth::Unknown),
            (format!("allof (true, not {e})"), Truth::Unknown),
            (format!("anyof (false, not {e})"), Truth::Unknown),
            (format!("allof (false, {e})"), Truth::NoMatch),
            (format!("anyof (true, {e})"), Truth::Match),
        ] {
            let text = format!("#@ user.test\nif {test} {{ addflag \"$route\"; }}");
            let parsed = parse(&text).unwrap();
            assert_eq!(parsed[0].test.evaluate(&view, &BTreeSet::new()), expected);
        }
        for command in [
            "setflag \"$route\"",
            "removeflag \"$route\"",
            "addflag \"\\\\Recent\"",
            "fileinto :flags \"$route\" \"Orders\"",
        ] {
            assert!(parse(&format!("#@ user.test\nif true {{ {command}; }}")).is_err());
        }
    }
}
