# OTF Web Browser — Research

What we learned from other browsers and from trying things, with sources. Evidence
only: the choices drawn from it are in [DECISIONS.md](DECISIONS.md).

---

## 1. Other browsers

Checked on 2026-12-23 and 24, for computers. **†** marks general knowledge that was
not checked against a source; check it before relying on it.

### 1.1 Processes

| | Chrome | Firefox | Safari | Ladybird (alpha) |
|---|---|---|---|---|
| **Page isolation** | Per site. Per origin only as an option [1] | Per site [2] | Separate page processes; isolating frames from other sites is off by default in WebKit's source [3] | Per site; a setting chooses site or origin for tabs [4] |
| **Networking** | Own process. In the source, sandboxed on macOS, off by default on Windows and Linux [5] | Mostly in the main process † | Own sandboxed process † | A sandboxed process for each site [4] |
| **Images** | In the page process † | In the page process † | Mostly in the page process † | A sandboxed process for each site [4] |
| **Graphics** | GPU process [1] | GPU process on some systems † | GPU process † | Sandboxed compositor process [4] |

Defaults in source code can differ from what is shipped: Chrome can change them
remotely, and Apple can in Safari.

Tor Browser is based on Firefox and adds its own settings. We did not check how it
isolates processes.

### 1.2 Privacy and scripts

| | Finding |
|---|---|
| **JIT** | On by default in Chrome, Firefox and Safari †. Safari turns it off in Lockdown Mode †. Tor Browser turns it off at "Safer" [6]. Ladybird added one in October 2026 [7] |
| **Fingerprinting** | Tor Browser aims for the same fingerprint for all users [8]. Brave changes values at random [9]. Firefox blocks known fingerprinting scripts and has stronger protection in private and strict modes [10]. Safari extended its protection to all browsing in version 26, according to press reports [11] |
| **Plain HTTP** | Chrome announced a warning by default from version 154, October 2026; we did not confirm that it shipped [12]. Safari, Firefox and Edge try HTTPS first, with an optional warning before falling back [13] |
| **Site data** | Kept until deleted in Chrome, Firefox and Safari †, with some automatic limits. Tor Browser clears it on restart [14] |

### 1.3 Ladybird

The nearest to us: also a new engine without older code. Worth studying before M2:
- Its sandbox on Linux is built from seccomp and Landlock [4].
- Each helper has a written policy of what it may use, the same on every system [4].
- Its processes are started by one that does not draw the interface [4].

It differs in language, in having a JIT, and in aiming at the whole web.

### 1.4 Line heights in Chrome

Measured by `tsr chrome:fonts` in 645 cases: 5 pairs of ascent and descent in 129 sizes.

- Chrome rounds the ascent and the descent of a font to whole pixels, each on its own.
  `line-height: normal` is the sum of the two. This holds in 644 of the cases. In the other
  one a value lies exactly between two pixels.
- If rounding made the descent smaller, Chrome on Linux takes one pixel from the ascent
  and gives it to the descent. This does not change the height of the line.

CSS asks for none of it, and does not forbid it.

### 1.5 Sources

1. [Chromium: process model and site isolation](https://chromium.googlesource.com/chromium/src/+/main/docs/process_model_and_site_isolation.md)
2. [Mozilla: Firefox's site isolation](https://hacks.mozilla.org/2021/05/introducing-firefox-new-site-isolation-security-architecture/), [process model](https://firefox-source-docs.mozilla.org/dom/ipc/process_model.html)
3. [WebKit: preferences](https://raw.githubusercontent.com/WebKit/WebKit/main/Source/WTF/Scripts/Preferences/UnifiedWebPreferences.yaml), `SiteIsolationEnabled`
4. [Ladybird: process architecture](https://github.com/LadybirdBrowser/ladybird/blob/master/Documentation/ProcessArchitecture.md)
5. [Chromium: sandbox features](https://github.com/chromium/chromium/blob/main/sandbox/policy/features.cc), `kNetworkServiceSandbox`
6. [Tor: disabling JITs](https://lists.torproject.org/mailman3/hyperkitty/list/tbb-dev@lists.torproject.org/thread/IWOBHHER7CSPVCQSG4M72LK7C7XG4BLE)
7. [Flavio Copes: Ladybird](https://flaviocopes.com/ladybird.md)
8. [Tor: browser fingerprinting](https://blog.torproject.org/node/1758)
9. [Brave: fingerprinting protections](https://github.com/brave/brave-browser/wiki/Fingerprinting-Protections)
10. [Mozilla: protection against fingerprinting](https://support.mozilla.org/kb/firefox-protection-against-fingerprinting)
11. [9to5Mac: Safari in iOS 26](https://9to5mac.com/2025/07/29/with-ios-26-safari-will-counter-one-of-the-webs-most-invasive-tracking-methods/)
12. [Google: HTTPS by default](https://blog.google/security/https-by-defau/)
13. [Chromium: ask before HTTP](https://chromium.googlesource.com/chromium/src/+/main/docs/security/ask-before-http/ask-before-http-adoption-guide.md)
14. [Tor Browser design](https://www.torproject.org/projects/torbrowser/design), an older version

## 2. OTF projects

From their documents and source, on 2026-12-23.

| Project | Finding |
|---|---|
| **2D-Engine** | CPU only; a GPU backend is planned. Its README calls it "not fast yet" |
| **TreeFrame** | Typeset's layout and painter as a project of their own. It finds the element at a point, gives an accessibility tree, and keeps a `Document` that is changed instead of rebuilt. Not released yet |
| **ES-Runtime** | Its HTTP protocol crate has no I/O and no dependencies. Its client uses the runtime's error types, permissions and trust store. HTTP/3 is planned, not present |
| **es-engine** | Strict mode only, no JIT. Its first version leaves out promises, modules, RegExp and typed arrays |
| **edb** | File and in-memory storage behind a replaceable backend. Leaves encryption to its host |

## 3. Interface prototype

2026-12-23. A 1280×96 browser frame with tabs, buttons and an address bar, laid out
and drawn with Typeset 0.2 and 2D-Engine 0.4. Everything was rebuilt for each frame:
200 frames, one thread, median.

| Step | 8 tabs | 40 tabs |
|---|---|---|
| Style, layout and scene | 2.1 ms | 7.2 ms |
| Drawing at 2× | 3.3 ms | 3.6 ms |

A frame at 60 Hz has 16.7 ms. Showing the result in a window was not measured. The
prototype is not committed; the benchmark in M1 replaces these numbers.

## 4. Accessibility library

2026-12-24. Crates that AccessKit 0.25 brings in, build-time ones included, counted
with `cargo tree`:

| Part | Crates |
|---|---|
| Description format alone | 3 |
| macOS | 12 |
| Windows | 22 |
| Linux | 85, mostly for D-Bus |
