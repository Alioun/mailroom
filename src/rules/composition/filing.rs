//! Filing rules for single mailing lists. Each one names one list at one receiving
//! address, so all other mail lands where it did before. They live in marked segments
//! of their own, next to the copies and the workspace rules, and never touch those.
use super::super::sieve::{self as mailroom, Action, MessageView, Statement, Test, Truth};
use super::analyze::flow_with;
use super::ast::{ForeignDest, ForeignTest, Refusal, Script, Stmt};
use super::parse::parse;
use super::rewrite::{
    BLOCK, COPY, EXCEPTION, FILING, FILING_REQUIRE, Found, INCLUDE, REQUIRE, Segment, annotate,
    located, parse_foreign, rules_before, strip,
};
use crate::census::HeaderRecord;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The rule that files one list, in full.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListRule {
    pub id: String,
    /// The part of the `List-Id` header that names the list, with its angle
    /// brackets when the header has them.
    pub list_id: String,
    pub recipient: String,
    pub folder: String,
    /// Whether it runs before the user's own rules, as an exception to one of them.
    pub exception: bool,
}
impl ListRule {
    /// How the `List-Id` header has to match, and against what.
    fn list(&self) -> (&'static str, String) {
        // The name before the identifier can quote another list, so only the end counts.
        if self.list_id.starts_with('<') {
            ("matches", format!("*{}", mailroom::literal(&self.list_id)))
        } else {
            ("is", self.list_id.clone())
        }
    }
    fn statement(&self) -> Statement {
        let (mode, value) = self.list();
        Statement {
            id: self.id.clone(),
            test: Test::All(vec![
                Test::Header {
                    field: "list-id".into(),
                    mode: mode.into(),
                    value,
                },
                // Mail that names two lists belongs to neither for certain.
                Test::Count("list-id".into()),
                // The one header that proves the receiving address to Mailroom. `To` can
                // name several addresses, so mail without a delivery record stays put.
                Test::Address {
                    field: "delivered-to".into(),
                    part: "all".into(),
                    mode: "is".into(),
                    value: self.recipient.clone(),
                },
                // Forwarded mail can carry the record of an earlier address as well.
                Test::Count("delivered-to".into()),
            ]),
            // The message is moved and stays unread.
            actions: vec![Action::File(self.folder.clone()), Action::Stop],
        }
    }
    /// The rule as it stands in the script.
    pub fn text(&self) -> String {
        self.statement().render().trim_start().into()
    }
    /// A script that holds only this rule, to run it in a real Sieve engine.
    pub fn script(&self) -> String {
        format!("{REQUIRED}{}", self.text())
    }
    pub(crate) fn matches(&self, headers: &HeaderRecord) -> bool {
        self.statement()
            .test
            .evaluate(&view(headers), &BTreeSet::new())
            == Truth::Match
    }
    /// What a test of one header says about every message that this rule files. It
    /// knows the end of the one `List-Id` and the one receiving address. Any other
    /// text can stand around them, and any other header is unknown.
    fn guarantees(&self, test: &Test) -> Truth {
        let list = self.list_id.as_str();
        match test {
            Test::Exists(field) | Test::Count(field)
                if ["list-id", "delivered-to"].contains(&field.as_str()) =>
            {
                Truth::Match
            }
            Test::Header { field, mode, value } if field == "list-id" => {
                mailroom::compare_within(list, list.starts_with('<'), false, value, mode)
            }
            Test::Header { field, mode, value } if field == "delivered-to" => {
                mailroom::compare_within(&self.recipient, true, true, value, mode)
            }
            Test::Address {
                field,
                part,
                mode,
                value,
            } if field == "delivered-to" => {
                let domain = self.recipient.rsplit_once('@').map_or("", |(_, d)| d);
                let known = if part == "domain" {
                    domain
                } else {
                    &self.recipient
                };
                mailroom::compare_within(known, false, false, value, mode)
            }
            _ => Truth::Unknown,
        }
    }
}
fn view(headers: &HeaderRecord) -> MessageView<'_> {
    MessageView {
        headers,
        envelope: None,
        media_types: None,
    }
}

/// A rule found under a Mailroom ID, which may differ from what Mailroom wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FoundRule {
    pub text: String,
    pub exception: bool,
}
impl FoundRule {
    pub(crate) fn is(&self, rule: &ListRule) -> bool {
        self.exception == rule.exception && self.text == rule.text()
    }
}

/// Whether every value of a rule means in a script what it says.
pub(crate) fn plain(value: &str) -> bool {
    !mailroom::reinterpreted(value)
}
/// The rules in one segment, or `None` when somebody changed it in a way that
/// Mailroom cannot read back exactly.
fn rules(segment: Option<&String>) -> Option<Vec<Statement>> {
    let Some(text) = segment else {
        return Some(vec![]);
    };
    let own: String = text
        .split_inclusive('\n')
        .filter(|row| !row.starts_with("## Flag: "))
        .collect();
    let rules = mailroom::parse(&own).ok()?;
    let ids: BTreeSet<_> = rules.iter().map(|r| &r.id).collect();
    let exact = rules.iter().map(Statement::render).collect::<String>() == own;
    (exact && ids.len() == rules.len()).then_some(rules)
}
fn require_intact(found: &Found) -> bool {
    (found.filing_require.as_ref()).is_none_or(|content| content == REQUIRED)
}
fn edited(script: &str) -> Refusal {
    Refusal::FilingEdited {
        script: script.into(),
    }
}
/// Mailroom's rule `id` in the script `name`.
pub(crate) fn find(host: &[u8], name: &str, id: &str) -> Result<Option<FoundRule>, Refusal> {
    let (_, found) = strip(host, name)?;
    find_in(&found, id).ok_or_else(|| edited(name))
}
fn find_in(found: &Found, id: &str) -> Option<Option<FoundRule>> {
    let mut matches = Vec::new();
    for (segment, exception) in [(&found.exception, true), (&found.filing, false)] {
        for rule in rules(segment.as_ref())?.iter().filter(|r| r.id == id) {
            matches.push(FoundRule {
                text: rule.render().trim_start().into(),
                exception,
            });
        }
    }
    (matches.len() < 2).then(|| matches.pop())
}

/// One change to the filing rules. It applies only when the script still says what
/// the user reviewed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub id: String,
    /// Mailroom's rule for the list as it should be there now.
    pub from: Option<ListRule>,
    pub to: Option<ListRule>,
    /// The `Place::digest` of the review. The user's own rules decide where the mail
    /// goes, both beside Mailroom's rule and after it is gone.
    pub existing: Option<String>,
}
pub(crate) fn digest(text: &str) -> String {
    use sha2::{Digest, Sha256};
    data_encoding::HEXLOWER.encode(&Sha256::digest(text))
}

/// The user's own rules, and where among them Mailroom's rule stands or will stand.
/// The review and the upload both take the place from here.
pub(crate) struct Place {
    pub own: String,
    /// How many of the user's rules run before it. `None` for a rule that goes.
    pub before: Option<usize>,
}
impl Place {
    pub(crate) fn digest(&self) -> String {
        match self.before {
            Some(before) => digest(&format!("{before}\0{}", self.own)),
            None => digest(&self.own),
        }
    }
}
/// The place in the script `name` of a rule in the segment for exceptions or in the one
/// for the other rules. `None` stands for a rule that goes.
pub(crate) fn place(host: &[u8], name: &str, exception: Option<bool>) -> Result<Place, Refusal> {
    let (own, _) = strip(host, name)?;
    let Some(exception) = exception else {
        return Ok(Place { own, before: None });
    };
    let text = std::str::from_utf8(host).map_err(|_| Refusal::MailroomContentInvalid)?;
    let (rest, places) = take_out(text, &FILED)?;
    let require_end = parse_foreign(&own, name)?.require_end;
    let [_, first, after] = resolved(&rest, require_end, places)?;
    let at = if exception { first } else { after };
    let (before, _) = strip(&rest.as_bytes()[..at], name)?;
    let before = Some(rules_before(&own, before.len(), name)?);
    Ok(Place { own, before })
}

/// The script `name` after `change`. Everything outside the filing segments keeps
/// its exact bytes, and the segments keep their places among the user's own rules.
pub(crate) fn apply(host: &[u8], name: &str, change: &Change) -> Result<String, Refusal> {
    let (foreign, found) = strip(host, name)?;
    let there = find_in(&found, &change.id).ok_or_else(|| edited(name))?;
    let expected = match (&there, &change.from) {
        (None, None) => true,
        (Some(there), Some(from)) => there.is(from),
        _ => false,
    };
    if !expected || !require_intact(&found) {
        return Err(edited(name));
    }
    let place = place(host, name, change.to.as_ref().map(|to| to.exception))?;
    if (change.existing.as_ref()).is_some_and(|reviewed| *reviewed != place.digest()) {
        return Err(Refusal::ExistingRulesChanged {
            script: name.into(),
        });
    }
    let mut first = rules(found.exception.as_ref()).ok_or_else(|| edited(name))?;
    let mut after = rules(found.filing.as_ref()).ok_or_else(|| edited(name))?;
    for kept in [&mut first, &mut after] {
        kept.retain(|r| r.id != change.id);
    }
    if let Some(to) = &change.to {
        if to.exception { &mut first } else { &mut after }.push(to.statement());
    }
    if change.to.as_ref().is_some_and(|to| to.exception) && place.before != Some(0) {
        return Err(edited(name));
    }
    if first
        .iter()
        .chain(&after)
        .any(|r| mailroom::reinterpreted(&r.render()))
    {
        return Err(Refusal::MailroomContentInvalid);
    }
    let script = parse_foreign(&foreign, name)?;
    let text = std::str::from_utf8(host).map_err(|_| Refusal::MailroomContentInvalid)?;
    let (rest, places) = take_out(text, &FILED)?;
    let whole = parse(&rest).map_err(|_| Refusal::MailroomContentInvalid)?;
    let mut next = whole.unique_ids.iter().max().map_or(0, |m| m + 1);
    let mut segment = |marks: &Segment, rules: &[Statement]| {
        if rules.is_empty() {
            return String::new();
        }
        let body: String = rules.iter().map(Statement::render).collect();
        format!("{}{}{}", marks.0, annotate(&body, &mut next), marks.1)
    };
    let filed = [
        if first.is_empty() && after.is_empty() {
            String::new()
        } else {
            format!("{}{REQUIRED}{}", FILING_REQUIRE.0, FILING_REQUIRE.1)
        },
        segment(&EXCEPTION, &first),
        segment(&FILING, &after),
    ];
    let out = insert(&rest, script.require_end, places, &filed)?;
    let unchanged = strip(out.as_bytes(), name)?.0 == foreign && without_filing(&out)? == rest;
    if !unchanged || parse(&out).is_err() {
        return Err(Refusal::MailroomContentInvalid);
    }
    Ok(out)
}
/// Where the filing segments go in `rest`, which holds none. Each one goes back to its
/// place, because the user's rules around it can decide about the same mail. Only a new
/// segment gets the usual place.
fn resolved(
    rest: &str,
    require_end: usize,
    places: [Option<usize>; 3],
) -> Result<[usize; 3], Refusal> {
    let (ranges, _) = located(rest).map_err(|_| Refusal::MailroomContentInvalid)?;
    let find = |marks: &Segment| {
        let mut ranges = ranges.iter();
        ranges.find(|(s, _)| rest[*s..].starts_with(marks.0))
    };
    let require = find(&REQUIRE).map_or(require_end, |(_, end)| *end);
    let copies = find(&COPY).map_or(require, |(_, end)| *end);
    let end = (find(&BLOCK).or(find(&INCLUDE))).map_or(rest.len(), |(start, _)| *start);
    let [declared, first, after] = places;
    Ok([
        declared.unwrap_or(require),
        first.unwrap_or(copies),
        after.unwrap_or(end),
    ])
}
/// Puts whole filing segments into `rest`, which holds none.
fn insert(
    rest: &str,
    require_end: usize,
    places: [Option<usize>; 3],
    filed: &[String; 3],
) -> Result<String, Refusal> {
    let mut parts: Vec<_> = (resolved(rest, require_end, places)?.into_iter())
        .zip(filed)
        .collect();
    parts.sort_by_key(|(at, _)| *at);
    let mut out = rest.to_owned();
    for (at, text) in parts.into_iter().rev() {
        out.insert_str(at, text);
    }
    Ok(out)
}
/// A second `require` is legal at the top of a script, so the workspace rules can
/// come and go without this one.
const REQUIRED: &str = "require [\"fileinto\", \"relational\", \"comparator-i;ascii-numeric\"];\n";
/// Whether a server that announces `extensions` runs these rules.
pub(crate) fn supported(extensions: &str) -> bool {
    let announced: BTreeSet<_> = (extensions.split_whitespace())
        .map(str::to_ascii_lowercase)
        .collect();
    ["fileinto", "relational", "comparator-i;ascii-numeric"]
        .iter()
        .all(|needed| announced.contains(*needed))
}
const FILED: [&Segment; 3] = [&FILING_REQUIRE, &EXCEPTION, &FILING];
/// `text` without the filing segments, with every other byte in place.
pub(crate) fn without_filing(text: &str) -> Result<String, Refusal> {
    take_out(text, &FILED).map(|(rest, _)| rest)
}
/// `text` without the rules of the workspace. The filing rules stay, byte for byte.
pub(crate) fn without_workspace(text: &str) -> Result<String, Refusal> {
    take_out(text, &[&REQUIRE, &COPY, &BLOCK, &INCLUDE]).map(|(rest, _)| rest)
}
/// `text` without the segments `marks`, and where each one stood in what is left.
fn take_out<const N: usize>(
    text: &str,
    marks: &[&Segment; N],
) -> Result<(String, [Option<usize>; N]), Refusal> {
    let (ranges, _) = located(text).map_err(|_| Refusal::MailroomContentInvalid)?;
    let mut out = String::with_capacity(text.len());
    let mut places = [None; N];
    let mut at = 0;
    for (s, e) in ranges {
        if let Some(i) = marks.iter().position(|m| text[s..].starts_with(m.0)) {
            out.push_str(&text[at..s]);
            places[i] = Some(out.len());
            at = e;
        }
    }
    out.push_str(&text[at..]);
    Ok((out, places))
}
/// The user's own rules that name the same list at the same address as `rule`. An editor
/// that drops Mailroom's marks leaves such a rule behind, and the user can have others.
pub(crate) fn unmarked(host: &[u8], name: &str, rule: &ListRule) -> Result<Vec<String>, Refusal> {
    let (own, _) = strip(host, name)?;
    let rows: Vec<&str> = own.split_inclusive('\n').collect();
    let starts: Vec<usize> = (parse_foreign(&own, name)?.rules.iter())
        .map(|r| r.line - 1)
        .collect();
    let ends = starts.iter().skip(1).copied().chain([rows.len()]);
    let (_, list) = rule.list();
    let values = [mailroom::quote(&list), mailroom::quote(&rule.recipient)];
    Ok((starts.iter().zip(ends))
        .map(|(start, end)| {
            let rows = rows[*start..end.max(start + 1)].iter();
            let code = rows.filter(|row| !row.trim_start().starts_with('#'));
            code.copied().collect::<String>().trim_end().to_owned()
        })
        .filter(|text| values.iter().all(|value| text.contains(value)))
        .collect())
}

/// What the user's own rules do with the mail of one list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Existing {
    /// Mail of the list reaches the end of these rules. Those in `may_act` can still
    /// file some of it first.
    Passes { may_act: Vec<String> },
    /// This rule files all of it, and nothing else happens.
    Files { rule: String, to: ForeignDest },
    /// Mailroom cannot tell what this rule does with it, or it does more than file,
    /// such as marking it as read.
    Unclear { rule: String },
}

/// The headers that say which list a message belongs to and where it arrived. Its
/// later messages repeat them. Everything else can differ from message to message.
const STEADY: [&str; 5] = ["list-id", "from", "to", "delivered-to", "x-original-to"];

/// What a test of one header says about later mail of the list, going by the saved
/// messages in `samples`.
fn seen(test: &Test, samples: &[&HeaderRecord]) -> Truth {
    match test {
        Test::Header { field, .. }
        | Test::Address { field, .. }
        | Test::Exists(field)
        | Test::Count(field)
            if STEADY.contains(&field.as_str()) =>
        {
            let none = BTreeSet::new();
            let mut seen = samples.iter().map(|h| test.evaluate(&view(h), &none));
            match seen.next() {
                Some(first) if seen.all(|t| t == first) => first,
                _ => Truth::Unknown,
            }
        }
        _ => Truth::Unknown,
    }
}

/// `leaf` answers for the tests of single headers.
fn truth(test: &ForeignTest, leaf: &dyn Fn(&Test) -> Truth) -> Truth {
    fn known(test: &Test, leaf: &dyn Fn(&Test) -> Truth) -> Truth {
        match test {
            Test::True => Truth::Match,
            Test::False => Truth::NoMatch,
            Test::All(t) => all(t.iter().map(|t| known(t, leaf))),
            Test::Any(t) => any(t.iter().map(|t| known(t, leaf))),
            Test::Not(t) => not(known(t, leaf)),
            // The script can put other text in place of the value.
            Test::Header { value, .. } | Test::Address { value, .. } if !plain(value) => {
                Truth::Unknown
            }
            test => leaf(test),
        }
    }
    fn not(t: Truth) -> Truth {
        match t {
            Truth::Match => Truth::NoMatch,
            Truth::NoMatch => Truth::Match,
            Truth::Unknown => Truth::Unknown,
        }
    }
    fn any(tests: impl Iterator<Item = Truth>) -> Truth {
        let tests: Vec<_> = tests.collect();
        [Truth::Match, Truth::Unknown]
            .into_iter()
            .find(|t| tests.contains(t))
            .unwrap_or(Truth::NoMatch)
    }
    fn all(tests: impl Iterator<Item = Truth>) -> Truth {
        not(any(tests.map(not)))
    }
    match test {
        ForeignTest::Not(t) => not(truth(t, leaf)),
        ForeignTest::AllOf(t) => all(t.iter().map(|t| truth(t, leaf))),
        ForeignTest::AnyOf(t) => any(t.iter().map(|t| truth(t, leaf))),
        ForeignTest::Modeled(t) => known(t, leaf),
        ForeignTest::Unmodeled => Truth::Unknown,
    }
}

/// Follows the one path that every message of the list takes. `Err` means that there
/// is no single path, or that something on it does more than file.
fn certain(
    stmts: &[Stmt],
    leaf: &dyn Fn(&Test) -> Truth,
    to: &mut Option<ForeignDest>,
) -> Result<bool, ()> {
    for stmt in stmts {
        match stmt {
            Stmt::Conditional(branches) => {
                for branch in branches {
                    match (branch.test.as_ref()).map_or(Truth::Match, |t| truth(t, leaf)) {
                        Truth::NoMatch => continue,
                        Truth::Unknown => return Err(()),
                        Truth::Match if certain(&branch.body, leaf, to)? => return Ok(true),
                        Truth::Match => break,
                    }
                }
            }
            Stmt::Stop => {
                to.get_or_insert(ForeignDest::Inbox);
                return Ok(true);
            }
            Stmt::Disposition(d @ (ForeignDest::Inbox | ForeignDest::Folder { .. }))
                if to.as_ref().is_none_or(|t| t == d) =>
            {
                *to = Some(d.clone());
            }
            _ => return Err(()),
        }
    }
    Ok(false)
}

impl Script {
    /// All of these rules, from the one at `from` on, that could act on mail that `rule`
    /// files. If `rule` ran before them, it would take that mail away from them. Only
    /// what `rule` itself tests counts, because the next message can differ from all
    /// saved ones in everything else.
    pub(crate) fn acting(&self, from: usize, rule: &ListRule) -> Vec<String> {
        let decide = |test: &ForeignTest| truth(test, &|test| rule.guarantees(test));
        let start = super::analyze::Paths::start;
        (self.rules[from..].iter())
            .filter(|own| {
                flow_with(&own.stmts, start(), &decide)
                    .map_or(true, |p| p.disposed || p.stopped || p.touched || !p.clean)
            })
            .map(|own| own.name.clone())
            .collect()
    }
    /// The first `count` of these rules.
    pub(crate) fn first(mut self, count: usize) -> Self {
        self.rules.truncate(count);
        self
    }
    /// What these rules do with mail like `samples`, the saved messages of one list.
    pub(crate) fn existing(&self, samples: &[&HeaderRecord]) -> Existing {
        let mut to = None;
        let mut by = String::new();
        let leaf = |test: &Test| seen(test, samples);
        for rule in &self.rules {
            let before = to.clone();
            let ended = certain(&rule.stmts, &leaf, &mut to);
            if to != before {
                by.clone_from(&rule.name);
            }
            match ended {
                Ok(false) => continue,
                Ok(true) => {}
                Err(()) => to = None,
            }
            break;
        }
        if let Some(to) = to {
            return Existing::Files { rule: by, to };
        }
        let mut paths = super::analyze::Paths::start();
        let mut may_act = vec![];
        for rule in &self.rules {
            let unclear = || Existing::Unclear {
                rule: rule.name.clone(),
            };
            let decide = |test: &ForeignTest| truth(test, &leaf);
            let Ok(next) = flow_with(&rule.stmts, paths, &decide) else {
                return unclear();
            };
            // A flag set here would stay on the message that Mailroom's rule files.
            if next.disposed || !next.clean || next.touched {
                return unclear();
            }
            if next.stopped {
                may_act.push(rule.name.clone());
            }
            paths = super::analyze::Paths::start();
        }
        Existing::Passes { may_act }
    }
}

#[cfg(test)]
mod tests;
