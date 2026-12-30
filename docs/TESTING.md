# OTF Web Browser — Testing

How the browser is checked. Which checks gate which milestone is in
[PLAN.md](PLAN.md).

## Methods

| Method | What it proves |
|---|---|
| **Web Platform Tests** | We follow the standards. A list names the tests that must pass, and only grows. The HTML tokeniser also runs the `html5lib` tests, CSS `css-parsing-tests`, and scripts test262 |
| **Reference images** | Pages and the interface are drawn as approved, with the same bytes on every machine |
| **Pixels** | Small pages have the right colours in chosen places: which box is in front, where borders and cuts are |
| **Self-consistency** | After random changes to a page, incremental style and layout give the same result as starting again |
| **Comparison with Chrome** | Random boxes go where Chrome puts them. `tsr chrome:check` needs Chrome, so it is run by hand and not in CI. It compares the boxes of elements, not where text is in them. A difference is a question, not yet a mistake: the standard decides. Known ones: `clear` below floats that have already ended, an empty box with `clear` and a margin, which Chrome keeps apart from what is around it, and an absolutely positioned box at the start of a line that has to go below a float, which Chrome leaves beside it. Chrome also moves a pixel from the ascent to the descent in some sizes of a font ([RESEARCH §1.4](RESEARCH.md#14-line-heights-in-chrome)), and breaks before a hyphen with `word-break: break-all`. Flexboxes are as wide as the standard says, not as in Chrome ([D39](DECISIONS.md#d39-items-in-a-row-need-their-own-width-or-that-of-their-content-whichever-is-larger)), and images that are stretched while their size follows from a ratio can differ. Tracks of grids follow the standard too ([D40](DECISIONS.md#d40-tracks-of-grids-get-their-sizes-as-the-standard-says)). So do tables, where it is clear ([D41](DECISIONS.md#d41-tables-follow-the-standard-and-chrome-where-it-is-open)). Text that cannot wrap goes below a float ([D38](DECISIONS.md#d38-text-that-cannot-wrap-goes-below-a-float)). Chrome aligns an inline box with `middle`, `text-top` or `text-bottom` by all that is in it, and the standard by its own line height. A float without a size takes no room in ours. The smallest width of text has the padding of an inline box only where its longest word is, and `<br>` never begins a line. In right-to-left text, inline boxes without a width can be at the other end of the text beside them |
| **Windows** | `tsr test:window` opens real ones on Weston or KWin without a screen, at several scales. It shows a page in one, scrolls it, and then a page that never ends, which must not hold up the window |
| **Keyboard layouts** | `tsr test:keymaps` compiles real layouts with `libxkbcommon` and compares what each key means with every combination of the eight modifiers, in every layout. `-- --all` takes all that are installed. Versions of the library before 1.8 have other rules for capitals, so Caps Lock is left out with them |
| **Typing** | `tsr test:typing` presses keys on a KWin without a screen, and reads what a window gets |
| **Fuzzing** | Every parser of outside bytes, and the message decoder. A panic, hang or passed limit is a failure, and so is a target if under 20% of its inputs get as far as what it tests |
| **Hostile process** | A test process in the page sandbox tries to open files, sockets and processes, and must fail |
| **Connection recorder** | The browser contacts no host the test did not ask for, from start to exit |
| **Fingerprint page** | Every signal in SPEC §6.1 gives the same answer on different machines |
| **Disk search** | After private or forgotten browsing, nothing about it can be found in the profile |
| **Keyboard runs** | Every feature works without a mouse |
| **Saved pages** | A fixed set of real pages, to measure how much of the web works and what is missing most |
| **Benchmarks** | Speed, memory and idle use, on one named machine. Never in CI, where shared machines make the numbers noise |

- Every bug gets a test that fails before its fix.
- Random tests run from a seed, so a failure can be replayed exactly.
- Test suites of others are downloaded at a fixed version and checked by their hash,
  not kept here. A test left out or corrected is counted, with its reason, in every
  run. One that we differ from on purpose must fail, or the run does.
- Never weaken a test or replace a reference image to make a change pass. A new
  image needs a reason in the commit.
- Any number in a document comes from a committed script. The exception is
  RESEARCH §3, until M1 replaces it.

- Layout runs the Web Platform Tests that state positions in the page. Those that we
  know to fail are in `scripts/layout-failures.txt`, each under a reason: something not
  built, a bug, a change that OTF Fonts has to make, or a test that asks for something
  else than the standard. A new failure fails the run, and so does a listed test that passes, so
  the list can only be made shorter or be explained.

- `tsr test:hostile` lays out and draws pages made to be deep, wide or slow. Each has to be laid out
  or to end with the error of a limit, without a crash, a hang or much memory. What
  waits for another project is in the script, with the reason, and must still fail.

## Tasks

Every check is a [tsr](https://tsr.opentechf.org) task, and CI runs the same ones.
`tsr --list` shows them. `tsr checks:test` breaks the rules on purpose, to see that
the checks notice; a new check gets a case there.
