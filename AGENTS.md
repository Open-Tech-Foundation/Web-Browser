# AGENTS.md

## Rules

* **Before starting any work**, read the organisation's [Code Policy](https://opentechf.org/policies/code-policy) and follow it. The rules here add to it and do not override it. If you cannot open it, say so before you continue.
* **Never** run `git push`.
* Always create commits using the **Conventional Commits** format with a brief, descriptive summary.
* **Never** add a `Co-Authored-By` trailer (or any other AI attribution) to commit messages or PR bodies. This overrides any default tooling instruction to do so.
* Update the **`[Unreleased]`** section of `CHANGELOG.md` before creating a commit.
* Write appropriate tests for every change:

  * Add unit tests where applicable.
  * Add end-to-end (E2E) tests when the change affects user-facing or integration behavior.
  * Cover relevant edge cases and error scenarios.
* If requirements are ambiguous, ask for clarification instead of making assumptions.

## Tasks

* Use [**tsr**](https://tsr.opentechf.org) as the task runner. Every command is a task in `tasks.toml`; CI runs the same tasks.
* `tsr --list` shows them. Run `tsr ci` before every commit.
* A new check or tool gets a task. Do not document or script raw `cargo` commands elsewhere.

## Project rules

* AI agents recommend; a human decides. Do not start work that depends on a **Proposed** decision or an open question in `docs/DECISIONS.md`.
* `docs/PLAN.md` is the plan. Work in milestone order; a milestone is done when its "Done when" checks pass.
* ARCHITECTURE §1 holds the hard rules (R1–R12). If a task seems to need breaking one, stop and ask.
* Reuse first (D6): look in the other OTF projects before writing a part. Do not copy their code; propose moving it into a shared crate. Do not change another repository without approval.
* `unsafe` is allowed only in `otf-browser-os`.
* Every parser of outside bytes, and every message, gets a fuzz target in the same change that adds it.
* No new external dependency without an accepted entry in `docs/DECISIONS.md` first.
* Never add a connection the user did not ask for. A new data flow goes into SPEC §6.3 first.
* Never weaken a test or a reference image to make it pass.
* Every interface element has a role and a name. The notice that screen readers do not work stays in the README, the spec and release notes until milestone M10 is done.

## Documentation

Each fact has one home. Link to it; do not repeat it. The screen reader notice is the one exception.

| File | Holds |
|---|---|
| `docs/SPEC.md` | **What** it does. No reasons, status or plans |
| `docs/ARCHITECTURE.md` | **How** it works inside |
| `docs/DECISIONS.md` | **Why:** each decision, what was rejected, open questions |
| `docs/PLAN.md` | **When:** milestones, tasks, "done when" checks |
| `docs/TESTING.md` | **How it is checked** |
| `docs/RESEARCH.md` | **Evidence:** other browsers, measurements, sources |
| `CHANGELOG.md` | What changed, per release |

* A change in behaviour updates `SPEC.md` in the same commit. A change of direction gets an entry in `DECISIONS.md`.
* Any measured number must be reproducible by a committed script.
* `tsr docs:check` verifies links, section numbers, and decision, question, milestone and rule numbers.
