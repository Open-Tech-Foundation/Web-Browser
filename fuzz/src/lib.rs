//! What the targets share: the count of inputs that got as far as what a target tests.

use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Tally {
    inputs: u64,
    reached: u64,
    printed: Option<Instant>,
}

static TALLY: Mutex<Tally> = Mutex::new(Tally {
    inputs: 0,
    reached: 0,
    printed: None,
});

/// Counts an input, and whether it reached what the target tests. The totals go to stderr
/// about once a second, as libFuzzer ends the process without a chance to do it last.
/// `scripts/fuzz.sh` fails a target under a fifth.
pub fn record(reached: bool) {
    let mut tally = TALLY.lock().unwrap();
    tally.inputs += 1;
    tally.reached += u64::from(reached);
    let is_due = |at: Instant| at.elapsed() >= Duration::from_secs(1);
    if tally.printed.is_none_or(is_due) {
        tally.printed = Some(Instant::now());
        let Tally {
            inputs, reached, ..
        } = *tally;
        eprintln!(
            "reach: {reached} of {inputs} inputs, {}%",
            reached * 100 / inputs
        );
    }
}
