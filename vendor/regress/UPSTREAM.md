# Upstream

A modified copy of [regress](https://github.com/ridiculousfish/regress) 0.12.0 from crates.io, MIT or Apache-2.0, see
[LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE). Its tests are left out.

The one change: `Matches::next_within` takes a `Limit`, which can end a search after a number of steps back or when
the caller says so. A loop or a back reference that runs over many characters in one step counts as several
(`Limit::walk`). A pattern like `/(a+)+$/` can't run past a time limit then (`src/exec.rs`, `src/classicalbacktrack.rs`).
