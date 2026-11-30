use super::ast::{Arg, Command, Node, Rule, Script, lower_commands};
use std::collections::BTreeSet;

const DEPTH: usize = 32;
pub(super) type Failure = (usize, &'static str);

pub(super) fn line(text: &str, offset: usize) -> usize {
    text.as_bytes()[..offset.min(text.len())]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Tag(String),
    Number(u64),
    Str(String),
    Punct(u8),
}

struct Token {
    tok: Tok,
    start: usize,
    end: usize,
}

pub(super) struct Lexed {
    tokens: Vec<Token>,
    comments: Vec<(usize, usize)>,
    pub opaque: Vec<(usize, usize)>,
}

pub(super) fn lex(text: &str) -> Result<Lexed, Failure> {
    let b = text.as_bytes();
    let mut out = Lexed {
        tokens: vec![],
        comments: vec![],
        opaque: vec![],
    };
    let mut i = 0;
    let text_of = |v: Vec<u8>, at: usize| String::from_utf8(v).map_err(|_| (at, "invalid UTF-8"));
    while i < b.len() {
        let start = i;
        let tok = match b[i] {
            b' ' | b'\t' | b'\r' | b'\n' => {
                i += 1;
                continue;
            }
            b'#' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                out.comments.push((start, i));
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let end = text[i + 2..]
                    .find("*/")
                    .ok_or((start, "unclosed bracket comment"))?;
                i += end + 4;
                out.opaque.push((start, i));
                continue;
            }
            b'"' => {
                i += 1;
                let mut v = vec![];
                loop {
                    match b.get(i) {
                        None => return Err((start, "unclosed string")),
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\\') => {
                            v.push(*b.get(i + 1).ok_or((start, "unclosed string"))?);
                            i += 2;
                        }
                        Some(c) => {
                            v.push(*c);
                            i += 1;
                        }
                    }
                }
                out.opaque.push((start, i));
                Tok::Str(text_of(v, start)?)
            }
            c @ (b'[' | b']' | b'(' | b')' | b'{' | b'}' | b',' | b';') => {
                i += 1;
                Tok::Punct(c)
            }
            b':' => {
                i += 1;
                while i < b.len() && word(b[i]) {
                    i += 1;
                }
                if i == start + 1 || !b[start + 1].is_ascii_alphabetic() && b[start + 1] != b'_' {
                    return Err((start, "invalid tag"));
                }
                Tok::Tag(text[start + 1..i].to_ascii_lowercase())
            }
            c if c.is_ascii_digit() => {
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                let mut n: u64 = text[start..i]
                    .parse()
                    .map_err(|_| (start, "invalid number"))?;
                let scale = match b.get(i).map(u8::to_ascii_uppercase) {
                    Some(b'K') => 1 << 10,
                    Some(b'M') => 1 << 20,
                    Some(b'G') => 1 << 30,
                    _ => 1,
                };
                if scale > 1 {
                    i += 1;
                    n = n.checked_mul(scale).ok_or((start, "invalid number"))?;
                }
                Tok::Number(n)
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                while i < b.len() && word(b[i]) {
                    i += 1;
                }
                let ident = text[start..i].to_ascii_lowercase();
                if ident == "text" && b.get(i) == Some(&b':') {
                    i += 1;
                    while matches!(b.get(i), Some(b' ' | b'\t')) {
                        i += 1;
                    }
                    if b.get(i) == Some(&b'#') {
                        while i < b.len() && b[i] != b'\n' {
                            i += 1;
                        }
                    }
                    if b.get(i) == Some(&b'\r') {
                        i += 1;
                    }
                    if b.get(i) != Some(&b'\n') {
                        return Err((start, "malformed multi-line string"));
                    }
                    i += 1;
                    let mut v = vec![];
                    loop {
                        if i >= b.len() {
                            return Err((start, "unclosed multi-line string"));
                        }
                        let end = text[i..].find('\n').map(|n| i + n + 1).unwrap_or(b.len());
                        let row = &b[i..end];
                        let bare = row.strip_suffix(b"\n").unwrap_or(row);
                        let bare = bare.strip_suffix(b"\r").unwrap_or(bare);
                        i = end;
                        if bare == b"." {
                            break;
                        }
                        v.extend_from_slice(row.strip_prefix(b"..").map_or(row, |_| &row[1..]));
                    }
                    out.opaque.push((start, i));
                    Tok::Str(text_of(v, start)?)
                } else {
                    Tok::Ident(ident)
                }
            }
            _ => return Err((start, "unexpected character")),
        };
        out.tokens.push(Token { tok, start, end: i });
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [Token],
    i: usize,
    depth: usize,
    end: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.i).map(|t| &t.tok)
    }

    fn at(&self) -> usize {
        self.tokens.get(self.i).map(|t| t.start).unwrap_or(self.end)
    }

    fn punct(&mut self, c: u8) -> Result<usize, Failure> {
        match self.tokens.get(self.i) {
            Some(Token {
                tok: Tok::Punct(p),
                end,
                ..
            }) if *p == c => {
                self.i += 1;
                Ok(*end)
            }
            _ => Err((self.at(), "malformed command")),
        }
    }

    fn deeper(&mut self) -> Result<(), Failure> {
        self.depth += 1;
        if self.depth > DEPTH {
            return Err((self.at(), "nesting too deep"));
        }
        Ok(())
    }

    fn commands(&mut self, top: bool) -> Result<Vec<Command>, Failure> {
        let mut out = vec![];
        loop {
            match self.peek() {
                None if top => return Ok(out),
                None => return Err((self.end, "unclosed block")),
                Some(Tok::Punct(b'}')) if !top => return Ok(out),
                _ => out.push(self.command()?),
            }
        }
    }

    fn command(&mut self) -> Result<Command, Failure> {
        let start = self.at();
        let Some(Tok::Ident(name)) = self.peek().cloned() else {
            return Err((start, "expected command"));
        };
        self.i += 1;
        let (args, tests) = self.arguments()?;
        let (block, end) = if self.peek() == Some(&Tok::Punct(b'{')) {
            self.i += 1;
            self.deeper()?;
            let block = self.commands(false)?;
            self.depth -= 1;
            (Some(block), self.punct(b'}')?)
        } else {
            (None, self.punct(b';')?)
        };
        Ok(Command {
            name,
            args,
            tests,
            block,
            start,
            end,
        })
    }

    fn arguments(&mut self) -> Result<(Vec<Arg>, Vec<Node>), Failure> {
        let mut args = vec![];
        loop {
            match self.peek().cloned() {
                Some(Tok::Str(s)) => {
                    self.i += 1;
                    args.push(Arg::Strings(vec![s]));
                }
                Some(Tok::Number(_)) => {
                    self.i += 1;
                    args.push(Arg::Number);
                }
                Some(Tok::Tag(t)) => {
                    self.i += 1;
                    args.push(Arg::Tag(t));
                }
                Some(Tok::Punct(b'[')) => {
                    self.i += 1;
                    let mut list = vec![];
                    loop {
                        let Some(Tok::Str(s)) = self.peek().cloned() else {
                            return Err((self.at(), "malformed string list"));
                        };
                        self.i += 1;
                        list.push(s);
                        if self.peek() == Some(&Tok::Punct(b',')) {
                            self.i += 1;
                        } else {
                            break;
                        }
                    }
                    self.punct(b']')?;
                    args.push(Arg::Strings(list));
                }
                _ => break,
            }
        }
        let tests = match self.peek() {
            Some(Tok::Ident(_)) => vec![self.test()?],
            Some(Tok::Punct(b'(')) => {
                self.i += 1;
                let mut tests = vec![self.test()?];
                while self.peek() == Some(&Tok::Punct(b',')) {
                    self.i += 1;
                    tests.push(self.test()?);
                }
                self.punct(b')')?;
                tests
            }
            _ => vec![],
        };
        Ok((args, tests))
    }

    fn test(&mut self) -> Result<Node, Failure> {
        let Some(Tok::Ident(name)) = self.peek().cloned() else {
            return Err((self.at(), "expected test"));
        };
        self.i += 1;
        self.deeper()?;
        let (args, tests) = self.arguments()?;
        self.depth -= 1;
        Ok(Node { name, args, tests })
    }
}

fn structure(commands: &[Command], top: bool) -> Result<(), Failure> {
    let mut leading = top;
    for (i, c) in commands.iter().enumerate() {
        let previous = i.checked_sub(1).map(|p| commands[p].name.as_str());
        match c.name.as_str() {
            "require" if leading => {
                if !matches!(c.args.as_slice(), [Arg::Strings(_)])
                    || !c.tests.is_empty()
                    || c.block.is_some()
                {
                    return Err((c.start, "malformed require"));
                }
                continue;
            }
            "require" => return Err((c.start, "require after other commands")),
            "if" | "elsif" => {
                if c.name == "elsif" && !matches!(previous, Some("if" | "elsif")) {
                    return Err((c.start, "elsif without if"));
                }
                if c.tests.len() != 1 || !c.args.is_empty() || c.block.is_none() {
                    return Err((c.start, "malformed condition"));
                }
            }
            "else" => {
                if !matches!(previous, Some("if" | "elsif"))
                    || !c.tests.is_empty()
                    || !c.args.is_empty()
                    || c.block.is_none()
                {
                    return Err((c.start, "malformed else"));
                }
            }
            _ => {}
        }
        leading = false;
        if let Some(block) = &c.block {
            structure(block, false)?;
        }
    }
    Ok(())
}

fn rule_name(text: &str, comments: &[(usize, usize)], from: usize, to: usize) -> Option<String> {
    comments
        .iter()
        .rev()
        .filter(|(s, _)| *s >= from && *s < to)
        .find_map(|(s, e)| {
            let c = &text[*s..*e];
            c.starts_with("## Flag:")
                .then(|| c.split_once("Rulename:").map(|(_, n)| n.trim().to_owned()))
                .flatten()
        })
}

pub(crate) fn parse(text: &str) -> Result<Script, Failure> {
    let lexed = lex(text)?;
    let mut parser = Parser {
        tokens: &lexed.tokens,
        i: 0,
        depth: 0,
        end: text.len(),
    };
    let commands = parser.commands(true)?;
    structure(&commands, true)?;
    let mut requires = BTreeSet::new();
    let mut require_end = 0;
    let mut rest = commands.into_iter().peekable();
    while let Some(c) = rest.next_if(|c| c.name == "require") {
        if let [Arg::Strings(list)] = c.args.as_slice() {
            requires.extend(list.iter().cloned());
        }
        let line_end = text[c.end..]
            .find('\n')
            .map(|n| c.end + n + 1)
            .unwrap_or(text.len());
        require_end = if lexed
            .tokens
            .iter()
            .any(|t| t.start >= c.end && t.start < line_end)
        {
            c.end
        } else {
            line_end
        };
    }
    let mut raw_rules: Vec<(String, usize, Vec<Command>)> = vec![];
    let mut previous_end = require_end;
    for c in rest {
        if matches!(c.name.as_str(), "elsif" | "else") {
            let (_, _, group) = raw_rules.last_mut().expect("validated chain");
            previous_end = c.end;
            group.push(c);
            continue;
        }
        let index = raw_rules.len() + 1;
        let name = rule_name(text, &lexed.comments, previous_end, c.start)
            .unwrap_or_else(|| format!("Rule {index}"));
        previous_end = c.end;
        raw_rules.push((name, line(text, c.start), vec![c]));
    }
    let rules = raw_rules
        .into_iter()
        .map(|(name, line, commands)| Rule {
            stmts: lower_commands(commands),
            name,
            line,
        })
        .collect();
    let unique_ids = lexed
        .comments
        .iter()
        .filter_map(|(s, e)| {
            let c = &text[*s..*e];
            let id = c.strip_prefix("## Flag:")?.split_once("UniqueId:")?.1;
            id.split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|v| v.parse().ok())
        })
        .collect();
    Ok(Script {
        requires,
        require_end,
        rules,
        unique_ids,
    })
}
