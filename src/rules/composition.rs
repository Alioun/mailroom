mod analyze;
mod ast;
pub(crate) mod filing;
mod parse;
mod rewrite;

#[cfg(test)]
mod tests;

#[cfg(test)]
use {
    super::proof::{self, Proof},
    super::sieve::{self as mailroom, Action, MessageView, Truth},
    crate::census::Census,
    analyze::{Run, run},
    parse::parse,
    rewrite::{Composed, split},
    std::collections::BTreeSet,
};

pub(crate) use analyze::precedence;
pub use analyze::{CopyCounts, CopyOutcome, Counts, Precedence, Taken};
pub use ast::{ForeignDest, ForeignRule, Placement, Refusal};
pub use filing::ListRule;
#[cfg(test)]
use rewrite::Found;
pub use rewrite::{LEGACY_SEMANTICS, OWNED, SEMANTICS};
pub(crate) use rewrite::{compose, parse_foreign, running, strip};
