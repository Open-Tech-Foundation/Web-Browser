# OTF Web Browser — Architecture

**How** the browser works inside. What it does is in [SPEC.md](SPEC.md); reasons
are in [DECISIONS.md](DECISIONS.md), and how it is checked in
[TESTING.md](TESTING.md).

Status: **draft, high level.** Message lists, data layouts and exact sandbox rules
are written by the milestone that builds them.

---

## 1. Hard rules

Breaking one of these is a defect even if every test passes. If a task seems to
need it, stop and ask.

| # | Rule |
|---|---|
| **R1** | Web content is parsed, styled, laid out, run and drawn only in a page process |
| **R2** | A page process holds one origin, and nothing of any other |
| **R3** | Page processes ask; the browser process decides |
| **R4** | The connection is the identity. A message never says who sent it |
| **R5** | Every message, file and byte from outside is hostile until checked. Malformed input is an error, never a panic |
| **R6** | No recursion that input controls. A stack overflow cannot be caught |
| **R7** | `unsafe` is forbidden in every crate except `otf-browser-os` |
| **R8** | No executable memory is ever created: no JIT |
| **R9** | Anything a page can observe is the same on every machine ([SPEC §6.1](SPEC.md#61-fingerprinting)) |
| **R10** | Every cache and queue has a size limit |
| **R11** | When nothing changes, nothing runs |
| **R12** | No code path contacts OTF |

## 2. Processes

```text
┌──────────────── BROWSER PROCESS (trusted) ─────────────────┐
│  Interface ── Browser core ── Storage                      │
│               tabs, navigation, permissions, cookies       │
│  Window and operating system                               │
└──────────┬──────────────────────────────────┬──────────────┘
           │ control messages                 │ control messages
┌──────────▼─────────────────┐   ┌────────────▼──────────────┐
│ PAGE PROCESS               │   │ NETWORK PROCESS           │
│ one per origin, sandboxed  ◄───► sandboxed                 │
│ HTML, DOM, style, layout,  │   │ DNS, TLS, HTTP, cache     │
│ script, paint              │   │                           │
└────────────────────────────┘   └───────────────────────────┘
             response data, on a channel per page process
```

| May it… | Browser | Page | Network |
|---|---|---|---|
| Open files | Yes | No | No |
| Use the network | No | No | **Yes** |
| Show a window, read input | Yes | No | No |
| Start processes | Yes | No | No |
| See cookies | Yes, it stores them | Only its own readable ones (stage 2) | Only those of the current request |
| See page contents | Pixels only | Its own | Bytes in transit |
| Parse web content | **No** | Yes | HTTP only |

- **One page process per origin**, per workspace, per site in the address bar. A
  frame from another origin gets its own process, and its pixels are placed into
  the parent's by the browser process.
- When a tab goes to another origin, it changes process.
- An unsafe-looking navigation target, such as a file or an unknown scheme, is
  refused by the browser process, not the page.
- A crash of a page process shows an error in its tabs. A crash of the network
  process restarts it and fails the requests in flight.

### 2.1 Sandbox (Linux)

Page and network processes are started by the browser process and lock themselves
down before reading any outside byte.

| Layer | Page | Network |
|---|---|---|
| **seccomp** (system calls) | A short allowlist; no sockets, no `open`, no `exec` | Adds sockets |
| **Landlock** (files, network) | Nothing | No files |
| **Namespaces**, where the system allows | No network, no other processes | No other processes |
| **Resource limits** | Memory, files, processes | The same |
| **No new privileges, no core dumps** | Yes | Yes |

Root certificates and bundled fonts are compiled in or handed over as open
handles, so neither process needs to open a file.

### 2.2 Messages

A small layer of our own: `otf-browser-ipc` for the format, `otf-browser-os` for
the connection.

- **Connection:** an unnamed socket pair, made by the browser process when it
  starts the child.
- **Format:** typed Rust messages in a small binary format. Sizes, counts and
  nesting are limited, and are checked before memory is allocated.
- **Asynchronous.** The browser process never waits for a page.
- **A broken rule ends the sender.** One invalid message closes a page process.
- **Flow control:** each side may have only so many bytes and requests waiting.
- **Large data** goes through shared memory (pixels) or a stream (responses).
- **Pages send finished pixels, never drawing commands,** so the trusted side has
  nothing to interpret. Pixels are only copied, never used to make a decision.
- **Shared memory is hostile while the page can write to it.** Sizes come from the
  checked message, never from the memory itself, and the size is sealed.

## 3. Crates

All in this repository at first. A crate other OTF projects can use moves to its
own project once it is stable.

| Crate | Role | Process |
|---|---|---|
| `otf-browser` | **Program.** The one the user starts; it starts the others | Browser |
| `otf-browser-core` | Tabs, navigation, permissions, workspaces, privacy rules | Browser |
| `otf-browser-app` | The browser's screens: tab strip, address bar, settings | Browser |
| `otf-browser-ui`, `-ui-macros` | Interface layer and the `jsx!` macro | Browser |
| `otf-browser-store` | Encrypted storage over edb | Browser |
| `otf-browser-net` | **Program.** Network process: request rules, tracker blocking, cache | Network |
| `otf-browser-page` | **Program.** Page process: runs the pipeline of [§4](#4-page-pipeline) | Page |
| `otf-browser-html` | HTML tokeniser and tree builder | Page |
| `otf-browser-dom` | Node tree, events, ARIA | Page |
| `otf-browser-css` | CSS tokeniser and parser, selectors | Page |
| `otf-browser-style` | Cascade and computed values | Page |
| `otf-browser-layout` | **The dedicated layout engine** | Page |
| `otf-browser-paint` | Layout result to a 2D-Engine scene | Page |
| `otf-browser-script` | es-engine bindings (stage 2) | Page |
| `otf-browser-ipc` | Message types and format | All |
| `otf-browser-os` | Windows, input, processes, sandbox, shared memory. **The only crate with `unsafe`** | All |

`html`, `css`, `dom`, `style`, `layout` and `paint` do no I/O and know nothing of
processes, so each can be tested and fuzzed alone. The browser process does not
link them: each kind of process is a program of its own
([D31](DECISIONS.md#d31-a-program-for-each-kind-of-process)). `tsr crates` checks this table, and rule R7.

A crate is added by the milestone that builds it. All stay unpublished until one
moves to a project of its own.

### 3.1 Reused from OTF

| Need | Project | Note |
|---|---|---|
| Drawing | 2D-Engine | CPU renderer, with the sRGB blending browsers use |
| Text, web fonts | Fonts | Bundled fonts only; never the system's |
| Images | Pixels | |
| Decompression | Compress | |
| Database | edb | Through our encrypting storage backend |
| Interface layout, painting, the element at a point | TreeFrame | **For the interface only, never for pages** |
| JavaScript | es-engine | Stage 2 |
| PDF | PDF | After the initial release |
| Tasks, releases | tsr, release | |

### 3.2 Work needed in other OTF projects

Each needs the approval of that project before it starts.

| Project | Change | Needed by |
|---|---|---|
| TreeFrame | A release, on the version of Fonts that we use: 0.9.1 there is a second copy beside our 0.11 | M1 |
| Fonts | Prepare a paragraph once, then give one line at a time, each with its own width. Released | M6 |
| ES-Runtime | Split its HTTP protocol code and client into an OTF **HTTP** project, without its own error types, permissions and `User-Agent` | M3 |
| es-engine | Promises, modules, RegExp, typed arrays, host objects, and more | M12 |
| New: access kit | Screen reader support for native OTF programs | M10 |

### 3.3 External dependencies

Only where writing our own would be unsafe or wasteful. Each needs an entry in
[DECISIONS.md](DECISIONS.md) first.

| Need | Candidate | State |
|---|---|---|
| TLS and cryptography | `rustls`, as in ES-Runtime | [D28](DECISIONS.md#d28-rustls-with-its-c-cryptography), accepted |
| Linux system calls | `rustix`, as in ES-Runtime | For windows, [D44](DECISIONS.md#d44-wayland-only-through-wayland-client); for the sandbox, to decide in M2 |
| Shaping and Unicode data | HarfRust, Skrifa, ICU4X, through Fonts | [D37](DECISIONS.md#d37-the-outside-crates-that-fonts-needs), accepted |
| Window system | `wayland-client` | [D44](DECISIONS.md#d44-wayland-only-through-wayland-client), accepted |
| Async I/O in the network process | `tokio`, as in ES-Runtime | Comes with the HTTP project |

## 4. Page pipeline

```text
bytes ─> HTML parser ─> DOM ─> style ─> layout ─> paint ─> 2D-Engine ─> pixels
                         ▲                 │
                      scripts          hit testing, scrolling
```

- **DOM and boxes are separate trees.** Both live in arenas and use small integer
  handles, never pointers, so script objects can refer to nodes safely and freed
  nodes are detected.
- **Layout results are read-only.** They can be cached, compared and, later,
  computed in parallel.
- **Updates are incremental.** A change marks what it affects; style and layout
  redo only that. A full recalculation must always give the same result, and
  tests compare the two.
- **No recursion on page depth** in parsing, style, layout or freeing.
- **Positions are fixed-point,** so rounding is the same on every machine.
- **Text** is shaped and broken into lines by Fonts. Placing lines and boxes is ours.
- **Scrolling** redraws the exposed part and copies the rest.

Designed for from the start, even where they ship later: container queries,
vertical writing, right-to-left, frames in other processes, printing.

## 5. Interface

Declarative, and redrawn only when something changes.

```text
state ─> view(state) ─> UI tree ─> TreeFrame ─> scene ─> pixels ─> window
  ▲                                 │
  └──── update(action) <── input <── boxes + IDs
```

1. State is plain Rust data.
2. `view` builds the whole UI tree with `jsx!`, checked at compile time.
3. Input finds the element under it, or the focused one, and becomes an action.
4. `update` changes the state, and the interface is built again once.

There is no virtual DOM, no diffing and no JavaScript.

**Kept between redraws, by element ID:** focus, hover and press, text cursor and
selection, scroll positions, running animations.

**Components for the initial release:** button, icon, text field, tab strip, menu,
dialog, scroll area, list, checkbox, tooltip. It is not a general GUI toolkit.

**Each element has a role and a name.** One without is a build or test failure.

Page pixels are placed in a rectangle the interface leaves free. Page content can
never draw outside it, and menus and prompts always overlap the browser's own
frame, so a page cannot imitate them completely.

The text editing code (cursor, selection, undo, input methods) has no interface
code in it, so page forms can use it in stage 2.

## 6. Storage

```text
profile/
  browser.db               settings, bookmarks, workspaces
  workspaces/<id>/
    history.db
    sites/<site>.db        one for each kept site
```

- Only the browser process opens these files.
- Forgotten and private data uses edb's in-memory backend and never reaches disk.
- On disk, an edb storage backend of ours encrypts and authenticates every block.
  The key is held by the system's keychain ([Q6](DECISIONS.md#open-questions)).
- Site file names do not reveal the site.
- Deleting a workspace deletes its folder.

## 7. Boundaries

What each part is responsible for, how parts meet, and who runs them. The reasons
are in [D33](DECISIONS.md#d33-engines-that-do-not-know-each-other).

### 7.1 Rules

- **One owner.** Each piece of state belongs to one part. Others read it, or ask its
  owner to change it.
- **Engines do not call each other.** An engine takes data and gives data. Only an
  orchestrator knows the order: `otf-browser-page` in a page process, `otf-browser`
  in the browser process.
- **A trait only where it earns its place:** where an engine must not know what is
  on the other side, or a test needs a stand-in. Everything else is plain types and
  functions.
- **Types of other projects stay inside one crate.** Replacing es-engine or edb must
  not reach beyond the crate that wraps it.
- **Nothing hidden goes in.** Engines are given the time, sizes and settings; they
  never ask the system. The same input always gives the same output (R9).

### 7.2 Page process

| Part | Owns | Takes | Gives | Never |
|---|---|---|---|---|
| `html` | The rules of HTML | Text, in pieces | Calls that build a tree | Knows the DOM; runs a script |
| `dom` | The document | Changes, from the parser and scripts | The tree, and a list of what changed | Knows styles or positions |
| `css` | The rules of CSS syntax and selectors | Text of style sheets | Style sheets; whether a selector matches | Decides which rule wins |
| `style` | Which rule wins, computed values | Tree, style sheets, changes | A style for each element, and what to lay out or redraw | Computes positions |
| `layout` | Boxes and positions | Tree, styles, window size, image sizes | Read-only boxes; what is at a point | Looks at element names or colours |
| `paint` | Drawing order | Boxes, styles, images | A 2D-Engine scene | Moves a box |
| `script` | The JavaScript engine and its objects | Scripts, events | Changes to the DOM, requests to the page | Shows es-engine's types |
| `page` | **The order of things** | Messages, input, time | Pixels and requests | Holds a rule of HTML, CSS or layout |

`html`, `css` and `dom` depend on none of the others. `style` uses `css` and `dom`;
`layout` uses `dom` and `style`; `paint` uses `layout` and `style`; `script` uses
`dom`; `page` uses all. `tsr crates` checks this.

### 7.3 Browser and network processes

| Part | Owns | Takes | Gives | Never |
|---|---|---|---|---|
| `core` | Tabs, navigation, permissions, workspaces | Events | Commands: load, ask, store, close | Does I/O; draws |
| `app` | What the screens look like | The state of `core` | A UI tree; actions | Decides a permission |
| `ui` | Focus, cursor, scrolling, animation | A UI tree, input | Pixels, actions | Knows what a tab is |
| `store` | Files, encryption | Values to keep | Values kept | Decides what is kept |
| `otf-browser` | **The order of things**; the other processes | Messages, input, time | Messages, windows | Holds a rule of its own |
| `net` | Connections, cache | Requests that `core` allowed | Responses | Decides who may ask |

`core` is a state machine: an event goes in, commands come out. So every privacy and
security rule can be tested without a window, a network or a second process.

### 7.4 Traits

| Trait | Belongs to | Real one | In tests |
|---|---|---|---|
| `TreeSink`: build a tree | `html` | `page`, with `dom` | The real one, printed |
| `Element`: what a selector asks | `css` | `style`, with `dom` | A small tree |
| `TextMeasure`: shape and measure text | `layout` | `page`, with Fonts | The same, with the bundled fonts |
| `Host`: load, navigate, show | `page` | Messages to the browser process | In memory |
| `Window`: show pixels, read input | `ui` | `otf-browser`, with `os` | An image, and scripted input |

`style` needs a single answer from the fonts, how large `ex`, `ch` and the like are. So
`page` gives it a function, not a trait.

### 7.5 One update of a page

```text
messages, input ─> parse ─> scripts ─> style ─> layout ─> paint ─> pixels
```

- One pass, in this order. A step with nothing to do is skipped, and with nothing
  at all to do the process sleeps (R11).
- No step goes back. The one exception is a script that asks for a position: style
  and layout then run early.
- Parsing and scripts stop after a slice of time, so that input is never kept
  waiting.

## 8. Layout engine

`otf-browser-layout` turns styled elements into boxes with positions. What it may know
is in [§7.2](#72-page-process), and the reasons are in
[D34](DECISIONS.md#d34-how-the-layout-engine-works).

### 8.1 Three trees

```text
DOM + styles ─> boxes ─> fragments ─> paint, hit testing, positions for scripts
                  what is there   where it is
```

| Tree | Holds | Changes when |
|---|---|---|
| **DOM, styles** | Elements and computed values. Not ours | The page changes |
| **Boxes** | One for each thing to lay out, with the anonymous ones CSS adds, list markers, and text with its white space already collapsed | An element's kind of box or its text changes |
| **Fragments** | Position in the parent, size, baseline, and how far the contents reach | Something it depends on changes |

- Fragments are never changed once made. A box can have several: an inline box on
  three lines has three. Columns and printed pages can later use the same.
- An element that is not laid out like the others is described by `page`, not by its
  name: *replaced*, with a size and a ratio; *line break*; *table cell*, with its spans.

### 8.2 One question

Every kind of layout answers the same question, and depends on nothing else:

```text
(box, room) ─> fragment
```

*Room* is all that a box may know of what is around it: the space there is, which
sizes are already fixed, what percentages are of, whether only the smallest or largest
useful size is wanted, and the floats and margins that reach in.

| Kind | Lays out |
|---|---|
| Block | Blocks below each other, margins that collapse, floats |
| Inline | Lines of text, inline boxes, and boxes in a line |
| Flex, grid, table | Their items, asking each item the same question |
| Positioned | Absolute and fixed boxes, once the box they refer to is finished |
| Replaced | Images and the like |

- The same question has the same answer, so answers are kept, a few for each box. That
  makes updates quick. It also keeps nested flexboxes, which ask for sizes
  before they place anything, from doubling the work at each level.
- Kinds are written in terms of *inline* and *block* direction, not left and top. One
  place turns them into left and top. Right-to-left needs that now, vertical writing
  later.
- Where a block goes can depend on margins inside it, and floats depend on where it
  goes. Such a block is laid out with a guess and, if that was wrong, once more with the
  place given. Inside the second time there is nothing left to guess.
- An absolutely positioned box waits. It goes up in the answers, with the place it would
  have had, until it reaches the box it refers to, which lays it out once its own size is
  known. The window does so for fixed boxes. If it refers to an inline box, the block
  around the lines does it.
- A flexbox asks an item for its height as if its own style gave none, then with the
  size it decided. The room says so, and also whether a decided height may be used for
  percentages. A box that does not look at the height around it is asked without it, so
  that more questions are the same.
- A grid goes the same way for all its items: it places them in cells, gives the columns
  their sizes, then the rows, which need the columns, and lays out each item in its
  area. An absolutely positioned box can refer to its lines, also from deeper inside. If
  it has no insets, it is aligned in the area these make, as the Web Platform Tests
  want; the standard names the content of the grid.
- A table first gets the parts that the page left out, as boxes without an element. Then
  it goes like a grid: columns from what the cells need, then the table's width, then
  rows. A cell is laid out for its own height, and again if its row is higher or if
  something in it has a height in percent. If the style of an element with left-out
  parts in it changes, its boxes are made again.
- An answer says from which height on it looked for floats. It also counts in a room
  with other floats, if those end above that.

### 8.3 Depth without recursion

Layout is recursive by nature, and R6 forbids recursion that a page controls. So each
kind is an `async` function, and asking a child is an `.await`. A small loop in the
crate runs them one at a time, from a list on the heap. The code reads like ordinary
recursion, while depth uses heap memory, which has a limit, and not the stack. Nothing
runs at the same time, no outside crate is needed, and no `unsafe`.

Freeing the trees goes through a list as well.

### 8.4 Numbers

- A position is a whole number of 1/64 pixels in 32 bits. What is too large stops at
  the end of the range, which is the largest length [SPEC §11](SPEC.md#11-limits)
  allows.
- Percentages and `calc()` are computed in `f64` and rounded once. Widths of text are
  rounded once, when they come in.
- The ascent and descent of a font, and the space above a line's text, are whole pixels,
  as in Chrome ([RESEARCH §1.4](RESEARCH.md#14-line-heights-in-chrome)). Fonts rounds them.
- Shares of a row, as in flexboxes, are rounded so that they add up to the whole.

### 8.5 Text

The trait `TextMeasure` has two questions: how high is the font of a style, and
*prepare* this paragraph. A prepared one tells its least width, and gives *the next
line*, from here, in this much room. The widest it gets is that of its lines with no
limit to the room.

Beside a float every line can have another width. So Fonts prepares a paragraph once, and
then gives one line at a time. A line can be tried, and tried again in less room, before
it is taken. Where a line may break, shaping, order
and the edges of inline boxes stay with Fonts; placing lines and floats is ours, and so
is how high inline boxes are and how they are aligned.

In a fragment, the parts of a line are beside each other: inline boxes first, outer ones
before inner ones, then text and boxes in the line. An inline box in three lines has
three fragments.

There is no stand-in for text, not in tests either: they use the bundled fonts, which
are the same on every machine.

### 8.6 Scrolling and transforms

Neither is layout. A fragment says how far its contents reach on each side. `page` keeps
how far each box is scrolled, and paint and hit testing apply it. So scrolling never lays
anything out.

An inline box that begins with the space at a line's end has a piece there without a
width. If it has no edge there either, hit testing and the rectangles that scripts get
leave that piece out.

A `sticky` box is laid out where it would be without that. The function `stick` tells how
far to move it, given what is in view and the box that limits it.

The `overflow` of the root element, or else of the body, is that of the window. `page`
tells layout whose it is, as layout knows no names.

Scrollbars lie over the page and take no room
([D35](DECISIONS.md#d35-scrollbars-take-no-room)).

### 8.7 Updates

The table of properties in `style` says for each one what a change needs: **new boxes**,
**layout**, or **drawing** only. A changed box forgets its answers, and so do those
around it. All others still have theirs, and are asked again only if their room changed.

A test makes random changes to random pages, and compares each result with a layout from
nothing. It exists from the first kind of layout on.

### 8.8 Limits

Each update has a budget of work, counted in questions, lines, letters and tracks of
grids, and never in time, which would differ between machines (R9). Memory is counted
in the same way, from the sizes of the boxes, the kept answers and the prepared text, and
not measured. A call to Fonts has a limit of its own, as it cannot be stopped from outside
([D43](DECISIONS.md#d43-one-call-to-fonts-may-take-131072-steps)). If answers from before fill it, they are given up, and the layout starts
again without them, so that a page never fails because of what was there earlier.

The styles count their work and memory likewise. Elements that look the same share the
parts of their style. The numbers are in [SPEC §11](SPEC.md#11-limits). Reaching a limit
stops the page with an explanation.

### 8.9 Left for later

- **Several processors.** The answers depend on nothing hidden, so it is possible.
- **Container queries** need sizes before styles, against the order in
  [§7.5](#75-one-update-of-a-page). They get a design of their own in stage 2.
- **Columns and printing** split a box over several fragments, for which §8.1 leaves
  room.

## 9. Frames

How a picture of a page gets to the screen, without the window ever waiting for the page
([D45](DECISIONS.md#d45-the-window-never-waits-for-a-page)).

```text
page process                                   browser process
page thread    parse ─> style ─> layout ─> paint ─> scene
                                                      │
drawing threads                                    pixels ══ shared memory ══> window thread ─> screen
                                                                                 ▲  input, interface
```

### 9.1 Threads

| Thread | Does | Never |
|---|---|---|
| **Window**, in the browser process | Input, the interface, putting pictures together, showing them | Waits for a page, the network or a file; does work whose size a page decides |
| **Page**, in the page process | One update at a time ([§7.5](#75-one-update-of-a-page)) | Draws pixels |
| **Drawing**, in the page process | Scenes to pixels | Reads the document |

`Frames` in `otf-browser-page` is the two threads of a page, and `OpenPage` what the first
one does. Until there are processes (M2), `examples/show.rs` has the window in the same
program. A thread cannot be ended from outside, so a page that never comes back ends only
with its process.

The window thread sleeps in one place, which any message, input or timer ends. All else that
it calls comes back at once: sending to a page that does not read fails instead of waiting,
and files are left to a thread of their own.

### 9.2 A picture of a page

- **Whole or not at all.** A page hands over finished parts, and then says that they are one
  picture, with its number. Until then the window shows the one before.
- **The page is told once per frame** of a new size, a new scroll position or input. If it is
  behind, later news replaces older news. Presses and keys are kept, up to a limit.
- **One at a time.** A page starts its next picture when the last one was taken, so a fast
  page cannot fill the memory.
- **A new size** shows the old picture at its place until there is a new one. It is not
  stretched.

### 9.3 Scrolling

The window thread moves what it has at once, and tells the page where it is now. The page
draws more than is in view, on the side it is scrolled to. Where nothing is drawn yet, the
background of the page is shown. What of this belongs in 2D-Engine is open until M7 comes to
it.

### 9.4 A page that does not answer

After some seconds the window says so, and offers to end it. Closing its tab, the other tabs
and the interface work all that time.
