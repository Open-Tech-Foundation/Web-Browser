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
| Interface layout | Typeset's `tree`, `style` and `layout` crates | **For the interface only, never for pages** |
| JavaScript | es-engine | Stage 2 |
| PDF | PDF | After the initial release |
| Tasks, releases | tsr, release | |

### 3.2 Work needed in other OTF projects

Each needs the approval of that project before it starts.

| Project | Change | Needed by |
|---|---|---|
| Typeset | Move its private painter into a crate, such as `otf-typeset-paint` | M1 |
| ES-Runtime | Split its HTTP protocol code and client into an OTF **HTTP** project, without its own error types, permissions and `User-Agent` | M3 |
| es-engine | Promises, modules, RegExp, typed arrays, host objects, and more | M12 |
| New: access kit | Screen reader support for native OTF programs | M10 |

### 3.3 External dependencies

Only where writing our own would be unsafe or wasteful. Each needs an entry in
[DECISIONS.md](DECISIONS.md) first.

| Need | Candidate | State |
|---|---|---|
| TLS and cryptography | `rustls`, as in ES-Runtime | [D28](DECISIONS.md#d28-rustls-with-its-c-cryptography), accepted |
| Linux system calls | `rustix`, as in ES-Runtime | To decide in M0 |
| Window system | — | [Q1](DECISIONS.md#open-questions) |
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
- **Text** is shaped by Fonts. Line breaking and boxes are ours.
- **Scrolling** redraws the exposed part and copies the rest.

Designed for from the start, even where they ship later: container queries,
vertical writing, right-to-left, frames in other processes, printing.

## 5. Interface

Declarative, and redrawn only when something changes.

```text
state ─> view(state) ─> UI tree ─> Typeset layout ─> scene ─> pixels ─> window
  ▲                                      │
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
