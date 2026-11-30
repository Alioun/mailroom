use super::super::sieve::{self as mailroom, Action, Statement, Test};
use super::ast::{ForeignDest, Placement, Refusal, Script, Stmt};
use super::parse::{lex, line, parse};
use std::collections::BTreeSet;

/// Accounting copies run in their own segment before existing rules; filing runs after them.
pub const SEMANTICS: &str = "mailroom-foreign-composition-v2";
/// Copies ran inside Mailroom's content after existing rules, so an existing stop suppressed
/// them. Records with this semantics stay readable and compensable.
pub const LEGACY_SEMANTICS: &str = "mailroom-foreign-composition-v1";
const MARK: &str = "# mailroom:";
const REQUIRE: Segment = Segment(
    "\n# mailroom:require-begin v1\n",
    "# mailroom:require-end v1\n",
);
const COPY: Segment = Segment("\n# mailroom:copy-begin v1\n", "# mailroom:copy-end v1\n");
/// Extensions the copy segment's guards and actions can use.
const COPY_REQUIRES: &[&str] = &[
    "copy",
    "duplicate",
    "relational",
    "comparator-i;ascii-numeric",
    "envelope",
];
const BLOCK: Segment = Segment("\n# mailroom:block-begin v1\n", "# mailroom:block-end v1\n");
const INCLUDE: Segment = Segment(
    "\n# mailroom:include-begin v1\n",
    "# mailroom:include-end v1\n",
);
pub const OWNED: &str = "# mailroom:owned-script v1\n";

struct Segment(&'static str, &'static str);

/// Mailroom segments located by their exact markers.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Found {
    pub require: bool,
    pub copy: bool,
    pub block: bool,
    pub include: Option<String>,
}

fn located(text: &str) -> Result<(Vec<(usize, usize)>, Found), &'static str> {
    let mut ranges = vec![];
    let mut found = Found::default();
    let mut from = 0;
    while let Some(n) = text[from..].find(MARK) {
        let at = from + n;
        let segment = [&REQUIRE, &COPY, &BLOCK, &INCLUDE]
            .into_iter()
            .find(|s| at >= 1 && text[at - 1..].starts_with(s.0))
            .ok_or("unexpected Mailroom marker")?;
        let body = at - 1 + segment.0.len();
        let next = text[body..]
            .find(MARK)
            .map(|n| body + n)
            .ok_or("Mailroom segment has no end marker")?;
        if !text[next..].starts_with(segment.1) || text.as_bytes()[next - 1] != b'\n' {
            return Err("Mailroom segment end marker is damaged");
        }
        let end = next + segment.1.len();
        let content = &text[body..next];
        match segment.0 {
            s if s == REQUIRE.0 && !found.require => found.require = true,
            s if s == COPY.0 && !found.copy => found.copy = true,
            s if s == BLOCK.0 && !found.block && found.include.is_none() => found.block = true,
            s if s == INCLUDE.0 && !found.block && found.include.is_none() => {
                let name = content
                    .strip_prefix("include :personal \"")
                    .and_then(|v| v.strip_suffix("\";\n"))
                    .filter(|v| !v.contains(['"', '\\']))
                    .ok_or("Mailroom include line is damaged")?;
                found.include = Some(name.into());
            }
            _ => return Err("duplicate Mailroom segment"),
        }
        ranges.push((at - 1, end));
        from = end;
    }
    Ok((ranges, found))
}

/// Separates the exact foreign bytes from Mailroom's marked segments.
pub(crate) fn strip(host: &[u8], script: &str) -> Result<(String, Found), Refusal> {
    let text = std::str::from_utf8(host).map_err(|_| Refusal::Unparseable {
        script: script.into(),
        line: 1,
        detail: "invalid UTF-8",
    })?;
    let damaged = |detail| Refusal::MarkerDamaged {
        script: script.into(),
        detail,
    };
    let (ranges, found) = located(text).map_err(damaged)?;
    let lexed = lex(text).map_err(|(at, detail)| Refusal::Unparseable {
        script: script.into(),
        line: line(text, at),
        detail,
    })?;
    if lexed.opaque.iter().any(|(s, e)| {
        ranges
            .iter()
            .any(|(a, b)| s < b && a < e && (s < a || e > b))
    }) {
        return Err(damaged("Mailroom marker inside foreign string or comment"));
    }
    let mut foreign = String::with_capacity(text.len());
    let mut at = 0;
    for (s, e) in &ranges {
        foreign.push_str(&text[at..*s]);
        at = *e;
    }
    foreign.push_str(&text[at..]);
    Ok((foreign, found))
}

pub(crate) fn parse_foreign(foreign: &str, script: &str) -> Result<Script, Refusal> {
    parse(foreign).map_err(|(at, detail)| Refusal::Unparseable {
        script: script.into(),
        line: line(foreign, at),
        detail,
    })
}

pub(crate) struct Composed {
    pub host: Vec<u8>,
    pub owned: Option<(String, Vec<u8>)>,
}

/// Mailroom's executable divided by where each part runs in the composed order.
pub(super) struct Split<'a> {
    head: &'a str,
    requires: BTreeSet<String>,
    /// Accounting copies, each guarded by the negated tests of every Mailroom rule that could
    /// stop processing before it, so a copy runs exactly when it ran in Mailroom's own order.
    pub copies: Vec<Statement>,
    /// Every other rule, verbatim and in order. They run after the existing rules.
    pub filing: Vec<&'a str>,
}

fn negate(test: Test) -> Test {
    match test {
        Test::Not(inner) => *inner,
        other => Test::Not(Box::new(other)),
    }
}

pub(super) fn split(executable: &str) -> Result<Split<'_>, Refusal> {
    let invalid = |_| Refusal::MailroomContentInvalid;
    let own = parse(executable).map_err(|_| Refusal::MailroomContentInvalid)?;
    let body_start = executable[own.require_end..]
        .find("\n#@ ")
        .map_or(executable.len(), |n| own.require_end + n);
    let mut starts: Vec<usize> = executable[body_start..]
        .match_indices("\n#@ ")
        .map(|(i, _)| body_start + i)
        .collect();
    if mailroom::parse(executable).map_err(invalid)?.len() != starts.len() {
        return Err(Refusal::MailroomContentInvalid);
    }
    starts.push(executable.len());
    let mut out = Split {
        head: &executable[..body_start],
        requires: own.requires,
        copies: vec![],
        filing: vec![],
    };
    let mut guard = vec![];
    for w in starts.windows(2) {
        let section = &executable[w[0]..w[1]];
        let Ok([statement]) =
            <[Statement; 1]>::try_from(mailroom::parse(section).map_err(invalid)?)
        else {
            return Err(Refusal::MailroomContentInvalid);
        };
        let copies = statement
            .actions
            .iter()
            .filter(|a| matches!(a, Action::Copy(_)))
            .count();
        if copies > 0 && copies == statement.actions.len() {
            let test = if guard.is_empty() {
                statement.test
            } else {
                Test::All(guard.iter().cloned().chain([statement.test]).collect())
            };
            out.copies.push(Statement { test, ..statement });
        } else if copies > 0 {
            return Err(Refusal::MailroomContentInvalid);
        } else {
            if statement.actions.iter().any(|a| matches!(a, Action::Stop)) {
                guard.push(negate(statement.test));
            }
            out.filing.push(section);
        }
    }
    Ok(out)
}

fn stmt_rejects(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Disposition(ForeignDest::Reject) => true,
        Stmt::Unknown { rejects: true, .. } => true,
        Stmt::Conditional(branches) => branches.iter().any(|b| stmt_rejects(&b.body)),
        _ => false,
    })
}

impl Script {
    /// Pigeonhole's action-conflict rules forbid reject beside an earlier redirect, and a
    /// failed script falls back to keep, so a copy that ran first could change where a rejected
    /// message lands. Inferred from Pigeonhole's documented behavior; unverified at mailbox.org.
    pub(super) fn refuse_reject_after_copies(
        &self,
        script: &str,
        split: &Split<'_>,
    ) -> Result<(), Refusal> {
        match self.rules.iter().find(|r| stmt_rejects(&r.stmts)) {
            Some(rule) if !split.copies.is_empty() => Err(Refusal::UnsafeRule {
                script: script.into(),
                rule: rule.name.clone(),
                line: rule.line,
                detail: "rejects, which conflicts with an accounting copy that already ran",
            }),
            _ => Ok(()),
        }
    }
}

/// Adds OX's rule comment before each Mailroom rule so the OX editor can list it.
fn annotate(body: &str, next: &mut u64) -> String {
    let mut out = String::with_capacity(body.len() + 64);
    for row in body.split_inclusive('\n') {
        if let Some(id) = row.strip_prefix("#@ ") {
            out.push_str(&format!(
                "## Flag: |UniqueId:{next}|Rulename: Mailroom {}\n",
                id.trim_end()
            ));
            *next += 1;
        }
        out.push_str(row);
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Inserts Mailroom's missing requirements after the leading foreign `require` commands, then
/// the accounting-copy segment before the first foreign rule, and appends Mailroom's filing
/// after every foreign rule. Foreign bytes are never rewritten.
pub(crate) fn compose(
    foreign: &str,
    script: &Script,
    placement: &Placement,
    executable: &str,
    host_name: &str,
) -> Result<Composed, Refusal> {
    if executable.contains(MARK) {
        return Err(Refusal::MailroomContentInvalid);
    }
    let split = split(executable)?;
    script.refuse_reject_after_copies(host_name, &split)?;
    let mut next = script.unique_ids.iter().max().map_or(0, |m| m + 1);
    let copies = if split.copies.is_empty() {
        String::new()
    } else {
        let body: String = split.copies.iter().map(Statement::render).collect();
        format!("{}{}{}", COPY.0, annotate(&body, &mut next), COPY.1)
    };
    let filing = split.filing.concat();
    let (needed, tail): (BTreeSet<String>, String) = match placement {
        Placement::Block {} => (
            split.requires.clone(),
            format!("{}{}{}", BLOCK.0, annotate(&filing, &mut next), BLOCK.1),
        ),
        Placement::Include { script: name } => {
            if name.contains(['"', '\\']) {
                return Err(Refusal::InvalidPlacement);
            }
            let mut needed = BTreeSet::from(["include".into()]);
            if !split.copies.is_empty() {
                needed.extend(
                    split
                        .requires
                        .iter()
                        .filter(|r| COPY_REQUIRES.contains(&r.as_str()))
                        .cloned(),
                );
            }
            (
                needed,
                format!("{}include :personal \"{name}\";\n{}", INCLUDE.0, INCLUDE.1),
            )
        }
    };
    let missing: Vec<String> = needed
        .difference(&script.requires)
        .map(|r| mailroom::quote(r))
        .collect();
    let mut host = String::with_capacity(foreign.len() + copies.len() + tail.len() + 128);
    host.push_str(&foreign[..script.require_end]);
    if !missing.is_empty() {
        host.push_str(&format!(
            "{}require [{}];\n{}",
            REQUIRE.0,
            missing.join(", "),
            REQUIRE.1
        ));
    }
    host.push_str(&copies);
    host.push_str(&foreign[script.require_end..]);
    host.push_str(&tail);
    let (round_trip, _) = strip(host.as_bytes(), host_name)?;
    if round_trip != foreign || parse(&host).is_err() {
        return Err(Refusal::MailroomContentInvalid);
    }
    Ok(Composed {
        host: host.into_bytes(),
        owned: placement.owned().map(|name| {
            (
                name.to_owned(),
                format!("{OWNED}{}{filing}", split.head).into_bytes(),
            )
        }),
    })
}
