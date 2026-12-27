//! Execution engine bits.

#[cfg(not(feature = "std"))]
use alloc::rc::Rc;
#[cfg(feature = "std")]
use std::rc::Rc;

use crate::api::Match;
use crate::insn::CompiledRegex;
use crate::position::PositionType;

/// What ends a search after so many steps back.
#[derive(Clone)]
pub struct Limit {
    steps: u32,
    left: u32,
    then: Then,
    spent: bool,
}

#[derive(Clone)]
enum Then {
    GoOn,
    Stop,
    Ask(Rc<dyn Fn() -> bool>),
}

impl Default for Limit {
    /// Nothing does.
    fn default() -> Self {
        Self { then: Then::GoOn, ..Self::steps(u32::MAX) }
    }
}

impl core::fmt::Debug for Limit {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Limit").field("left", &self.left).field("spent", &self.spent).finish()
    }
}

impl Limit {
    /// Stops after `steps`.
    pub fn steps(steps: u32) -> Self {
        Self { steps, left: steps, then: Then::Stop, spent: false }
    }

    /// Stops when `stop` says so, which is asked every `steps`.
    pub fn asking(steps: u32, stop: Rc<dyn Fn() -> bool>) -> Self {
        Self { then: Then::Ask(stop), ..Self::steps(steps) }
    }

    pub(crate) fn spent(&self) -> bool {
        self.spent
    }

    /// Counts a step. Whether to stop.
    #[inline(always)]
    pub(crate) fn step(&mut self) -> bool {
        if self.left > 0 {
            self.left -= 1;
            return false;
        }
        self.ask()
    }

    /// Counts characters looked at in one go, sixteen as a step.
    #[inline(always)]
    pub(crate) fn walk(&mut self, chars: usize) {
        self.left = self.left.saturating_sub((chars >> 4).try_into().unwrap_or(u32::MAX));
    }

    #[cold]
    #[inline(never)]
    fn ask(&mut self) -> bool {
        self.spent = self.spent
            || match &self.then {
                Then::GoOn => false,
                Then::Stop => true,
                Then::Ask(stop) => stop(),
            };
        if !self.spent {
            self.left = self.steps;
        }
        self.spent
    }
}

/// A search that was given up, whether or not there is a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spent;

/// A trait for finding the next match in a regex.
/// This is broken out from Executor to avoid needing to thread lifetimes
/// around.
pub trait MatchProducer: core::fmt::Debug {
    /// The position type of our indexer.
    type Position: PositionType;

    /// What the next matches may take, if this can stop.
    fn limit(&mut self) -> Option<&mut Limit> {
        None
    }

    /// \return an initial position for the given start offset.
    fn initial_position(&self, offset: usize) -> Option<Self::Position>;

    /// Attempt to match at the given location.
    /// \return either the Match and the position to start looking for the next
    /// match, or None on failure.
    fn next_match(
        &mut self,
        pos: Self::Position,
        next_start: &mut Option<Self::Position>,
    ) -> Option<Match>;
}

/// A trait for executing a regex.
pub trait Executor<'r, 't>: MatchProducer {
    /// The ASCII variant.
    type AsAscii: Executor<'r, 't>;

    /// Construct a new Executor.
    fn new(re: &'r CompiledRegex, text: &'t str) -> Self;
}

/// A struct which enables iteration over matches.
#[derive(Debug)]
pub struct Matches<Producer: MatchProducer> {
    mp: Producer,
    position: Option<Producer::Position>,
}

impl<Producer: MatchProducer> Matches<Producer> {
    pub fn new(mp: Producer, start: usize) -> Self {
        let position = mp.initial_position(start);
        Matches { mp, position }
    }

    /// The next match, unless `limit` ends the search, which can't go on then.
    pub fn next_within(&mut self, limit: Limit) -> Result<Option<Match>, Spent> {
        if let Some(own) = self.mp.limit() {
            *own = limit;
        }
        let found = self.next();
        match self.mp.limit() {
            Some(limit) if limit.spent() => Err(Spent),
            _ => Ok(found),
        }
    }
}

impl<Producer: MatchProducer> Iterator for Matches<Producer> {
    type Item = Match;
    fn next(&mut self) -> Option<Self::Item> {
        let pos = self.position?;
        self.mp.next_match(pos, &mut self.position)
    }
}
