# OTF Web Browser — Specification

**What** the browser does. How it works inside is in
[ARCHITECTURE.md](ARCHITECTURE.md), why in [DECISIONS.md](DECISIONS.md), and when
in [PLAN.md](PLAN.md).

Status: **draft, high level.** No code exists yet. Each milestone fills in the
detail of the parts it builds, before building them.

> [!CAUTION]
> **NOT ACCESSIBLE TO SCREEN READER USERS YET.**
> The initial release will **not** work with screen readers such as Orca, NVDA,
> Narrator or VoiceOver. If you rely on one, you cannot use this browser yet.
> This is a known gap, not an oversight. Support is planned **after the initial
> release**, with OTF's own accessibility kit. See [§10](#10-accessibility).

---

## 1. Scope

A private, secure and lightweight desktop browser for the modern web, on an
engine of our own.

**It is for** people who want to use the web without being tracked. The first
users are technical people who read a lot of documentation and articles, and who
accept gaps in a young browser.

**It is not:**
- a general-purpose browser that promises to run every website;
- a Chromium, WebKit or Gecko browser with changes on top;
- a platform for ads, accounts, telemetry or bundled services;
- an anonymity tool. It does not hide your IP address ([§6.4](#64-what-we-do-not-promise)).

### 1.1 Stages

The browser follows existing web standards and adds them in stages. It does not
invent its own version of the web.

| Stage | What works | JavaScript |
|---|---|---|
| **1. Read** | Articles, documentation, blogs, wikis: links, scrolling, tabs | None |
| **2. Interact** | Forms, logins, passkeys, light scripting | es-engine |
| **3. Applications** | Complex web apps, audio and video | es-engine, much extended |

**The initial release is stage 1.** You cannot sign in to a website with it.

### 1.2 Promises

1. **Nothing is sent to OTF.** Ever, by any part of the browser.
2. **Pages get nothing by default.** Each extra power is given per site, by the user.
3. **Unsupported is said, not hidden.** When a page needs something the browser
   lacks, the user can see what.
4. **Correct before fast.**

## 2. Web platform

"Stage" is when a feature is due. "Never" means it is left out on purpose
([§12](#12-left-out)).

### 2.1 HTML

| Feature | Stage |
|---|---|
| Parsing by the HTML Standard, including its error recovery | 1 |
| Document, text, list, table, image and `<picture>` elements | 1 |
| `<details>`, `<noscript>` (shown while there is no JavaScript) | 1 |
| Forms: `<form>`, `<input>`, `<select>`, `<textarea>`, `<button>`, validation | 2 |
| `<iframe>`, `<dialog>`, popovers, `<template>`, custom elements | 2 |
| `<canvas>` (2D), inline SVG beyond basic shapes | 2 |
| `<audio>`, `<video>` | 3 |
| Quirks mode, frames, `<marquee>`, `<font>` and other obsolete features | Never |

Every document is laid out in standards mode, with or without a doctype.
Documents must be UTF-8 ([D26](DECISIONS.md#d26-utf-8-only)).

### 2.2 CSS

| Feature | Stage |
|---|---|
| Selectors 4 except those that need scripting, cascade, layers, nesting, custom properties, `calc()` | 1 |
| Block, inline, floats, positioning (including sticky), scrolling | 1 |
| Flexbox, grid, tables, `gap`, `aspect-ratio`, intrinsic sizes | 1 |
| Media queries, with the values of [§6.1](#61-fingerprinting) | 1 |
| Colours, gradients, borders, shadows, transforms, opacity, blend modes | 1 |
| Web fonts (WOFF2, WOFF) | 1 |
| Right-to-left text and logical properties | 1 |
| Container queries, subgrid, multi-column, vertical writing modes, ruby text | 2 |
| Transitions, animations | 2 |
| Anchor positioning, view transitions, scroll-driven animations | 3 |
| Vendor-prefixed properties | Never |

`:empty` does not match an element with white space in it. Selectors 4 says it should,
but Web Platform Tests expect otherwise. `@namespace` is not supported yet.
Media features that are only drafts, and those of one vendor, count as unknown.

### 2.3 JavaScript (stage 2)

- The engine is OTF's **es-engine**: strict mode only, no JIT.
- Modules, promises, `async`, RegExp, typed arrays and the DOM are required
  before stage 2 ships; most are missing in es-engine today
  ([PLAN M12](PLAN.md#m12-javascript)).
- Sloppy-mode features are not supported. How classic scripts are treated is
  [Q5](DECISIONS.md#open-questions).
- The user can turn JavaScript off, for everything or per site.

### 2.4 Web APIs (stage 2)

First: DOM, events, `fetch`, URL, timers, `localStorage`, `sessionStorage`,
`History`, `AbortController`, Web Crypto, passkeys (Web Authentication).

Later, when a supported page needs them: IndexedDB, workers, WebSocket, streams.

### 2.5 Images and documents

| Format | Stage |
|---|---|
| PNG, JPEG, WebP, AVIF, GIF | 1 |
| SVG as an image | 1, basic shapes and paths |
| PDF shown in a tab | After the initial release |

Images are never trusted by their file name or declared type alone.

### 2.6 When something is not supported

- The page is shown as well as it can be.
- The privacy panel ([§8.2](#82-privacy-panel)) lists what the page needed.
- A document that cannot be shown at all gets an error page that names the
  reason, in plain words.

## 3. Network

| Rule | Detail |
|---|---|
| **HTTPS only** | `http:` is refused, except for `localhost` and loopback addresses. An `http:` link is tried as `https:`; if that fails, an error page says why |
| **No way around a bad certificate** | There is no "continue anyway" |
| **Mixed content** | Never loaded |
| **Protocols** | HTTP/1.1 and HTTP/2 at first; HTTP/3 when the shared HTTP project has it |
| **TLS** | 1.2 and 1.3 |
| **Trust** | One bundled set of root certificates ([D27](DECISIONS.md#d27-bundled-root-certificates)) |
| **Local network** | A page from the internet cannot reach private or loopback addresses |
| **Compression** | gzip, deflate, Brotli, Zstandard, all with output limits |
| **Predictive loading** | None: no prefetch, preconnect or search suggestions unless the user turns them on |

## 4. Site data

**Forgotten by default.** A site's data is its cookies, storage and cache.

- It is held in memory, and dropped when the last tab showing that site in the
  workspace closes, or when the browser exits.
- **Keep** is a switch per site (stage 2, when logins work). Kept data is saved
  to disk, encrypted, in a file of its own.
- Deleting a site's data deletes that file.
- Data is separated by **workspace**, then by the **site in the address bar**,
  then by **origin**. The same embedded origin on two sites sees two separate,
  empty stores.
- **Third-party cookies do not exist.** Requests to another site carry no cookies
  and may set none.

A *site* is a registrable domain, such as `example.org`. An *origin* is exact:
`https://docs.example.org`.

## 5. Permissions

Pages start with nothing beyond showing content and loading resources.

| Power | Default | Can the user allow it? |
|---|---|---|
| Keep data on disk | No | Yes, per site |
| Run JavaScript (stage 2) | Yes | Can be turned off |
| Passkeys and security keys (stage 2) | Ask each time | Yes |
| Write to the clipboard (stage 2) | Only on a click | — |
| Read the clipboard | No | Not in the first stages |
| Open a new tab | Only on a click | — |
| Download a file | Ask | Yes |
| Camera, microphone, location, notifications | No | No |
| Any other hardware | No | No |

Prompts are drawn by the browser, name the site, and cannot be covered or
imitated inside the browser's own frame.

## 6. Privacy

### 6.1 Fingerprinting

**Goal: users of this browser look like each other.** The same page, in the same
size class, gets the same answers on every machine.

| Signal | What a page sees |
|---|---|
| Fonts | Only the fonts bundled with the browser, plus the page's own web fonts |
| Page size | Rounded to fixed steps, with a margin around the page if needed |
| Screen size, window position | The page size; position 0, 0 |
| Scrollbars | They lie over the page and take no room. `scrollbar-gutter` has no effect |
| Pixel ratio | 1 or 2 |
| Drawing (canvas, text) | Identical output on every machine: drawn on the CPU |
| Time zone | UTC |
| Clock | Coarse, the same steps for everyone |
| Colours of the system, usual text size | One fixed set of colours; 16 CSS pixels |
| Visited links | Never told: `:visited` matches nothing, and every link matches `:link` |
| Language, user agent | One fixed value each ([Q2](DECISIONS.md#open-questions)) |
| Pointer, screen quality, display mode | A mouse that can hover, a standard colour screen, and a browser window, also with a touch screen or in full screen |
| Colour scheme, reduced motion, contrast | Fixed defaults; the user may share the real one, per site |
| Processor, memory, GPU, battery, sensors, devices | Not available, or one fixed value |
| Network (TLS and HTTP/2 settings, header order) | The same for every user |

These apply from stage 1: CSS and network requests can fingerprint a user without
any JavaScript.

### 6.2 Tracking

- Known trackers are blocked with a list shipped inside the browser.
- Known tracking parameters are removed from addresses, on navigation and when a
  link is copied.
- `Referer` is the origin only, and is not sent at all to other sites.
- Location and device metadata are removed from photos the user uploads (stage 2).

### 6.3 Data flows

This section is the record that OTF's Privacy Policy requires. A change that adds
a data flow must add it here first.

| What | Goes to | When |
|---|---|---|
| Page and resource requests | The sites the user opens, and those they embed | On navigation |
| Host names | The system's DNS resolver ([Q7](DECISIONS.md#open-questions)) | On navigation |
| Search text | The search engine the user chose | On search |
| **Anything** | **OTF** | **Never** |

| Stored locally | Encrypted | How to delete it |
|---|---|---|
| Settings, search engine | Yes | Reset in settings |
| Bookmarks | Yes | Per item, or all |
| History ([Q8](DECISIONS.md#open-questions)) | Yes | Per item, per site, or all |
| Kept site data | Yes, one file per site | Per site, or all |
| Downloads | No, they are the user's files | As any file |

There is no crash reporting. A crash writes a local report that the user can read
and choose to attach to a bug.

### 6.4 What we do not promise

- **Sites can tell that you use this browser.** A new engine behaves differently
  from others. We make users look like *each other*, and while there are few of
  them, that alone narrows the search.
- **Your IP address is visible** to every site. Use Tor or a VPN to hide it.
- **We do not hide you from your network.** It can still see which servers you
  contact.

## 7. Security

### 7.1 Threats

| Attacker | What we defend |
|---|---|
| A hostile page | The user's files, other sites, the browser, the operating system |
| A hostile page that has taken over its own process | The same; it keeps only its own origin's data |
| A hostile server or network | Page contents and passwords in transit |
| A hostile image, font or PDF | As a hostile page |
| Someone who copies the profile from disk | Kept site data, history, bookmarks |

**Out of scope:** malware already running as the user, a hostile operating system,
and someone using an unlocked session.

### 7.2 Guarantees

1. Web content is only ever processed inside a sandboxed process.
2. A page process has no access to files, the network, devices or other processes,
   except by asking.
3. Different origins never share a page process.
4. The browser's own interface is never drawn by web content or built from it.
5. No machine code is generated while running: there is no JIT.
6. Malformed input is an error, never a crash of the browser.

If the sandbox cannot be set up, the browser refuses to open pages. There is no
switch to turn it off in a release build.

## 8. The browser

### 8.1 Features of the initial release

| Feature | Detail |
|---|---|
| **Tabs** | Open, close, reorder, reopen the last closed |
| **Address bar** | Addresses and search. Shows the site clearly, and names in other scripts safely |
| **Search** | No default. The user picks an engine on first run, or none |
| **Workspaces** | Separate sets of tabs whose site data is never shared |
| **Private tabs** | Nothing is kept: no history, no saved site data. Private tabs of one workspace share one temporary session |
| **Bookmarks and history** | Local only |
| **Downloads** | Ask where to save. Files are never opened automatically |
| **Find in page, zoom, copy** | |
| **Settings** | Few, with safe defaults |

### 8.2 Privacy panel

One click from the address bar. For the current page it shows, in plain words:
- the connection and the certificate;
- what was blocked, and from whom;
- what the page needed that the browser does not support;
- the site's permissions and stored data, with switches to change them.

### 8.3 Interface

- Native, drawn by the browser itself, with no web technology.
- Light and dark, following the system.
- Every action can be done with the keyboard, with a visible focus outline.
- The interface honours the system's text size, contrast and reduced-motion
  settings, and never tells pages about them.
- Text input works with input methods, such as those for Tamil and Chinese.
- When nothing changes, the browser does no work.

## 9. Platforms, updates and licence

| | |
|---|---|
| **First platform** | Linux, x86-64 |
| **Later** | Windows, then macOS |
| **Updates** | Through the system's package manager. The browser never checks for updates itself |
| **Licence** | AGPL-3.0 |
| **Versions** | Semantic Versioning. No release is called 1.0 or stable before screen readers work |

## 10. Accessibility

> [!CAUTION]
> **SCREEN READERS DO NOT WORK IN THE INITIAL RELEASE.**

Accessibility is one of OTF's principles, and this is a **temporary exception** to
it, recorded in [D18](DECISIONS.md#d18-screen-readers-come-after-the-initial-release).
It is the first milestone after the initial release
([PLAN M10](PLAN.md#m10-screen-reader-support)).

**Must be repeated** in the README, on the download page and in the notes of every
release until it is fixed.

**Works from the initial release:** full keyboard use, visible focus, zoom, the
system's text size, contrast and reduced motion in the interface.

**Built in from the start, so the rest can follow:** every interface element has a
role, a name and a stable ID, and the DOM keeps the meaning of HTML and ARIA.

**A site can never tell** whether an assistive tool is in use.

## 11. Limits

Every resource a page can use has a limit, on by default. Reaching one stops that
page, with an explanation, and nothing else. Values are set by the milestone that
builds each part.

| Limit | Set in |
|---|---|
| Response size, header size, redirects, open connections | M3 |
| DOM nodes: 1,000,000. Elements open inside each other: 1,024. Attributes added to an element by later tags: until it has 1,000. Attributes copied for unclosed formatting: 64 MiB | M4 |
| Tokens in a value once its `var()` are replaced: 65,536. Custom properties that each need the next: 200 | M5 |
| Lengths: 33,554,432 CSS pixels. Text: 10,000 CSS pixels high. What is more is cut to that, and stops nothing | M5 |
| Selectors inside each other, by functions or nested rules: 32. The same for media conditions and calculations | M5 |
| Boxes: 2,000,000. Boxes inside each other: 16,384. Text of one paragraph: 4 MiB, and an amount of work that is enough for about 100 KB | M6 |
| Lines of a grid: 10,000 each way. An item beyond that is moved to the last | M6 |
| Columns of a table: 10,000. Cells beyond that are in the last | M6 |
| Memory of the styles: 512 MiB. Names in a `font-family` that count: 64 | M6 |
| Memory of the boxes and where they are: 1 GiB | M6 |
| Style rules and selectors, and each update of the layout: an amount of work that takes some seconds | M6 |
| Shapes, letters and dashes of a picture: 4,000,000. How often it is covered: 5,000 times by plain colours, where gradients, shadows, opacity and round corners that cut count 50 times | M7 |
| Image size in pixels, memory for decoded images | M7 |
| The keyboard layout from the desktop: 1 MiB, key numbers up to 4,095, 16,384 symbols, 32 layouts, 64 levels. Beyond that keys have numbers and no letters | M1 |
| Memory per page process | M2 |
| Stored data per site | M8 |
| Script time, memory and nesting | M12 |

## 12. Left out

| Left out | Why |
|---|---|
| Plain HTTP | No privacy or integrity |
| Service workers, push, background sync | Code and storage that outlive the page |
| Third-party cookies, ad and attribution APIs | Tracking |
| USB, Bluetooth, Serial, HID, MIDI, NFC, sensors, battery | Attack surface and fingerprinting |
| DRM | Closed code we cannot inspect |
| JIT, plugins, quirks mode, sloppy-mode JavaScript | Attack surface and legacy |
| Extensions | They can read every page. What most people need them for is built in |
| Accounts and sync | Would need a service |
| Guest mode | Forgetting by default, private tabs and workspaces cover it |

**Not at first:** WebGL, WebGPU, WebRTC, WebAssembly, camera, microphone, location,
and developer tools (planned as a separate developer build).
