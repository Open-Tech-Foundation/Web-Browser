# Changelog

## [Unreleased]

### Added

- First specification, architecture, decisions, plan, testing and research documents.
- `tsr` tasks, with a check of the documents.
- The Rust workspace, lints, CI, and a check of which crates each process may
  contain and where `unsafe` may be.
- The HTML tokeniser. It passes the html5lib tokeniser tests.
- What each engine is responsible for and how they meet, checked by `tsr crates`.
- Fuzzing, with a target for the HTML tokeniser.
