use super::super::{
    proof::{self, Destination, PinResult, Proof},
    sieve::{Action, MessageView, Truth},
};
use super::ast::{ForeignDest, ForeignRule, ForeignTest, Placement, Refusal, Script, Stmt};
use super::parse::Failure;
use super::rewrite::{LEGACY_SEMANTICS, SEMANTICS, split};
use crate::census::Census;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default)]
pub(super) struct Paths {
    pub clean: bool,
    pub disposed: bool,
    pub stopped: bool,
    /// Whether a message that still goes on may carry a flag or another effect from
    /// a rule on its way.
    pub touched: bool,
}

impl Paths {
    pub(super) fn start() -> Self {
        Self {
            clean: true,
            ..Default::default()
        }
    }
    fn join(self, other: Self) -> Self {
        Self {
            clean: self.clean || other.clean,
            disposed: self.disposed || other.disposed,
            stopped: self.stopped || other.stopped,
            touched: self.touched || other.touched,
        }
    }
}

fn flow(stmts: &[Stmt], p: Paths) -> Result<Paths, Failure> {
    flow_with(stmts, p, &|_| Truth::Unknown)
}
/// The ways through `stmts`. `decide` rules out those that the mail in question never takes.
pub(super) fn flow_with(
    stmts: &[Stmt],
    mut p: Paths,
    decide: &impl Fn(&ForeignTest) -> Truth,
) -> Result<Paths, Failure> {
    for stmt in stmts {
        match stmt {
            Stmt::Conditional(branches) => {
                let entry = Paths {
                    stopped: false,
                    ..p
                };
                let mut out = Paths {
                    stopped: p.stopped,
                    ..Default::default()
                };
                let mut exhaustive = false;
                for branch in branches {
                    let truth = branch.test.as_ref().map_or(Truth::Match, decide);
                    if branch.literal == Some(false) || truth == Truth::NoMatch {
                        continue;
                    }
                    out = out.join(flow_with(&branch.body, entry, decide)?);
                    if truth == Truth::Match || branch.literal == Some(true) {
                        exhaustive = true;
                        break;
                    }
                }
                if !exhaustive {
                    out = out.join(entry);
                }
                p = out;
            }
            Stmt::Stop => {
                p.stopped |= p.clean || p.disposed;
                p.clean = false;
                p.disposed = false;
                p.touched = false;
            }
            Stmt::Include { start } => {
                return Err((*start, "existing include; its rules cannot be verified"));
            }
            Stmt::Disposition(_) => {
                if p.clean {
                    p.clean = false;
                    p.disposed = true;
                }
            }
            Stmt::Passive => p.touched |= p.clean || p.disposed,
            Stmt::Unknown { start, .. } => return Err((*start, "unrecognized command")),
        }
    }
    Ok(p)
}

fn dispositions(stmts: &[Stmt], out: &mut Vec<ForeignDest>) {
    for stmt in stmts {
        match stmt {
            Stmt::Disposition(d) => {
                if !out.contains(d) {
                    out.push(d.clone());
                }
            }
            Stmt::Conditional(branches) => {
                for branch in branches {
                    dispositions(&branch.body, out);
                }
            }
            Stmt::Stop | Stmt::Passive | Stmt::Include { .. } | Stmt::Unknown { .. } => {}
        }
    }
}

impl Script {
    /// Checks that Mailroom content appended after these rules runs only when no existing
    /// filing decision was made, so existing rules keep precedence.
    pub(crate) fn analyze(&self, script: &str) -> Result<Vec<ForeignRule>, Refusal> {
        let mut p = Paths {
            clean: true,
            ..Default::default()
        };
        let mut rules = vec![];
        for (index, rule) in self.rules.iter().enumerate() {
            let unsafe_rule = |detail| Refusal::UnsafeRule {
                script: script.into(),
                rule: rule.name.clone(),
                line: rule.line,
                detail,
            };
            let before = p;
            p = flow(&rule.stmts, p).map_err(|(_, detail)| unsafe_rule(detail))?;
            if p.disposed && !before.disposed {
                return Err(unsafe_rule(
                    "files or keeps without stop, so later Mailroom rules would also act",
                ));
            }
            if !p.clean {
                return Err(Refusal::MailroomUnreachable {
                    script: script.into(),
                    rule: rule.name.clone(),
                    line: rule.line,
                });
            }
            let mut d = vec![];
            dispositions(&rule.stmts, &mut d);
            rules.push(ForeignRule {
                index,
                name: rule.name.clone(),
                line: rule.line,
                may_stop: flow(
                    &rule.stmts,
                    Paths {
                        clean: true,
                        ..Default::default()
                    },
                )
                .is_ok_and(|p| p.stopped),
                dispositions: d,
            });
        }
        Ok(rules)
    }
}

pub(super) enum Run {
    Continue,
    Stop(ForeignDest),
    Unknown,
}

pub(super) fn run(stmts: &[Stmt], view: &MessageView<'_>, dest: &mut Option<ForeignDest>) -> Run {
    for stmt in stmts {
        match stmt {
            Stmt::Conditional(branches) => {
                for (k, branch) in branches.iter().enumerate() {
                    let branch_truth = match &branch.test {
                        None => Truth::Match,
                        Some(test) => test.evaluate(view),
                    };
                    match branch_truth {
                        Truth::Match => match run(&branch.body, view, dest) {
                            Run::Continue => break,
                            other => return other,
                        },
                        Truth::NoMatch => {}
                        Truth::Unknown => {
                            let stoppable = branches[k..].iter().any(|b| {
                                flow(
                                    &b.body,
                                    Paths {
                                        clean: true,
                                        ..Default::default()
                                    },
                                )
                                .is_ok_and(|p| p.stopped)
                            });
                            if stoppable {
                                return Run::Unknown;
                            }
                            break;
                        }
                    }
                }
            }
            Stmt::Stop => return Run::Stop(dest.clone().unwrap_or(ForeignDest::Inbox)),
            Stmt::Disposition(d) => *dest = Some(d.clone()),
            Stmt::Passive | Stmt::Include { .. } | Stmt::Unknown { .. } => {}
        }
    }
    Run::Continue
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Taken {
    pub id: String,
    pub message_id_hash: Option<String>,
    pub rule: String,
    pub status: &'static str,
    pub existing: Option<ForeignDest>,
    pub mailroom: Destination,
    pub conflicting: bool,
    /// Accounting copies that still run for this message, because they run before this rule.
    pub copies: usize,
}

/// One accounting copy predicted by evaluating the copy segment, whoever files the message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CopyOutcome {
    pub id: String,
    pub message_id_hash: Option<String>,
    pub rule: String,
    pub recipient: String,
    pub status: &'static str,
    pub filed_by: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyCounts {
    pub copied: usize,
    pub beside_existing: usize,
    pub undetermined: usize,
    pub guard_violations: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    pub mailroom: usize,
    pub existing_wins: usize,
    pub conflicting: usize,
    pub undetermined: usize,
    /// Legacy semantics only: copies an existing stop would have suppressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppressed_copies: Option<usize>,
    /// Current semantics: copies from the segment that runs before existing rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<CopyCounts>,
}

impl Counts {
    pub(crate) fn matches(&self, semantics: &str) -> bool {
        match semantics {
            SEMANTICS => self.suppressed_copies.is_none() && self.copies.is_some(),
            LEGACY_SEMANTICS => self.suppressed_copies.is_some() && self.copies.is_none(),
            _ => false,
        }
    }
}

#[derive(Serialize)]
pub struct Precedence {
    pub semantics: &'static str,
    pub placement: Placement,
    pub host: String,
    pub foreign_rules: Vec<ForeignRule>,
    pub decisions: Vec<Taken>,
    pub copies: Vec<CopyOutcome>,
    pub counts: Counts,
    pub pins: Vec<PinResult>,
    pub gate: &'static str,
    pub warnings: Vec<String>,
}

/// Evaluates the composed order: Mailroom's accounting-copy segment, then the existing rules,
/// then Mailroom's proven filing only where no existing rule stopped processing.
pub(crate) fn precedence(
    proof: &Proof,
    census: &Census,
    foreign: &Script,
    host: &str,
    placement: &Placement,
) -> Result<Precedence, Refusal> {
    let foreign_rules = foreign.analyze(host)?;
    let artifact = &proof.artifact;
    let segment = split(artifact.executable())?;
    foreign.refuse_reject_after_copies(host, &segment)?;
    let statements = artifact
        .statements()
        .map_err(|_| Refusal::MailroomContentInvalid)?;
    let held = &statements
        .iter()
        .find(|s| s.id == "system.role_safety")
        .ok_or(Refusal::MailroomContentInvalid)?
        .test;
    let input: std::collections::BTreeMap<_, _> = proof::messages(census, false)
        .into_iter()
        .map(|m| (m.id.clone(), m))
        .collect();
    let mut decisions = vec![];
    let mut copies = vec![];
    let mut counts = Counts::default();
    let mut copy_counts = CopyCounts::default();
    let mut duplicates = BTreeSet::new();
    for d in &proof.decisions {
        let m = input.get(&d.id).ok_or(Refusal::ProofBlocked)?;
        let view = proof::view(artifact, m);
        let mut made: Vec<(&str, &str, Truth)> = vec![];
        for s in &segment.copies {
            let truth = s.test.evaluate(&view, &duplicates);
            if truth != Truth::NoMatch {
                for a in &s.actions {
                    if let Action::Copy(target) = a {
                        made.push((&s.id, target, truth));
                    }
                }
            }
        }
        let copied: Vec<&str> = made
            .iter()
            .filter(|(_, _, t)| *t == Truth::Match)
            .map(|(_, target, _)| *target)
            .collect();
        let distinct: BTreeSet<String> = copied.iter().map(|t| t.to_ascii_lowercase()).collect();
        if (!copied.is_empty() && held.evaluate(&view, &BTreeSet::new()) != Truth::NoMatch)
            || distinct.len() != copied.len()
        {
            copy_counts.guard_violations += 1;
        }
        if let Some(hash) = &m.record.headers.message_id_hash {
            duplicates.extend(
                distinct
                    .iter()
                    .map(|t| format!("{}/{hash}", super::super::program::copy_handle(t))),
            );
        }
        let mut outcome = None;
        for rule in &foreign.rules {
            let mut dest = None;
            match run(&rule.stmts, &view, &mut dest) {
                Run::Continue => continue,
                Run::Stop(d) => outcome = Some((rule.name.clone(), Some(d))),
                Run::Unknown => outcome = Some((rule.name.clone(), None)),
            }
            break;
        }
        let filed_by = match &outcome {
            None => "mailroom",
            Some((_, Some(_))) => "existing_rule",
            Some((_, None)) => "undetermined",
        };
        for (rule, recipient, truth) in &made {
            let copied = *truth == Truth::Match;
            copy_counts.copied += usize::from(copied);
            copy_counts.undetermined += usize::from(!copied);
            copy_counts.beside_existing += usize::from(copied && filed_by == "existing_rule");
            copies.push(CopyOutcome {
                id: d.id.clone(),
                message_id_hash: d.message_id_hash.clone(),
                rule: (*rule).into(),
                recipient: (*recipient).into(),
                status: if copied { "copied" } else { "undetermined" },
                filed_by,
            });
        }
        let Some((rule, existing)) = outcome else {
            counts.mailroom += 1;
            continue;
        };
        let conflicting = match &existing {
            Some(ForeignDest::Inbox) => d.destination != Destination::Inbox,
            Some(ForeignDest::Folder { name }) => {
                d.destination != Destination::Folder { name: name.clone() }
            }
            Some(_) => true,
            None => false,
        };
        if existing.is_some() {
            counts.existing_wins += 1;
        } else {
            counts.undetermined += 1;
        }
        counts.conflicting += usize::from(conflicting);
        decisions.push(Taken {
            id: d.id.clone(),
            message_id_hash: d.message_id_hash.clone(),
            rule,
            status: if existing.is_some() {
                "existing_rule_wins"
            } else {
                "undetermined"
            },
            existing,
            mailroom: d.destination.clone(),
            conflicting,
            copies: copied.len(),
        });
    }
    let pins: Vec<PinResult> = proof
        .pins
        .iter()
        .map(|p| {
            let affected: Vec<&Taken> = decisions
                .iter()
                .filter(|t| t.message_id_hash.as_ref() == Some(&p.message_id_hash))
                .collect();
            if affected.is_empty() || p.status == "stale" {
                return PinResult {
                    account: p.account.clone(),
                    message_id_hash: p.message_id_hash.clone(),
                    status: p.status,
                    expected: p.expected.clone(),
                    actual: p.actual.clone(),
                };
            }
            let mut actual = vec![];
            let mut status = p.status;
            for t in &affected {
                match &t.existing {
                    Some(ForeignDest::Inbox) => actual.push(Destination::Inbox),
                    Some(ForeignDest::Folder { name }) => {
                        actual.push(Destination::Folder { name: name.clone() })
                    }
                    Some(_) => status = "fail",
                    None => status = "unknown",
                }
            }
            if status == "pass" && actual.iter().any(|a| *a != p.expected) {
                status = "fail";
            }
            PinResult {
                account: p.account.clone(),
                message_id_hash: p.message_id_hash.clone(),
                status,
                expected: p.expected.clone(),
                actual,
            }
        })
        .collect();
    let mut warnings = vec![
        "Accounting copies run first in their own segment, which files nothing and never stops. Existing rules then run and win filing. Mailroom filing runs only when no existing rule stopped processing. Existing tests outside the modeled header, address, envelope and exists subset are undetermined.".to_owned(),
        "Foreign syntax is parsed locally. Provider acceptance, OX editor behavior and delivery are unverified.".to_owned(),
    ];
    if counts.existing_wins > 0 {
        warnings.push(format!(
            "Existing rules take precedence for {} census messages, {} with a different destination",
            counts.existing_wins, counts.conflicting
        ));
    }
    if counts.undetermined > 0 {
        warnings.push(format!(
            "Precedence is undetermined for {} census messages",
            counts.undetermined
        ));
    }
    if copy_counts.undetermined > 0 {
        warnings.push(format!(
            "{} accounting copies are undetermined because their guards depend on unavailable evidence",
            copy_counts.undetermined
        ));
    }
    if copy_counts.guard_violations > 0 {
        warnings.push(format!(
            "The copy segment would copy {} census messages that its guards exclude",
            copy_counts.guard_violations
        ));
    }
    let gate = if proof.gate == "blocked"
        || copy_counts.guard_violations > 0
        || pins.iter().any(|p| matches!(p.status, "fail" | "unknown"))
    {
        "blocked"
    } else {
        "warnings"
    };
    counts.copies = Some(copy_counts);
    Ok(Precedence {
        semantics: SEMANTICS,
        placement: placement.clone(),
        host: host.into(),
        foreign_rules,
        decisions,
        copies,
        counts,
        pins,
        gate,
        warnings,
    })
}
