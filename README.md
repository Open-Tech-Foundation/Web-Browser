<div align="center">

# OTF Web Browser

***A private, secure browser for the modern web, on an engine of our own: written in Rust, no telemetry, no legacy***

[Specification](docs/SPEC.md) | [Architecture](docs/ARCHITECTURE.md) | [Plan](docs/PLAN.md) | [Decisions](docs/DECISIONS.md)

</div>

<div align="right">

*An [Open Tech Foundation](https://opentechf.org/) project*

</div>

> Sites get nothing by default and are forgotten when you leave. Every page runs
> in a sandbox of its own, and every user looks like every other.

> [!WARNING]
> **Design stage: there is nothing to run yet.** This page describes what is being
> built. Progress is in the [plan](docs/PLAN.md).

> [!CAUTION]
> **NOT ACCESSIBLE TO SCREEN READER USERS YET.**
> The initial release will **not** work with screen readers such as Orca, NVDA,
> Narrator or VoiceOver. If you rely on one, you will not be able to use it yet.
> This is a known gap, not an oversight. Support is the first milestone **after the
> initial release**, with OTF's own [accessibility kit](docs/PLAN.md#m10-screen-reader-support).

## What makes it different

Most browsers start from the whole web and add privacy on top. This one starts from
privacy and adds the web in stages.

| | Here | In most browsers |
| --- | --- | --- |
| 🧠 **Forgets by default** | A site's cookies, storage and cache are gone when you close it, unless you choose to keep it | Kept until you delete them |
| 🎭 **Everyone looks the same** | Fonts, sizes, clock, time zone and drawing give every user the same answers, from the first design on | Your machine's real values, or partly hidden ones |
| 🧱 **A process per origin** | `mail.example.org` and `shop.example.org` never share a process | Chrome and Firefox separate whole sites by default |
| 🚫 **No JIT** | Never creates machine code, closing off a leading source of browser exploits | On by default |
| 🔒 **HTTPS or nothing** | Plain HTTP is refused, and a bad certificate has no "continue anyway" | You can click through, or it falls back |
| 🔕 **Never calls home** | No telemetry, accounts, sync, crash reports or update checks | Contacts its maker for some of these |
| 🪟 **An interface pages cannot touch** | Native, with no web technology, settings included | Partly built from web pages with special rights |
| 🧹 **No legacy** | No quirks mode, sloppy JavaScript, plugins, DRM, service workers or device access | Decades of it |
| 🦀 **An engine of our own** | Written in Rust, with our `unsafe` code confined to one small crate; layout, text, images and drawing are OTF's own | Blink, Gecko or WebKit, mostly C++ |

### What you give up

The same choices have a price, and we would rather say it here:

- **Many websites will not work.** The initial release is for **reading**: no
  JavaScript, and no signing in.
- **Scripts will be slow** when they come, because there is no JIT.
- **No extensions, video calls or offline apps.**
- **It does not make you anonymous.** Sites see your IP address, and can tell which
  browser you use. See [what we do not promise](docs/SPEC.md#64-what-we-do-not-promise).

## Compared with other browsers

| | **OTF Web Browser** | Chrome | Firefox | Safari | Tor Browser |
| --- | --- | --- | --- | --- | --- |
| **Engine** | Its own | Blink | Gecko | WebKit | Gecko |
| **JavaScript JIT** | None | On | On | On; off in Lockdown Mode | On; off at "Safer" |
| **Site data after closing** | Forgotten | Kept | Kept | Kept | Forgotten on exit |
| **Fingerprinting** | Users look alike | Little protection | Some protection | Some protection | Users look alike |
| **Hides your IP address** | No | No | No | No | **Yes** |
| **Runs most websites** | No | **Yes** | **Yes** | **Yes** | Most |
| **Screen readers** | Not yet | **Yes** | **Yes** | **Yes** | **Yes** |
| **Maturity** | Design stage | Mature | Mature | Mature | Mature |

Our column is the design; the others are their defaults on a computer, in December
2026. Sources are in [RESEARCH.md](docs/RESEARCH.md#1-other-browsers). If you need
anonymity today, use Tor Browser. For another new, independent engine, see
[Ladybird](https://ladybird.org).

## Stages

| Stage | What works |
| --- | --- |
| **1. Read** (initial release) | Articles, documentation, blogs: links, scrolling, tabs, workspaces, private tabs, bookmarks |
| **2. Interact** | Forms, logins, passkeys, light JavaScript |
| **3. Applications** | Complex web apps, audio and video |

Linux comes first, then Windows and macOS.

## Built from

OTF's own projects do most of the work below the engine.

| Project | Used for |
| --- | --- |
| [2D-Engine](https://github.com/Open-Tech-Foundation/2D-Engine) | Drawing |
| [Fonts](https://github.com/Open-Tech-Foundation/Fonts) | Text and web fonts |
| [Pixels](https://github.com/Open-Tech-Foundation/Pixels) | Images |
| [Compress](https://github.com/Open-Tech-Foundation/Compress) | Decompression |
| [edb](https://github.com/Open-Tech-Foundation/edb) | Storage |
| [TreeFrame](https://github.com/Open-Tech-Foundation/TreeFrame) | Layout and painting of the browser's own interface |
| [es-engine](https://github.com/Open-Tech-Foundation/es-engine) | JavaScript, from stage 2 |

HTML, CSS, the DOM, page layout, the sandbox and the interface are written here. The
crates are listed in [ARCHITECTURE.md](docs/ARCHITECTURE.md#3-crates).

## Design

| Pillar | In one line |
| --- | --- |
| **Pages ask, the browser decides** | A page process has no files, network or devices, only checked messages. |
| **Pages send pixels** | The trusted side never reads HTML, CSS, images or scripts. |
| **A dedicated layout engine** | Built for incremental updates, with read-only results. |
| **Quiet when idle** | When nothing changes, nothing runs. |
| **Unsupported is said, not hidden** | A panel shows what a page needed and did not get. |

## Documentation

| Doc | Purpose |
| --- | --- |
| [SPEC.md](docs/SPEC.md) | What it does: web support, privacy, security, features, what is left out |
| [ARCHITECTURE.md](docs/ARCHITECTURE.md) | Hard rules, processes, crates, page pipeline, storage |
| [DECISIONS.md](docs/DECISIONS.md) | Each decision, what was rejected, and open questions |
| [PLAN.md](docs/PLAN.md) | Milestones and their checks |
| [TESTING.md](docs/TESTING.md) | How it is checked |
| [RESEARCH.md](docs/RESEARCH.md) | Evidence: other browsers, measurements, sources |
| [SECURITY.md](SECURITY.md) | Reporting a vulnerability |
| [CHANGELOG.md](CHANGELOG.md) | What changed, per release |

## Develop

```sh
tsr --list       # every task
tsr ci           # what a change must pass: documents, crate rules, fmt, clippy, tests
tsr deny         # supply chain: licences, advisories, allowed crates (cargo-deny)
```

Requires Rust 1.98.1+ and Python 3. Tasks are defined in `tasks.toml` and run with
[tsr](https://tsr.opentechf.org).

The earlier, Chromium-based browser is archived and shares no code with this one.

## License

AGPL-3.0 — see [LICENSE](LICENSE).
