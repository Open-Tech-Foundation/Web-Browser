# OTF Web Browser — Plan

What gets built, in what order, and how we know it is done. Behaviour is in
[SPEC.md](SPEC.md) and is not repeated here; how things are checked is in
[TESTING.md](TESTING.md).

No time estimates. Work is ordered tasks; a milestone is done when its checks
pass. Tick a task in the same change that finishes it.

**Each milestone starts with its details:** the exact rules, messages, limits and
tests are written into the spec and architecture, and approved, before its code.

| Milestone | Result | Status |
|---|---|---|
| [M0](#m0-foundations) | Repository, checks, first answers | Started |
| [M1](#m1-window-and-interface) | A window with a working tab strip and address bar | — |
| [M2](#m2-processes-and-sandbox) | Sandboxed processes that talk safely | — |
| [M3](#m3-network) | Loads pages over HTTPS | — |
| [M4](#m4-first-page) | **Shows a simple real page, end to end** | — |
| [M5](#m5-css) | Real stylesheets | — |
| [M6](#m6-layout) | The layout engine for stage 1 | Done |
| [M7](#m7-paint-images-and-fonts) | Pages look right | — |
| [M8](#m8-the-browser) | Everything around the page | — |
| [M9](#m9-initial-release) | **Initial release: Read** | — |
| [M10](#m10-screen-reader-support) | ⚠️ **SCREEN READER SUPPORT** | — |
| [M11](#m11-forms-and-logins) | Forms and kept sites | — |
| [M12](#m12-javascript) | Scripts and the DOM | — |
| [M13](#m13-interact-release) | **Release: Interact** | — |
| [M14](#m14-windows-and-macos) | Windows, then macOS | — |
| [Later](#later) | Applications and the rest | — |

The first four milestones are ordered to test the riskiest joins early: a thin path
through every process comes before any part is complete.

---

## M0: Foundations

- [x] Decide D1 to D33
- [x] Create the repository, with the licence
- [x] Workspace, lints, `deny.toml`, `tasks.toml` and CI, as in the other
  repositories
- [x] A check that `unsafe` appears only in `otf-browser-os`, and that the browser
  process does not link the page crates
- [x] A test that breaks each of these rules, and sees the checks notice
- [ ] A Web Platform Tests runner, with an empty list of tests that must pass
- [ ] A fuzzing setup, and a set of saved real pages for measuring
- [ ] Agree the changes other projects need ([ARCHITECTURE §3.2](ARCHITECTURE.md#32-work-needed-in-other-otf-projects))

*Done when:* `tsr ci` passes on an empty workspace, and rules broken on purpose are
caught.

## M1: Window and interface

- [x] Decide the window system ([D44](DECISIONS.md#d44-wayland-only-through-wayland-client))
- [x] `otf-browser-os`: windows, scaling, mouse
- [x] `otf-browser-os`: keyboard layouts
  ([D46](DECISIONS.md#d46-our-own-reader-for-keyboard-layouts))
- [ ] `otf-browser-os`: dead keys and Compose, from the Compose tables of the system
- [ ] `otf-browser-os`: clipboard, input methods
- [ ] TreeFrame: a release, on the same Fonts as ours (upstream)
- [ ] `jsx!` and the update loop; redraw only on change
- [ ] Focus, keyboard navigation, hover, scrolling
- [ ] Text editing: cursor, selection, undo, right-to-left, input methods
- [ ] Button, icon, text field, tab strip, menu, tooltip
- [ ] Roles, names and stable IDs, with a test that finds an element without them
- [ ] Benchmarks: a full rebuild with 8 and 40 tabs, starting, and idle

*Done when:* tabs with placeholder contents can be opened, moved and closed, and an
address typed, in Tamil too, by mouse or keyboard alone; the idle process uses no
CPU; and a rebuild with 40 tabs fits in one 60 Hz frame on the benchmark machine.

## M2: Processes and sandbox

- [ ] Write the exact permissions of each process
- [ ] `otf-browser-ipc`: messages, limits, flow control, with a fuzz target
- [ ] A program for each kind of process, refusing any other version. Those for pages and the
  network have no code for windows in them
- [ ] Starting, identifying, ending and restarting processes
- [ ] Shared memory for pixels, with sealed sizes
- [ ] seccomp, Landlock, namespaces and resource limits
- [ ] A hostile test process that tries to break out

*Done when:* a page process draws a test pattern into a tab; the hostile process
reaches no file, socket or process; an invalid message ends only its sender; and a
page process that hangs or crashes leaves the interface working.

## M3: Network

- [ ] The HTTP project, split from ES-Runtime (upstream)
- [ ] Decide Q2, Q4 and Q7
- [ ] The network process: DNS, TLS, HTTP/1.1 and HTTP/2, decompression with limits
- [ ] HTTPS only, certificate errors, local network rule, redirects
- [ ] Cookies held by the browser process; separation by workspace, site and origin
- [ ] Cache in memory
- [ ] Tracker blocking and removal of tracking parameters
- [ ] The recorder that fails on any unexpected connection

*Done when:* a page and its resources load from real servers; every rule of
[SPEC §3](SPEC.md#3-network) has a test; and starting the browser contacts nobody.

## M4: First page

A thin path through everything, not a complete one.

- [x] `otf-browser-html`: the full tokeniser of the HTML Standard. Built early: it
  waits for nothing else
- [x] Its fuzz target
- [x] `otf-browser-html`: the tree builder, and its fuzz target
- [ ] UTF-8 decoding, and the error page for other encodings
- [x] `otf-browser-dom`: nodes, attributes, text, ARIA kept
- [ ] Minimal style and layout: the built-in stylesheet, block and inline
- [ ] Paint to pixels, page to tab
- [ ] Links, scrolling, back and forward, reload, error pages

*Done when:* the tree-construction tests of `html5lib`, now part of Web Platform
Tests, pass, except scripting, quirks mode and `<selectedcontent>`; and a plain
article on a real HTTPS site can be opened, read, scrolled and followed to its links,
without its own styling.

## M5: CSS

- [x] `otf-browser-css`: tokeniser and parser, and their fuzz target. Built early, as
  the HTML parser was
- [x] `otf-browser-css`: selectors, with their fuzz target, and `otf-browser-style`
  answering them from the document. Built early too
- [x] `otf-browser-css`: media queries, with their fuzz target, and `calc()` with the
  functions that give the same result on every machine
- [ ] `otf-browser-css`: `@namespace`; `sin()`, `pow()` and the like, with our own code,
  since those of the system differ and would tell machines apart
- [x] `otf-browser-style`: the cascade, layers, nesting, `@media`, `@supports`, custom
  properties and `revert`, with a fuzz target
- [x] `otf-browser-style`: which values the properties for boxes, text, fonts, borders,
  flexboxes and grids take, their shorthands, `calc()` in them, computed values, inheritance, and
  the browser's own style sheet
- [ ] `otf-browser-style`: the same for backgrounds, images, shadows, transforms,
  text decoration, `content` and counters, and the rest of the font properties
- [ ] `color-mix()` and colours made of others, with our own code as for `sin()`
- [x] Sizes of a font from the font itself, for `ex`, `ch`, `cap`, `ic` and `lh`
- [ ] The `width` and `height` of `<img>` and the like, and `<br>`, as styles
- [ ] `@import`, with the network of M3; `@scope`, `@property`
- [ ] `otf-browser-dom` lists what changed, for incremental style
- [ ] Incremental style, compared with a full recalculation
- [ ] Fixed values for what CSS can reveal ([SPEC §6.1](SPEC.md#61-fingerprinting))
- [ ] A list of what each page used and we do not support

*Done when:* the chosen Web Platform Tests for syntax, selectors, cascade and values
pass, and unsupported CSS on the saved pages is counted and ranked.

## M6: Layout

The dedicated engine, in this order. Its design is in
[ARCHITECTURE §8](ARCHITECTURE.md#8-layout-engine).

- [x] Box tree, positions, blocks and margins, images; kept answers, limits, and the
  test with random changes; a comparison of random boxes with Chrome
- [x] The runner for Web Platform Tests that state positions in the page
- [x] Floats beside blocks, and `clear`
- [x] Fonts: one line at a time (upstream)
- [x] Lines of text, inline boxes, and boxes and floats in lines, set by Fonts
- [x] Fonts: what lines still lacked (upstream). Inline boxes that are empty, or that hold
  only a line break; spaces that are kept at the end of a line; text that is too wide,
  aligned to its start; no letters past the edge where a word is broken; wrapping
  that differs inside a line; `word-spacing`
- [x] `vertical-align: top` and `bottom` for inline boxes
- [x] Fonts: inline boxes that begin with a space where a line ends, and that end with
  spaces that hang (upstream)
- [x] Fonts: ascent and descent in whole pixels, for lines, inline boxes and
  `vertical-align` (upstream)
- [x] `unicode-bidi`
- [x] `text-align-last`
- [x] Fonts: the sides of an inline box by its own direction, spaces that end a line before
  a bidi control, and long lines with many inline boxes (upstream)
- [x] `position`, the rule for `sticky`, and how far each box can be scrolled
- [x] Flexbox
- [x] Grid
- [x] Tables
- [x] `justify-self` and `justify-items` for blocks
- [x] Pages made to be deep, wide or slow

*Done when:* the chosen Web Platform Tests for each part pass; random changes give
the same result as a full layout; and a page made to be as deep and wide as possible
ends in an error, not a crash or a hang.

## M7: Paint, images and fonts

- [x] Colours, borders and text of a page as a 2D-Engine scene, in the order of CSS with
  `z-index`, and cut by `overflow`
- [ ] Which border wins where the cells of a table share them; so far each cell draws its
  own half
- [ ] Comparison of random pages with Chrome by their pixels, for boxes without text
- [x] The threads of [ARCHITECTURE §9](ARCHITECTURE.md#9-frames), tested with a page whose
  layout never ends, and a page shown in a window by them (`tsr show`)
- [ ] Input for pages, kept up to a limit while a page is busy; several drawing threads
- [x] Linear and radial gradients with the places, sizes and repeats of backgrounds, round
  corners, shadows of boxes, opacity
- [ ] Conic gradients, and round shadows of corners that are not circles, once 2D-Engine has
  them; colours of gradients mixed in other spaces; `background-clip: text`
- [ ] Transforms, text decoration, shadows of text, list markers
- [ ] Images: PNG, JPEG, WebP, AVIF, GIF, basic SVG, responsive sources
- [ ] Web fonts; choose the bundled fonts (Q3)
- [ ] Boxes that scroll inside others, and `sticky` boxes that follow
- [ ] Redraw only what changed; smooth scrolling
- [ ] Page size steps and margins
- [ ] The fingerprint page

*Done when:* the saved pages match approved reference images; the fingerprint page
gives the same answers on two different machines; a page whose layout takes seconds does
not delay the interface, or the scrolling of what is drawn; and scrolling the saved pages
keeps 60 frames a second on the benchmark machine.

## M8: The browser

- [ ] Decide Q6 and Q8
- [ ] `otf-browser-store`: edb with encryption and the system's keychain
- [ ] Workspaces and private tabs
- [ ] Bookmarks, history, settings, downloads
- [ ] First run: choosing a search engine
- [ ] Find in page, zoom, select and copy
- [ ] The privacy panel
- [ ] Deleting data: per item, per site, everything

*Done when:* every feature of [SPEC §8.1](SPEC.md#81-features-of-the-initial-release)
works by keyboard alone; a search of the profile on disk finds no readable address
or title; and private or forgotten sites leave nothing on disk.

## M9: Initial release

- [ ] Decide Q9
- [ ] Limits reviewed, and long fuzzing runs of every parser and message
- [ ] A security review of the message layer, sandbox and network process by a
  person who did not write them
- [ ] A privacy review against [SPEC §6.3](SPEC.md#63-data-flows)
- [ ] Release tooling, as in the other repositories
- [ ] Linux packages, with the sandbox working on the supported distributions
- [ ] Documentation, known gaps, and how to report a vulnerability
- [ ] ⚠️ **The screen reader notice** in the README, on the download page and in the
  release notes

*Done when:* the agreed list of reading sites can be used without a serious fault,
no known way out of the sandbox remains, and a person releases it.

## M10: Screen reader support

> [!CAUTION]
> **Until this milestone is done, people who rely on a screen reader cannot use this
> browser.** It comes straight after the initial release, before new features.

- [ ] OTF's accessibility kit, as a project of its own: a description of an
  interface, and the connection to Linux's accessibility service
- [ ] The interface: every component, change and announcement
- [ ] Pages: roles, names, headings, landmarks, tables and links, from HTML and ARIA,
  sent as checked messages
- [ ] Reading order, selection and caret movement
- [ ] A test that no page can tell an assistive tool is in use
- [ ] Testing by people who use a screen reader every day

*Done when:* those people can install the browser, set it up, find and read an
article, and change a setting, with Orca and without help. Then remove the notices.

## M11: Forms and logins

- [ ] Form controls, on the shared text editing code; which form a control belongs to;
  `<selectedcontent>`
- [ ] Selectors such as `:checked` go by what the user did, not only by the HTML
- [ ] Sending forms, uploads, removing photo metadata
- [ ] **Keep** a site; cookies on disk
- [ ] Clear warnings for passwords; no saved passwords yet

*Done when:* the user can sign in to an agreed list of sites that need no
JavaScript, close the browser, and find themselves signed in only where they chose
to be.

## M12: JavaScript

The largest risk. It can start earlier, beside M5 to M9, since most of it is in
es-engine.

- [ ] A small trial: es-engine changing a DOM. Decide with its results whether
  [D16](DECISIONS.md#d16-es-engine-for-javascript-and-none-at-first) still holds
- [ ] es-engine: promises, `async`, generators, modules, RegExp, typed arrays, and
  host objects that share the DOM's lifetime (upstream)
- [ ] Decide how classic scripts run (Q5)
- [ ] The event loop, events, timers, `fetch`, storage, history
- [ ] Limits on time and memory; stopping a script
- [ ] Coarse clocks, and fixed values for what scripts can ask
- [ ] A fuzz target that calls every binding

*Done when:* the chosen test262 and Web Platform Tests pass; a script without end
stops without hurting the interface; and how many of the saved pages work with
scripts is measured and published.

## M13: Interact release

- [ ] Frames in processes of their own
- [ ] Passkeys and security keys
- [ ] Container queries, transitions, animations, dialogs, popovers
- [ ] 2D canvas, with the same output everywhere
- [ ] A security review of the bindings and frames

*Done when:* the agreed list of interactive sites can be used, and the checks of M9
pass again.

## M14: Windows and macOS

For each: window and input, sandbox, message connection, keychain, packages, the
accessibility kit, and an answer to updates without contacting OTF.

*Done when:* everything that passes on Linux passes there, the hostile test process
included.

## Later

No order yet:
- Developer build with developer tools
- Audio and video, with a check on patents and licences
- PDF in a tab
- IndexedDB, workers, WebSocket
- HTTP/3, when the HTTP project has it
- A password store, or working with existing ones
- A GPU renderer, if it can keep the same output everywhere

---

## Largest risks

| Risk | Early sign | Answer |
|---|---|---|
| **JavaScript** takes far longer than the browser | The trial in M12 | Stage 1 is useful without it. Start the trial early |
| **Too few pages are readable** without JavaScript | Measured on the saved pages in M4 | Show it honestly, and choose the audience by it |
| **Layout** is never finished | The list of passing tests stops growing | Rank work by what the saved pages use |
| **Drawing is too slow** on the CPU | Benchmarks in M4 and M7 | Redraw less; improve 2D-Engine |
| **A serious hole** in a new engine | Fuzzing, reviews | The sandbox assumes page code will be broken |
| **Other projects' changes** are late | M1, M3 and M12 depend on them | Agree on them in M0 |
