# OTF Web Browser — Decisions

Each decision, why, and what was rejected. New ones are appended; replaced ones
are marked, not deleted. The evidence is in [RESEARCH.md](RESEARCH.md).

- **Accepted:** approved by the maintainer.
- **Proposed:** recommended while writing the documents. **Not approved yet**, and
  nothing may be built on it until it is.

[Open questions](#open-questions) are at the end.

---

## Accepted

## D1: A private browser, not a general-purpose one
2026-12-23. Security and privacy come first, and websites that need more than we
offer do not work. Trying to run everything is what makes browsers large and
leaky.
*Rejected:* a daily browser for the whole existing web as the first goal.

## D2: Our own engine
2026-12-23. No Chromium, WebKit or Gecko code. The earlier Chromium-based browser
was archived on 2026-08-16.
*Cost:* years of work on layout and scripting that others already have.

## D3: Modern standards only, in stages
2026-12-23. Read, then interact, then applications. No quirks mode, obsolete
elements or sloppy-mode JavaScript. We follow the standards for what we support,
and never invent our own.
*Kept although old:* floats and the HTML Standard's error recovery, because modern
pages depend on them.

## D4: A native interface, declarative, with `jsx!`
2026-12-24. Drawn by us, with no web technology, so no page can become or imitate
it. It is rebuilt when something changes and keeps only focus, cursor, scroll and
similar state. Settings, history and bookmarks are native too.
*Evidence:* RESEARCH §3: rebuilding everything fits well within a frame.
*Rejected:* pure immediate mode (redraws while idle, and nothing lasting for focus
or screen readers); HTML pages in our own engine (must wait for the engine, and
gives web pages a privileged twin to attack); OTF's GUI toolkit (Go, with a
JavaScript engine of its own).

## D5: A dedicated layout engine for pages
2026-12-23. Pages need floats, incremental updates and scripting.
*Rejected:* extending Typeset's layout, which was always meant for a subset.
Typeset's own plan leaves full layout to the browser.

## D6: Reuse first, extract if needed, write new last
2026-12-23. Before writing a part, look for it in the other OTF projects. If it is
there but buried, move it into a crate or project both can use. If it needs a
change, make it there. New parts others could use are built as separate crates.
D5 is an approved exception.

## D7: edb for storage
2026-12-23. OTF's own, crash-safe, with file and in-memory modes and a replaceable
storage backend.
*Rejected:* SQLite.

## D8: No service workers
2026-12-23. They keep code and data running after the page is gone.
*Cost:* no offline web apps.

## D9: HTTPS only
2026-12-23. Except `localhost`.
*Rejected:* a warning the user can click through.

## D10: Sites are forgotten by default
2026-12-23. The user chooses which to keep.
*Cost:* signing in again on sites not kept.

## D11: No JIT
2026-12-23. JIT compilers are a leading source of browser exploits, and without one
no process ever needs executable memory.
*Cost:* slow scripts, which rules out heavy applications.

## D12: Few hardware features
2026-12-23. Security keys and passkeys only. No camera, microphone or location in
the first stages, so no video calls.

## D13: Users look alike
2026-12-23. One fixed answer for everyone, wherever a page could tell machines
apart. CPU drawing and bundled fonts make this possible.
*Rejected:* random noise per site. It suits a browser that hides among many
others, which a new engine cannot do.
*Limit:* sites can still tell which browser it is. We say so.

## D14: A process per origin, and a sandboxed network process
2026-12-23. Approved as the direction; exact rules follow in M2. Stricter than the
per-site isolation of other browsers. It is possible because `document.domain`, the
old feature that lets origins mix, is legacy we leave out.
*Cost:* more memory on sites with many subdomains.
*Evidence:* RESEARCH §1.

## D15: Our own message layer; pages send pixels
2026-12-24. This is the wall between hostile and trusted code, so it must be small
enough to review in full. Pixels leave the trusted side nothing to interpret.
*Rejected:* JSON; sending scenes to be drawn by the browser process.
*Cost:* shared memory needs `unsafe`, confined to `otf-browser-os`.

## D16: es-engine for JavaScript, and none at first
2026-12-23. The initial release has no JavaScript.
*Rejected:* V8, which would bring a large C++ codebase and its JIT.
*Risk:* es-engine has no promises, modules or RegExp yet, and its v1 aims at a
different use. The largest risk of the project.

## D17: Linux first
2026-12-23. Then Windows, then macOS. Each needs its own sandbox, window and
keychain code.

## D18: Screen readers come after the initial release
2026-12-24. **A temporary exception to OTF's accessibility principle, approved by
the maintainer.** Support will use an OTF accessibility kit, built for the purpose.
- It is the first milestone after the initial release.
- The gap is stated prominently in the README, the spec, the download page and
  every release's notes until it is closed.
- No release is called 1.0 or stable before then.
- Roles, names, IDs and keyboard use are built from the start.

*Rejected:* the external AccessKit library. On Linux it brings in
many crates (RESEARCH §4).
*Cost:* people who rely on a screen reader cannot use the first releases.

## D19: No extensions, default search engine, or first-release developer tools
2026-12-24. Extensions can read every page; tracker blocking is built in instead.
The user picks a search engine, or none. Developer tools come later, in a separate
developer build.

## D20: Workspaces and private tabs, no guest mode
2026-12-24. From the earlier browser we keep workspaces, private tabs and the
removal of tracking parameters. Forgetting by default covers most of guest mode.

## D21: Updates come from the package manager
2026-12-24. So the browser never contacts OTF.
*Cost:* security fixes arrive at the speed of the distribution. Windows and macOS
will need another answer.

## D22: HTTP becomes a shared project
2026-12-23. Split from ES-Runtime, whose protocol code already has no I/O and no
dependencies. Cookies, caching and privacy rules stay here. Needs the approval of
ES-Runtime's maintainers for the work itself.

## D23: TreeFrame for the interface
2026-12-23, changed 2026-12-29. The interface is laid out, painted and hit-tested by
[TreeFrame](https://github.com/Open-Tech-Foundation/TreeFrame). At first this was to be
Typeset's `tree`, `style` and `layout` crates; TreeFrame is those crates and their painter,
as a project of their own.

*Cost:* until it is released, builds that use it need a local link, and CI cannot build
them. So no crate depends on it before that, or before M1 begins.

## D24: Stored data is encrypted
2026-12-23. Before the first public release. edb leaves encryption to its host, so
we add it in a storage backend.

## D25: Pages cannot reach the local network
2026-12-24. A page from the internet cannot contact private or
loopback addresses, so it cannot probe or attack a router or printer.

## D26: UTF-8 only
2026-12-24. Other encodings are legacy, and each is another parser of
hostile input. The user gets an error page that says so.
*Cost:* some old pages cannot be read. To be measured on real pages in M4.

## D27: Bundled root certificates
2026-12-24. Mozilla's set, as ES-Runtime does. The same trust on every
machine.
*Cost:* company networks with their own certificates do not work, and changes to the
set wait for a release.

## D28: `rustls`, with its C cryptography
2026-12-24. ES-Runtime uses `rustls` with `aws-lc-rs`, which contains C
and assembly. We should not write our own cryptography, and it would run only in the
sandboxed network process.
*Alternative:* a pure-Rust provider, if one is mature and reviewed by M3.

## D29: The licence is AGPL-3.0
2026-12-24. As the OTF website lists it, and as the repository was created.
*To settle before outside contributions arrive:* parts moved to their own projects
would use Apache-2.0, like the other engine crates.
*Precisely:* `AGPL-3.0-only`, without "or any later version".

## D30: A new repository named `Web-Browser`
2026-12-24. `Open-Tech-Foundation/Web-Browser` on GitHub, started empty. It shares
no history with the archived Chromium-based browser.

## D31: A program for each kind of process
2026-12-24. Three executables: `otf-browser`, and helpers for pages and
the network. ARCHITECTURE §2 says the browser process does not contain the code that
reads web pages. With one executable that starts in different roles, that code would
be in it all the same, for an attacker to use, and no check could show otherwise.
*Rejected:* one executable, which is simpler to install and start.
*Cost:* three files that must always be of the same version; each refuses to talk to
another version. Shared code is on disk three times.

## D32: `libfuzzer-sys`, for fuzzing only
2026-12-24. The runtime that `cargo fuzz` needs, as in SQLDB and Fonts.
It lives in a workspace of its own under `fuzz/`, so nothing that ships can use it.
*Rejected:* only our own random tests. They run on every machine and stay, but they
do not learn from the code which inputs reach new paths.

## D33: Engines that do not know each other
2026-12-24. Each engine takes data and gives data; one orchestrator in
each process knows the order; and a trait stands only where one side must not know
the other, or a test needs a stand-in. ARCHITECTURE §7 has the parts and the traits.
Each part can then be built, tested, fuzzed and replaced alone.
*Rejected:* engines that call each other, as they grew in older browsers: no part can
be tested or understood alone. *Also rejected:* a trait for every engine. We have one
layout engine, and an interface made for a second would only hide the first.
*Cost:* data is passed on where a shared, changeable structure would be quicker to
write.

## D34: How the layout engine works
2026-12-24. ARCHITECTURE §8. In short: boxes and fragments are separate; every kind of
layout answers one question, *this box in this room*, and the answers are kept; the
functions are `async`, so that depth uses the heap and not the stack; positions are whole
numbers of 1/64 pixels; and Fonts gives text one line at a time.
*Rejected:*
- Positions written into the boxes. It is simpler, but then nothing can be kept,
  compared or trusted after a change.
- Ordinary recursion with a limit on depth. Real pages would have to fit in the stack of
  the smallest machine, and a mistake in the limit ends the process.
- Each kind of layout as a state machine written by hand. It does the same as `async`,
  but flexboxes and grids would be very hard to read and check.
- Our own line breaking. ARCHITECTURE §4 has it as ours, from before Fonts had it.
- An outside layout crate. D5 asks for our own, and text, floats and updates must work
  as one.

*Cost:* one allocation for each box that is laid out; and Fonts must change before real
text can flow around floats.

## D35: Scrollbars take no room
2026-12-24. They lie over the page, as on phones and on macOS by default. If they took
room, their width would be one more thing to measure, and a page would have to be laid
out again when one appears.
*Rejected:* scrollbars beside the page, of one fixed width for all.
*Cost:* they can cover the edge of the page, so they must stay easy to see and to grab.
`scrollbar-gutter` has no effect.

## D36: Ruby text in stage 2
2026-12-24. The small reading aids above Chinese and Japanese characters. Until then
they stand in the line, after the word, in the brackets that pages provide for this.
*Rejected:* leaving it out, which makes many Japanese pages hard to read; and stage 1,
which has enough to do.

## D37: The outside crates that Fonts needs
2026-12-24. Text comes from Fonts ([D6](#d6-reuse-first-extract-if-needed-write-new-last)).
With it come about 40 crates from outside OTF, which
[ARCHITECTURE §3.3](ARCHITECTURE.md#33-external-dependencies) asks a decision for:

- **HarfRust, Skrifa and Read Fonts** shape text and read fonts.
- **ICU4X** (`icu_*` and what they need) and `unicode-bidi` know where lines and words
  end, and which way text runs.

All are Rust, without C, and under the MIT, Apache-2.0, Unicode-3.0 or Zlib licence.
Several contain `unsafe`. They run in the sandboxed page process. `deny.toml` lists each
by name, so another one still needs a decision.

*Rejected:* writing our own. Shaping the world's scripts is years of work, and Fonts has
chosen these for all OTF projects.
*Cost:* fonts from pages are hostile input to code that we do not maintain. So Fonts and
we both fuzz it.

## D38: Text that cannot wrap goes below a float

2026-12-25. If a float leaves too little room for a text that cannot wrap, the text goes
below it, as [CSS 2.2](https://www.w3.org/TR/CSS22/visuren.html#floats) says: a line box
that is too small for any content is moved down until some fits or there are no more
floats.

*Rejected:* what Chrome does. It leaves the text beside the float, where it overflows, if
the block has `white-space: nowrap` or `pre`. If only a `<span>` in it has, Chrome moves
the text down as we do, so it does not follow a rule of its own either.
*Cost:* such a page is higher than in Chrome.

## D39: Items in a row need their own width or that of their content, whichever is larger

2026-12-25. How wide a flexbox is by its content follows
[CSS Flexbox](https://drafts.csswg.org/css-flexbox-1/#intrinsic-item-contributions): an item
counts with its `width` or with what is in it, whichever is larger, and no more or less
than its `flex-basis` if it cannot grow or shrink. The maintainer's rule for layout is the
standard first, and Chrome where that is unclear.

Of the two ways that the standard then allows to add them up, we use the one that it calls
compatible with the web: the sum.

*Rejected:* what Chrome 159 does. It takes the `width` alone, and does not limit the items
of a flexbox that wraps.
*Cost:* some flexboxes are wider or narrower than in Chrome. `tsr chrome:check` shows them
among its differences.

## D40: Tracks of grids get their sizes as the standard says

2026-12-25. Where [CSS Grid](https://drafts.csswg.org/css-grid-2/#algo-track-sizing) is
clear and Chrome 159 does something else, we follow the standard:

- While a grid looks for its smallest or ideal width, an item counts with its smallest
  content, not only with its least size. For the ideal width, tracks with `fr` and
  items over several tracks count with all of their content.
- What an item needs beyond the limits of the tracks that have to grow first goes to the
  other tracks it spans, as long as those have room.
- A negative line number in a grid without tracks of its own makes all tracks up to it.
- The height of a row never decides the ideal width of an item with `aspect-ratio`.
- Rows do not grow beyond the `max-height` of the grid.
- An item whose height follows from a row that follows from it shares no line of text.
- Tracks with less than 1fr take that part of the content once, not twice.

*Rejected:* what Chrome does in each case. Web Platform Tests want the first tracks to
grow alone in one test, and what we do in another.
*Cost:* some grids are wider or narrower than in Chrome. `tsr chrome:check` shows them
among its differences.

## D41: Tables follow the standard, and Chrome where it is open

2026-12-25. [CSS Tables](https://drafts.csswg.org/css-tables-3/) is unfinished and
says so in many places. Where its text is clear, we follow it:

- Columns are merged only if no cell begins in them and no `<col>` declares them.
- The `width` of a `<col>` counts for the least width of a column, and so does that of
  its group. The larger one wins.

Where it is open, or its own tests say otherwise, we do what browsers do:

- Cells over several columns share their width among them, and rows share extra height,
  as in Chrome.
- A table gets wide enough for the percentages of its columns, but not in a cell of
  another table, in a flexbox or in a grid.
- `max-width` limits a cell, also below what its content needs, by
  [D42](#d42-where-tests-and-browsers-agree-against-the-standard-we-follow-them). Many
  pages shorten text in cells that way.

*Rejected:* only Chrome's rules, which no document describes; and only the text of the
standard, which would break pages.
*Cost:* some tables are wider or narrower than in Chrome. `tsr chrome:check` shows them
among its differences.

## D42: Where tests and browsers agree against the standard, we follow them

2026-12-25. We follow the text of a standard, and Chrome where that is unclear. But where
Web Platform Tests and the browsers agree on something else than the text says, pages rely
on that, and the text is likely to change. Then we do as they do. Each case is listed
here, with the text that we do not follow:

| What we do | Against |
|---|---|
| `max-width` limits a cell of a table, also below what its content needs | [CSS Tables, computing cell measures](https://drafts.csswg.org/css-tables-3/#computing-cell-measures): "max(min-width, min-content width)", without `max-width` |
| `:empty` does not match an element with white space in it | [Selectors 4, the `:empty` pseudo-class](https://drafts.csswg.org/selectors-4/#the-empty-pseudo): white space does not count |

If only the browsers differ, or only one of them, the text counts.

*Rejected:* always the text, which would break pages; and always Chrome, which would make
it the standard.
*Cost:* the list has to be looked through when a standard changes.

## D43: One call to Fonts may take 131,072 steps

2026-12-29, accepted 2026-12-30. The engine cannot stop a call to Fonts halfway, so Fonts counts
its own work, and gives up beyond a limit that we set. That ends the layout of the page,
as [ARCHITECTURE §8.8](ARCHITECTURE.md#88-limits) has it. `tsr measure:text` finds the
longest text of eight kinds under a limit, and the slowest calls for it. On the
maintainer's machine:

| Limit | Longest paragraph of words | Slowest call of all kinds |
|---|---|---|
| 8,192 | 7 KB | 9 ms |
| 16,384 | 13 KB | 18 ms |
| 32,768 | 27 KB | 36 ms |
| **131,072** | **109 KB** | **about 160 ms** |

The aim was that a call ends well within a frame, which is 16.7 ms. Only the first limit
does that, and then a page with a paragraph, a listing or a plain text of more than 7 KB
in one `<pre>` is refused. Many honest pages have those. So this limit allows about
100 KB. A text over it is refused, within some milliseconds for plain words.

*Rejected:* 8,192, for those pages; and the 16,777,216 of Fonts itself, which take
seconds.
*Cost:* a page can hold up its own process for about ten frames with each call. The
browser's interface is in another process, and does not wait for it. The slowest call is
the least width of a paragraph; if Fonts makes that faster, or does it in parts, the
limit can be looked at again. Frame time does not hang on it, as the window never waits for
a page ([D45](#d45-the-window-never-waits-for-a-page)).

## D44: Wayland only, through wayland-client
2026-12-30. Windows on Linux are Wayland's. `otf-browser-os` speaks it through
`wayland-client`, and no other crate sees that.

X11 lets any program read the keys and the windows of another, against what this browser is
for. `winit` brings X11, and an interface made for games.

With `wayland-client` come 18 crates, itself included. Five were here already with Fonts;
13 are new:

- `wayland-client`, `wayland-backend`, `wayland-scanner`, `wayland-sys`, `downcast-rs`
- `rustix` and `linux-raw-sys`: system calls. `otf-browser-os` also uses `rustix` itself, for
  shared memory and for waiting
- `quick-xml`, `memchr`, `pkg-config`, `cc`, `find-msvc-tools`, `shlex`: only while building

All are under the MIT, Apache-2.0 or Zlib licence, or offer one of them. No C is compiled or
linked: that needs features which are off. `rustix` and the Wayland crates contain `unsafe`;
ours needs none for windows. The lock file names some more, for other systems, which no
build of ours uses. The extra protocols (windows, scaling, cursors, title bars) are
description files under the MIT licence, kept in our repository, so that
`wayland-protocols` is not one more crate.

*Rejected:* `winit`; X11, also through XWayland; and speaking the protocol without a library.
*Cost:* desktops without Wayland cannot run the browser.

## D45: The window never waits for a page
2026-12-30. How long the layout of a page takes depends on the page, and a hostile one makes
it as slow as the limits allow. So the thread of the window does no work of a page and waits
for none: [ARCHITECTURE §9](ARCHITECTURE.md#9-frames).

*Rejected:* limits so low that every layout fits in a frame, which honest pages pass
([D43](#d43-one-call-to-fonts-may-take-131072-steps)).
*Cost:* while a page is busy, the window shows its last picture, and a quick scroll can show
parts that are not drawn yet.

## D46: Our own reader for keyboard layouts
2026-12-30. Wayland describes a keyboard as text in the format of XKB. `otf-browser-os`
reads it itself, in safe Rust. A library in C would sit in the browser process, which no
sandbox holds.

It reads what desktops send and nothing more: the four sections of a compiled keymap, as
`libxkbcommon` writes them. There are no files, rules or includes, and what it does not know
is an error with the line. One thing is an error of a single key instead: the name of a symbol
that we do not have. New versions of the library add names, and version 1.7 cuts two long
ones short, so a stricter rule would leave whole desktops without a keyboard.

The desktop counts the modifiers and tells them, so the reader passes over what keys do to
them. Accents that wait for a letter (dead keys) and Compose are not in a keymap. They come
from tables of their own, as the next step.

`libxkbcommon` is what we compare with (`tsr test:keymaps`), and never a dependency.

*Rejected:* `libxkbcommon`; `xkbcommon` crates, which call it; and only the numbers of keys.
*Cost:* a new version of the format needs work here.

---

## Open questions

Each must be decided by the maintainer before the milestone that needs it.

| # | Question | Recommendation | Needed by |
|---|---|---|---|
| Q2 | **Identity:** which fixed user agent and language do sites see? | One honest user agent for all systems, and English. Offer the real language per site, since a fixed one hurts readers of Tamil and others | M3 |
| Q3 | **Fonts:** which scripts do the bundled fonts cover? Chinese, Japanese and Korean are large | Cover the scripts of the largest languages in the package, and measure the size. Say so when a page needs a missing script | M7 |
| Q4 | **Tracker list:** whose, and under what licence? | Decide after checking the licences of the known lists | M3 |
| Q5 | **Classic scripts:** refuse them, or run them as strict? Either breaks some pages | Run them as strict, report failures, and measure on real sites | M12 |
| Q6 | **Encryption key:** what if the system has no keychain? | Ask for a passphrase, or keep nothing on disk. Never store the key beside the data | M8 |
| Q7 | **DNS:** the system's resolver, or encrypted DNS? | The system's. Encrypted DNS means choosing a company to trust, so offer it as a setting | M3 |
| Q8 | **History:** kept by default, or forgotten like site data? | Kept, encrypted, with a clear switch. It never leaves the machine | M8 |
| Q9 | **Certificate revocation:** how, without telling anyone which sites are visited? | Research in M3. Accept short-lived certificates as they are | M9 |
