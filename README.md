<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/banner-dark.svg">
  <img src="assets/readme/banner-light.svg" alt="Sail, a personal browser for macOS and Windows" width="100%">
</picture>

<br>

**A personal browser for macOS and Windows, written in Rust.**<br>
Tabs and spaces in a sidebar, an ad blocker inside, extensions from the Chrome Web Store,<br>
and pages drawn by the engine your system already has.

**[Install](#install)** · [Releases](https://github.com/Manuel-Mezzanotte/Sail/releases) · [How it's built](#architecture)

<br>

![macOS 13 or later](https://img.shields.io/badge/macOS-13%20or%20later-24365f?style=flat-square&logo=apple&logoColor=white)
![Apple Silicon](https://img.shields.io/badge/Apple%20Silicon-arm64-24365f?style=flat-square)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%C2%B7%2011%20x64-4a72c4?style=flat-square&logo=windows&logoColor=white)
![Rust 1.100](https://img.shields.io/badge/Rust-1.100-b83d10?style=flat-square&logo=rust&logoColor=white)
![Drawn with GPUI](https://img.shields.io/badge/UI-GPUI-2f74f5?style=flat-square)
![WebKit and WebView2](https://img.shields.io/badge/pages-WebKit%20%C2%B7%20WebView2-7ea6f0?style=flat-square)
![Interface in Italian](https://img.shields.io/badge/interface-Italiano-14a37f?style=flat-square)
![macOS beta, Windows alpha](https://img.shields.io/badge/status-macOS%20beta%20%C2%B7%20Windows%20alpha-e2b340?style=flat-square)

[Install](#install) ·
[Why Sail](#why-sail) ·
[Features](#what-it-does) ·
[Mac and Windows](#mac-and-windows) ·
[Shortcuts](#shortcuts) ·
[Build it](#build-it) ·
[Architecture](#architecture) ·
[Privacy](#privacy) ·
[Roadmap](#status-and-roadmap)

**English** · [Italiano](docs/README.it.md)

</div>

<br>

> [!NOTE]
> **The Mac version is in beta, the Windows version in alpha.** Sail is made by one person, for his own use first, and its interface is in Italian. On the Mac it is already in good shape; on Windows it is new, and several things are still to be fixed and optimized.

## Install

One command downloads the latest version, installs it and opens it. Run the same command again to update.

### macOS · beta

Paste it in **Terminal**:

```bash
curl -fsSL https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install-macos.sh | bash
```

Sail goes in the Applications folder. It needs a Mac with Apple Silicon and macOS 13 or later; extensions need macOS 15.4.

### Windows · alpha

> [!WARNING]
> **The Windows version is an alpha.** It works, but several things are still to be fixed and optimized: expect bugs and rough edges.

Paste it in **PowerShell**:

```powershell
irm https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install.ps1 | iex
```

Sail goes in `%LOCALAPPDATA%\Programs\Sail`, for your user only: no administrator needed. It needs Windows 10 or 11 on x64, with WebView2, which is part of Windows 11 and comes with Edge on Windows 10.

To make it your default browser: in Sail, **Impostazioni › Generale › Rendi predefinito**.

<details>
<summary><b>What the commands do</b></summary>

<br>

Both scripts are in this repository, [`scripts/install-macos.sh`](scripts/install-macos.sh) and [`scripts/windows/install.ps1`](scripts/windows/install.ps1), and they are attached to every [release](https://github.com/Manuel-Mezzanotte/Sail/releases) together with the two zips.

- They download the zip of the latest release, about 30 MB.
- If Sail is open, they ask it to quit first, so it saves its tabs.
- They replace the app and nothing else: your tabs, history and settings stay where they are.
- On Windows they also add Sail to the Start menu and to the browsers in **Settings › Apps › Default apps**, and register the `sail://` links.
- Then they open Sail.

Sail is not notarized by Apple nor signed for Windows. Installed with the command it opens straight away; a zip downloaded with a browser gets the system's warning first (on the Mac, **System Settings › Privacy & Security › Open Anyway**; on Windows, **More info › Run anyway**).

</details>

## Why Sail

Every browser had something missing, and every change made to one went away with the next update. Sail is a browser of its own, where each feature is there because it was wanted, and stays.

<table>
  <tr>
    <td><b>Light</b></td>
    <td>The interface is native, not a web page. Sail's own process stays between 150 and 260 MB with a window open, and a tab left alone for 15 minutes goes to sleep and gives its memory back.</td>
  </tr>
  <tr>
    <td><b>Native</b></td>
    <td>Rust, drawn on the GPU through <a href="https://github.com/zed-industries/zed">GPUI</a>, the framework made for Zed: Metal on the Mac, DirectX on Windows.</td>
  </tr>
  <tr>
    <td><b>The system's engine</b></td>
    <td>Pages open in WebKit on the Mac and in WebView2, Edge's engine, on Windows. There is no Chromium to build or carry along: the whole download is about 30 MB.</td>
  </tr>
  <tr>
    <td><b>Ad blocker inside</b></td>
    <td>EasyList, EasyPrivacy and EasyList Italy, built into the browser instead of added as an extension, plus scripts made for YouTube's and Twitch's ads.</td>
  </tr>
  <tr>
    <td><b>Arc and Zen's ideas</b></td>
    <td>A vertical sidebar, spaces with their own colour and sign-ins, favorites on top, Peek, split view, folders, an archive for tabs left behind.</td>
  </tr>
  <tr>
    <td><b>Private</b></td>
    <td>No account and no telemetry. Sail goes online only for the pages you open and the few things listed in <a href="#privacy">Privacy</a>.</td>
  </tr>
</table>

## What it does

### The sidebar

At the top the **favorites**, the same in every space; below them the current **space** and its tabs. Each space has a name, a colour, an icon and, if you want, its own cookies, so you can be signed in to two accounts of the same site. Drag a tab onto another to move it, onto a space's dot to send it there, among the favorites to keep it.

The sidebar widens from its edge and folds to icons with <kbd>⌘</kbd> <kbd>S</kbd>. Hover a tab to see its page; downloads show in the sidebar too, as in Arc and Zen.

### A bar for everything

<kbd>⌘</kbd> <kbd>T</kbd> and <kbd>⌘</kbd> <kbd>L</kbd> open one bar over the page: type an address or a search, and it offers your open tabs, your history and Sail's own commands. From any other app, <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>Space</kbd> (<kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Space</kbd> on Windows) brings Sail forward with its launcher: tabs, tasks, notes, downloads and history.

### Pages that behave

- **No ads, no trackers:** the lists update themselves every four days, and the blocker can be turned off for a single site. Tracking parameters come off links, https comes first, cookie banners are hidden.
- **Picture in picture by itself:** leave the tab of a video you are watching and the video follows you, in the sidebar on the Mac or in its own small window.
- **Sleeping tabs:** a tab idle for 15 minutes, with nothing playing, closes its page; click it and it comes back where it was. When memory runs low they sleep sooner.
- **Every site its own way:** zoom, camera, microphone, location and the ad blocker, remembered site by site, plus Boost for your own style and script on a site.

### Extensions from the Chrome Web Store

Open the store in Sail and the button reads **Aggiungi a Sail**. Extensions get their button under the address, their popup, their options page, and the parts of Chrome's API they need; Sail asks you before giving them more permissions.

### A new tab, and your day

The new tab shows the sky of the hour **woven in ASCII characters** (or a painting, an image of yours, or nothing), with a greeting, the clock, the search and your most visited sites. Beside the page there are the **panels of the day**:

- **Tasks** written in words, such as «domani alle 10 chiamare Marco», with `#lists` and `!` for priority.
- **Notes** in Markdown, shown formatted as you write.
- **Time** on each site, with a focus mode that pauses the sites that distract you.
- **Bookmarks**, apart from the favorites.

### Developer tools, drawn by Sail

<kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>I</kbd> opens tools with eight tabs, as in Chrome: Elements, Console, Network, Sources, Performance, Application, Security and Checks, plus a device view and the page's rendering options. They look like the rest of Sail on both systems.

### Themes and glass

Mezzanotte, Cielo, Chiaro, Automatico, or your own, made from up to three colours and kept among your themes. The window is glass: Liquid Glass on macOS 26, Acrylic on Windows.

<details>
<summary><b>Everything, area by area</b></summary>

<br>

| Area | What is there |
|:--|:--|
| **Tabs** | Spaces, favorites, folders, two tabs side by side, Peek with <kbd>⌥</kbd>-click, the archive of idle tabs, sleeping tabs, tabs dragged between spaces, the last closed tab and window reopened |
| **Windows** | Several windows, each with its own spaces and tabs and the favorites in common; private windows; every window back where it was, even on another screen |
| **Pages** | Clear error pages, find in page, reader mode, translation, print and save as PDF, page source, zoom per site, the address of a link shown at the bottom |
| **Privacy** | The ad blocker, YouTube's and Twitch's ads skipped, tracking parameters removed, https first, cookie banners hidden, cookies and data cleared per site |
| **Extensions** | The Chrome Web Store, popups and options, a folder with a `manifest.json` loaded as it is, each one on and off from the settings |
| **Downloads** | A folder of your choice, pause and resume, the list in the sidebar, files marked as coming from the internet |
| **Passwords** | Saved in the Mac's Keychain or in Windows' Credential Manager, and filled in from the sign-in field |
| **Your day** | Tasks, notes, time on sites, focus mode, bookmarks, the launcher from any app |
| **Sites as apps** | A site in the Dock or in the Start menu, opening in Sail |
| **Import** | From Chrome, Arc and Edge |
| **The system** | Default browser, `sail://` links for Raycast and Alfred, `mailto:` and `tel:` to the right apps, Handoff on the Mac, the Jump List on Windows |
| **Memory** | Sleeping tabs, and a memory log written every 15 minutes, with every process of the engine |

</details>

## Mac and Windows

The Mac version is in beta, the Windows version in alpha. The app is the same code on both systems; what touches the system lives in one crate per system, with the same names on both sides.

| | macOS | Windows |
|:--|:--|:--|
| **Pages** | WebKit (`WKWebView`) | WebView2, Edge's engine |
| **Ad blocker** | The lists turned into WebKit's content rules, applied in its network process | Brave's adblock engine on every request |
| **Extensions** | Apple's `WKWebExtension` (macOS 15.4), with Sail filling in the parts of Chrome's API that WebKit lacks | WebView2's own; no native messaging, which WebView2 does not open to apps |
| **Picture in picture** | In the sidebar, or the system's window | The browser's own window |
| **Passwords** | Keychain | Credential Manager |
| **Glass** | Liquid Glass (macOS 26) or the classic blur | Acrylic |
| **Keys** | <kbd>⌘</kbd> | <kbd>Ctrl</kbd>, plus <kbd>F5</kbd>, <kbd>Ctrl</kbd> <kbd>F5</kbd> and <kbd>Alt</kbd> with the arrows |

## Shortcuts

On Windows, <kbd>Ctrl</kbd> takes the place of <kbd>⌘</kbd> and <kbd>Alt</kbd> of <kbd>⌥</kbd>.

<table>
  <tr>
    <td><kbd>⌘</kbd> <kbd>T</kbd></td>
    <td>New tab, from the command bar</td>
    <td><kbd>⌘</kbd> <kbd>L</kbd></td>
    <td>The page's address</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>T</kbd></td>
    <td>Reopen the last closed tab</td>
    <td><kbd>⌘</kbd> <kbd>1</kbd> … <kbd>9</kbd></td>
    <td>Tab 1 to 9</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>S</kbd></td>
    <td>Fold or widen the sidebar</td>
    <td><kbd>⌘</kbd> <kbd>D</kbd></td>
    <td>Add to or remove from the favorites</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd></td>
    <td>New space</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>→</kbd></td>
    <td>Next space</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>F</kbd></td>
    <td>Find in page</td>
    <td><kbd>⌘</kbd> <kbd>Y</kbd></td>
    <td>History</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>P</kbd></td>
    <td>Picture in picture</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>R</kbd></td>
    <td>Reader mode</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>K</kbd> · <kbd>E</kbd> · <kbd>U</kbd> · <kbd>B</kbd></td>
    <td>Tasks · Notes · Time · Bookmarks</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>I</kbd></td>
    <td>Developer tools</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>Space</kbd></td>
    <td>The launcher, from any app</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>N</kbd></td>
    <td>Private window</td>
  </tr>
</table>

## Build it

The [license](LICENSE) lets you read this code, not copy, build or run it: to use Sail, [install it](#install). These steps are for the author, and for whoever he allows in writing.

**On the Mac** you need Apple Silicon, macOS 13 or later, [rustup](https://rustup.rs), and Xcode with the Metal toolchain, selected with `xcode-select`. **On Windows**, rustup and Visual Studio's Build Tools with the C++ tools and the Windows SDK. The Rust version in `rust-toolchain.toml` installs itself.

```bash
git clone https://github.com/Manuel-Mezzanotte/Sail.git
cd Sail

cargo run -p sail                         # run it
SAIL_DATA_DIR=/tmp/try cargo run -p sail  # with a data folder of its own, to try things
scripts/install.sh                        # build it and install /Applications/Sail.app
scripts/release-macos.sh                  # or pack dist/Sail-macos.zip
```

On Windows, `cargo run -p sail` works the same, and `powershell -ExecutionPolicy Bypass -File scripts\windows\release.ps1` packs `dist\Sail-windows-x64.zip`, with the C runtime inside `sail.exe`.

Addresses and searches given after `--` open as tabs: `cargo run -p sail -- github.com "weather in Trento"`.

## Architecture

Sail is a Cargo workspace. The app never asks which system it runs on: it writes `platform::…`, and the build picks the crate of that system.

```mermaid
flowchart LR
    app(["<b>sail</b><br>window, sidebar, new tab,<br>panels, settings, tools"])

    app --> ui["<b>Drawing</b><br>GPUI · gpui-component"] --> ui_on["Metal on the Mac,<br>DirectX on Windows"]
    app --> core["<b>core</b><br>session, history, tabs' rules,<br>ad blocker, tasks, notes"] --> core_on["SQLite,<br>Brave's adblock engine"]
    app -- "platform::" --> mac["<b>macos</b><br>pages, Keychain, Dock"] --> mac_on["WebKit, through objc2"]
    app -- "platform::" --> win["<b>windows</b><br>pages, Credential Manager,<br>Start menu"] --> win_on["WebView2, through webview2-com"]
    mac --> web["<b>web</b><br>page events,<br>Sail's JavaScript"]
    win --> web

    classDef hull fill:#0f1b33,stroke:#0f1b33,color:#ffffff
    classDef crate fill:#4a72c4,stroke:#4a72c4,color:#ffffff
    classDef engine fill:#dde7fb,stroke:#b4c8f0,color:#0f1b33
    class app hull
    class ui,core,mac,win,web crate
    class ui_on,core_on,mac_on,win_on engine
    linkStyle default stroke:#7d93c9,stroke-width:1.5px
```

<details>
<summary><b>The crates, one by one</b></summary>

<br>

| Crate | What it does |
|:--|:--|
| `crates/sail` | The app: windows, sidebar, new tab, panels of the day, settings, developer tools, menus and shortcuts |
| `crates/core` | The model, with no interface and with its tests: the address bar, the rules for picture in picture and sleeping tabs, session, history in SQLite, the ad blocker's lists, download names, tasks and notes, extensions |
| `crates/web` | What is the same on every system: the events of the pages and Sail's JavaScript |
| `crates/macos` | The Mac: one `WKWebView` per tab, its place in the window and its events, content rules, extensions, native windows over the page, files, images, Keychain |
| `crates/windows` | Windows, with the same names: one WebView2 per tab, downloads, extensions, the tools through the DevTools protocol, Brave's engine for the ad blocker, Windows' dialogs, Credential Manager, one Sail per data folder |

Sail's scripts run in a content world of their own: the page shares the DOM with them but cannot see them or pretend to be Sail.

</details>

## Development

```bash
cargo test --workspace                     # 139 tests, with no window on screen
cargo clippy --workspace --all-targets     # no warnings
scripts/window-shot.sh shot.png            # a picture of Sail's window alone
scripts/windows/vm.sh try                  # Sail on a Windows virtual machine, from the Mac
```

- Set `SAIL_DATA_DIR` to a folder of its own when trying things, so your real tabs and settings stay untouched. `SAIL_DEBUG=1` writes the pages' events to the terminal.
- Code and commits are in English, the documents in `docs/` in Italian.

| Document | |
|:--|:--|
| [`docs/HANDOFF.md`](docs/HANDOFF.md) | Where the project stands: the idea, the choices, how it is made, what is done and what is left |
| [`docs/PIANO-WINDOWS.md`](docs/PIANO-WINDOWS.md) | The Windows version, phase by phase, with what WebView2 allows and what it does not |
| [`docs/PIANO-ASPETTO.md`](docs/PIANO-ASPETTO.md) | The look: sidebar, glass, themes and the ASCII skies |
| [`docs/PIANO-STRUMENTI.md`](docs/PIANO-STRUMENTI.md) | The developer tools, tab by tab |

## Privacy

Sail collects nothing and has no account. Besides the pages you open, it connects only to:

- **the ad blocker's lists** (easylist.to, easylist-downloads.adblockplus.org, secure.fanboy.co.nz), every four days;
- **each site's own icon**, from the site itself;
- **the Chrome Web Store** (clients2.google.com), when you install extensions and once a day to update them;
- **the search engine you choose** (Google, DuckDuckGo, Bing, Ecosia, Kagi or Startpage), when you search;
- **Google Translate**, only when you ask to translate a page;
- **GitHub**, only when you run the install command.

The engines belong to the system: WebKit is updated with macOS, WebView2 by Windows together with Edge.

## Status and roadmap

Sail was born on 23 November 2026 and runs on the author's Mac. The eight phases of the Windows version were completed on 29 November 2026; what comes next:

- [x] The Mac: tabs, spaces, ad blocker, extensions, panels of the day, developer tools, themes
- [x] Windows, in alpha: the same app on WebView2, with its install command (0.1.0)
- [ ] Windows out of alpha: the problems found on real PCs fixed, and the speed tuned
- [ ] An assistant inside the browser
- [ ] Signing in with Google on Windows
- [ ] Updates from Sail itself, without running the command again

<details>
<summary><b>Known limits</b></summary>

<br>

- The interface is only in Italian.
- The Mac version is for Apple Silicon only, and is not notarized.
- On Windows: no native messaging for extensions, nor buttons without a popup; extensions get every permission their manifest asks for at once; the video does not dock in the sidebar; the corners of the page stay square.
- Some extensions cannot work with WebKit, such as iCloud Passwords: the store marks them, and Sail does not load them.

</details>

## Acknowledgements

Sail stands on [GPUI](https://github.com/zed-industries/zed), the GPU framework made for Zed, and on [gpui-component](https://github.com/longbridge/gpui-component), both under the Apache 2.0 licence. It also uses [Brave's adblock engine](https://github.com/brave/adblock-rust) (MPL 2.0), [objc2](https://github.com/madsmtm/objc2) for the Mac, [windows-rs](https://github.com/microsoft/windows-rs) and [webview2-com](https://github.com/wravery/webview2-rs) for Windows, and [rusqlite](https://github.com/rusqlite/rusqlite) for history. Reader mode is Mozilla's [Readability](https://github.com/mozilla/readability) (Apache 2.0), and Twitch's ads are skipped with the vaft script of [TwitchAdSolutions](https://github.com/pixeltris/TwitchAdSolutions) (MIT); their notices are in [`crates/web/src/third_party`](crates/web/src/third_party). The filter lists are by the [EasyList](https://easylist.to) authors.

The ideas of the sidebar come from Arc, Zen and Zephium. Sail is not affiliated with any of them, nor with Apple, Microsoft or Google; Mac, Windows, Edge and Chrome are trademarks of their owners.

## License

Sail's source code is public to be read, not reused: all rights are reserved. The app is free to download from the [releases](https://github.com/Manuel-Mezzanotte/Sail/releases), with the install commands or by hand, and to use, for personal use and for work, but not to share elsewhere, sell or modify; the code may not be copied, built, changed, redistributed or used in other software. The terms are in [`LICENSE`](LICENSE) (in Italian in [`docs/LICENZA.it.md`](docs/LICENZA.it.md)).

The parts written by others keep their own licences: Readability and the vaft script in [`crates/web/src/third_party`](crates/web/src/third_party), and the libraries built into the app, listed in `Cargo.lock`.

<br>

<div align="center">
  <img src="assets/brand/sail-icon.svg" alt="Sail's icon" width="96">
  <br>
  <sub>Written in Rust, drawn with GPUI.</sub>
</div>
