use super::super::sieve::{MessageView, Test, Truth};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    Include { script: String },
    Block {},
}

impl Placement {
    pub fn valid_for(&self, host: &str) -> bool {
        match self {
            Self::Include { script } => {
                script != host
                    && script.len() <= 128
                    && !script.contains(['"', '\\'])
                    && crate::census::sieve::valid_script_name(script)
            }
            Self::Block {} => true,
        }
    }

    pub fn owned(&self) -> Option<&str> {
        match self {
            Self::Include { script } => Some(script),
            Self::Block {} => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Refusal {
    PlacementUnchosen,
    InvalidPlacement,
    HostMissing {
        script: String,
    },
    HostInactive {
        script: String,
        active: Option<String>,
    },
    Unparseable {
        script: String,
        line: usize,
        detail: &'static str,
    },
    MarkerDamaged {
        script: String,
        detail: &'static str,
    },
    OwnedNameForeign {
        script: String,
    },
    UnsafeRule {
        script: String,
        rule: String,
        line: usize,
        detail: &'static str,
    },
    MailroomUnreachable {
        script: String,
        rule: String,
        line: usize,
    },
    MailroomContentInvalid,
    ProofBlocked,
    NothingToRemove,
    /// Mailroom's rules for single lists differ from what it wrote.
    FilingEdited {
        script: String,
    },
    /// The user's own rules differ from those in the review.
    ExistingRulesChanged {
        script: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ForeignDest {
    Inbox,
    Folder { name: String },
    Discard,
    Redirect,
    Reject,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ForeignRule {
    pub index: usize,
    pub name: String,
    pub line: usize,
    pub may_stop: bool,
    pub dispositions: Vec<ForeignDest>,
}

#[derive(Clone, Debug)]
pub(super) enum Arg {
    Strings(Vec<String>),
    Number,
    Tag(String),
}

#[derive(Clone, Debug)]
pub(super) struct Node {
    pub name: String,
    pub args: Vec<Arg>,
    pub tests: Vec<Node>,
}

#[derive(Clone, Debug)]
pub(super) struct Command {
    pub name: String,
    pub args: Vec<Arg>,
    pub tests: Vec<Node>,
    pub block: Option<Vec<Command>>,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug)]
pub(super) enum ForeignTest {
    Not(Box<ForeignTest>),
    AllOf(Vec<ForeignTest>),
    AnyOf(Vec<ForeignTest>),
    Modeled(Test),
    Unmodeled,
}

impl ForeignTest {
    /// Evaluates a lowered foreign test three-valued over the proof's modeled subset.
    pub(super) fn evaluate(&self, view: &MessageView<'_>) -> Truth {
        match self {
            Self::Not(inner) => match inner.evaluate(view) {
                Truth::Match => Truth::NoMatch,
                Truth::NoMatch => Truth::Match,
                Truth::Unknown => Truth::Unknown,
            },
            Self::AllOf(children) | Self::AnyOf(children) => {
                let (decisive, other) = if matches!(self, Self::AllOf(_)) {
                    (Truth::NoMatch, Truth::Match)
                } else {
                    (Truth::Match, Truth::NoMatch)
                };
                let mut has_unknown = false;
                for child in children {
                    let v = child.evaluate(view);
                    if v == decisive {
                        return decisive;
                    }
                    if v == Truth::Unknown {
                        has_unknown = true;
                    }
                }
                if has_unknown { Truth::Unknown } else { other }
            }
            Self::Modeled(test) => test.evaluate(view, &BTreeSet::new()),
            Self::Unmodeled => Truth::Unknown,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Branch {
    pub test: Option<ForeignTest>,
    pub literal: Option<bool>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug)]
pub(super) enum Stmt {
    Conditional(Vec<Branch>),
    Disposition(ForeignDest),
    Stop,
    Passive,
    Include { start: usize },
    Unknown { start: usize, rejects: bool },
}

pub(super) struct Rule {
    pub stmts: Vec<Stmt>,
    pub name: String,
    pub line: usize,
}

pub(crate) struct Script {
    pub(super) requires: BTreeSet<String>,
    pub(super) require_end: usize,
    pub(super) rules: Vec<Rule>,
    pub(super) unique_ids: Vec<u64>,
}

const PASSIVE: &[&str] = &[
    "addflag",
    "setflag",
    "removeflag",
    "set",
    "vacation",
    "notify",
    "addheader",
    "deleteheader",
    "fileinto",
    "redirect",
];

fn tag(args: &[Arg], name: &str) -> bool {
    args.iter().any(|a| matches!(a, Arg::Tag(t) if t == name))
}

fn disposition(c: &Command) -> Option<ForeignDest> {
    // The folder comes last, after tags such as `:flags` with their own strings.
    let folder = c.args.iter().rev().find_map(|a| match a {
        Arg::Strings(s) => s.first().cloned(),
        _ => None,
    });
    match c.name.as_str() {
        "keep" => Some(ForeignDest::Inbox),
        "discard" => Some(ForeignDest::Discard),
        "reject" | "ereject" => Some(ForeignDest::Reject),
        "fileinto" if !tag(&c.args, "copy") => Some(match folder {
            Some(name) if name.eq_ignore_ascii_case("INBOX") => ForeignDest::Inbox,
            Some(name) => ForeignDest::Folder { name },
            None => ForeignDest::Inbox,
        }),
        "redirect" if !tag(&c.args, "copy") => Some(ForeignDest::Redirect),
        _ => None,
    }
}

fn raw_rejects(commands: &[Command]) -> bool {
    commands.iter().any(|c| {
        matches!(c.name.as_str(), "reject" | "ereject")
            || c.block.as_deref().is_some_and(raw_rejects)
    })
}

fn strings(arg: Option<&Arg>) -> Option<&[String]> {
    match arg {
        Some(Arg::Strings(s)) => Some(s),
        _ => None,
    }
}

/// Fields that an address test can evaluate.
const ADDRESSES: [&str; 5] = ["from", "to", "cc", "delivered-to", "x-original-to"];

/// The one form of `:count` that Mailroom writes: the field holds a single address,
/// or the message has a single `List-Id` header.
fn single(node: &Node) -> Option<Test> {
    use Arg::{Strings, Tag};
    let [
        Tag(count),
        Strings(relation),
        Tag(comparator),
        Strings(numeric),
        Strings(fields),
        Strings(keys),
    ] = node.args.as_slice()
    else {
        return None;
    };
    let [field] = fields.as_slice() else {
        return None;
    };
    let field = field.to_ascii_lowercase();
    let counted = match node.name.as_str() {
        "address" => ADDRESSES.contains(&field.as_str()),
        "header" => field == "list-id",
        _ => false,
    };
    (counted
        && count == "count"
        && *relation == ["eq"]
        && comparator == "comparator"
        && *numeric == ["i;ascii-numeric"]
        && *keys == ["1"])
    .then_some(Test::Count(field))
}

fn leaf(node: &Node) -> Option<Test> {
    if !node.tests.is_empty() {
        return None;
    }
    if let Some(test) = single(node) {
        return Some(test);
    }
    let mut mode = "is";
    let mut part = "all";
    let mut tagged = false;
    let mut lists: Vec<&[String]> = vec![];
    let mut args = node.args.iter();
    while let Some(a) = args.next() {
        match a {
            Arg::Tag(t) => {
                tagged = true;
                match t.as_str() {
                    "is" | "contains" | "matches" => mode = t,
                    "all" | "domain" => part = t,
                    "comparator" => {
                        if strings(args.next())? != ["i;ascii-casemap"] {
                            return None;
                        }
                    }
                    _ => return None,
                }
            }
            Arg::Strings(s) => lists.push(s),
            Arg::Number => return None,
        }
    }
    let combine = |tests: Vec<Test>| Some(Test::Any(tests));
    let captured = |field: &str| {
        // Scans from before Mailroom read this header do not say that it was absent.
        !["message-id", "x-simplelogin-original-list-unsubscribe-post"].contains(&field)
            && crate::census::HEADER_FIELDS
                .iter()
                .any(|h| h.eq_ignore_ascii_case(field))
    };
    match (node.name.as_str(), lists.as_slice()) {
        ("true", []) if !tagged => Some(Test::True),
        ("false", []) if !tagged => Some(Test::False),
        ("header", [fields, keys]) if part == "all" => {
            let mut tests = vec![];
            for f in *fields {
                let f = f.to_ascii_lowercase();
                if !captured(&f) {
                    return None;
                }
                for k in *keys {
                    tests.push(Test::Header {
                        field: f.clone(),
                        mode: mode.into(),
                        value: k.clone(),
                    });
                }
            }
            combine(tests)
        }
        ("address", [fields, keys]) => {
            let mut tests = vec![];
            for f in *fields {
                let f = f.to_ascii_lowercase();
                if !ADDRESSES.contains(&f.as_str()) {
                    return None;
                }
                for k in *keys {
                    tests.push(Test::Address {
                        field: f.clone(),
                        part: part.into(),
                        mode: mode.into(),
                        value: k.clone(),
                    });
                }
            }
            combine(tests)
        }
        ("envelope", [fields, keys]) if fields.iter().all(|f| f.eq_ignore_ascii_case("to")) => {
            combine(
                keys.iter()
                    .map(|k| Test::Envelope {
                        part: part.into(),
                        mode: mode.into(),
                        value: k.clone(),
                    })
                    .collect(),
            )
        }
        ("exists", [fields]) if !tagged => {
            let mut tests = vec![];
            for f in *fields {
                let f = f.to_ascii_lowercase();
                if !captured(&f) && f != "message-id" {
                    return None;
                }
                tests.push(Test::Exists(f));
            }
            Some(Test::All(tests))
        }
        _ => None,
    }
}

pub(super) fn lower_test(node: &Node) -> ForeignTest {
    let plain = node.args.is_empty();
    match node.name.as_str() {
        "not" if plain && node.tests.len() == 1 => {
            ForeignTest::Not(Box::new(lower_test(&node.tests[0])))
        }
        "allof" if plain && !node.tests.is_empty() => {
            ForeignTest::AllOf(node.tests.iter().map(lower_test).collect())
        }
        "anyof" if plain && !node.tests.is_empty() => {
            ForeignTest::AnyOf(node.tests.iter().map(lower_test).collect())
        }
        _ => leaf(node).map_or(ForeignTest::Unmodeled, ForeignTest::Modeled),
    }
}

pub(super) fn lower_commands(commands: Vec<Command>) -> Vec<Stmt> {
    let mut out = vec![];
    let mut iter = commands.into_iter().peekable();
    while let Some(cmd) = iter.next() {
        if cmd.name == "if" {
            let mut branches = Vec::new();
            branches.push(lower_branch(cmd));
            while let Some(next_cmd) = iter.next_if(|c| matches!(c.name.as_str(), "elsif" | "else"))
            {
                branches.push(lower_branch(next_cmd));
            }
            out.push(Stmt::Conditional(branches));
            continue;
        }
        let stmt = if cmd.name == "include" {
            Stmt::Include { start: cmd.start }
        } else if cmd.block.is_some() {
            let rejects = matches!(cmd.name.as_str(), "reject" | "ereject")
                || cmd.block.as_deref().is_some_and(raw_rejects);
            Stmt::Unknown {
                start: cmd.start,
                rejects,
            }
        } else if matches!(cmd.name.as_str(), "stop" | "return") {
            Stmt::Stop
        } else if let Some(dest) = disposition(&cmd) {
            // `:flags` does more than file, like a flag command before it.
            if tag(&cmd.args, "flags") {
                out.push(Stmt::Passive);
            }
            Stmt::Disposition(dest)
        } else if PASSIVE.contains(&cmd.name.as_str()) {
            Stmt::Passive
        } else {
            Stmt::Unknown {
                start: cmd.start,
                rejects: false,
            }
        };
        out.push(stmt);
    }
    out
}

fn lower_branch(cmd: Command) -> Branch {
    if cmd.name == "else" {
        return Branch {
            test: None,
            literal: None,
            body: lower_commands(cmd.block.unwrap_or_default()),
        };
    }
    let raw = &cmd.tests[0];
    let literal = (raw.args.is_empty() && raw.tests.is_empty())
        .then(|| match raw.name.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
        .flatten();
    Branch {
        test: Some(lower_test(raw)),
        literal,
        body: lower_commands(cmd.block.unwrap_or_default()),
    }
}
