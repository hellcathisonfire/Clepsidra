<p align="right">
  <b>English</b> · <a href="README.pt-BR.md">Português (Brasil)</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/banner-light.png">
    <img alt="Clepsidra — a fast, quiet BitTorrent client for Windows, with Torbox built in" src="docs/banner-dark.png">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/hellcathisonfire/Clepsidra/releases/latest"><img alt="Download" src="https://img.shields.io/github/v/release/hellcathisonfire/Clepsidra?style=flat-square&label=download&color=e8e6e1&labelColor=0c0d0f"></a>
  <a href="https://github.com/hellcathisonfire/Clepsidra/actions/workflows/build.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/hellcathisonfire/Clepsidra/build.yml?style=flat-square&label=build&labelColor=0c0d0f"></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-e8e6e1?style=flat-square&labelColor=0c0d0f">
  <img alt="Rust" src="https://img.shields.io/badge/made%20with-Rust-e8e6e1?style=flat-square&labelColor=0c0d0f">
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/github/license/hellcathisonfire/Clepsidra?style=flat-square&color=e8e6e1&labelColor=0c0d0f"></a>
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#features">Features</a> ·
  <a href="#nascente--search-everything">Nascente</a> ·
  <a href="#afluente--browser-videos-copied-links">Afluente</a> ·
  <a href="#torbox">Torbox</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="#faq">FAQ</a>
</p>

<br>

<p align="center">
  <img src="docs/screenshots/main-dark.png" alt="Clepsidra main window, dark theme" width="100%">
</p>

<br>

> *Clepsidra* is Portuguese for **clepsydra**, the ancient water clock that measured time
> by a steady, exact flow. That's the idea: data flowing in, measured precisely, without fuss.

**Current version: 1.0.0 · “Hydrogen”.**

Clepsidra is a replacement for qBittorrent: native, written in pure Rust, with no browser engine inside.
It starts instantly, sits at around 40 MB of memory, and looks like an instrument, not a dashboard.
If you use **Torbox**, it's built straight in: cached torrents download over HTTP at full line speed,
and uncached ones wait on Torbox and start themselves the moment they're ready.
Since 1.0 it also **searches** (Nascente) and works as your **download manager** for the browser,
for videos and for links you copy (Afluente).

## Download

**[⬇ Get the latest `Clepsidra.exe`](https://github.com/hellcathisonfire/Clepsidra/releases/latest)**: one file, no installer.

1. Put `Clepsidra.exe` wherever you like, e.g. `C:\Program Files\Clepsidra\`.
2. Run it once. It registers itself as the handler for **magnet links** and **.torrent** files.
3. Optional: open **Settings → Torbox**, paste your API key, click **Connect**.
4. Optional: open **Settings → Afluente** and click **Add extension** next to your browser (Helium, Chrome, Edge, Brave, Vivaldi, Opera, Firefox).

> Windows SmartScreen may warn about an unsigned app the first time. Click **More info → Run anyway**.
> Every release is built from this repository by GitHub Actions; you can check the build log yourself.

## Features

<table>
<tr>
<td width="50%" valign="top">

**Torrents**
- Magnet links and `.torrent` files
- TCP + uTP, DHT, peer exchange, local discovery, UPnP
- Fast resume after restarts, no re-checking
- Seed until a ratio, then stop

**The add dialog**
- Full file tree with checkboxes
- *Select all · None · Only video*
- Rename the top folder, any file, any folder (double-click)
- Pick where it's saved, see free space as you go

</td>
<td width="50%" valign="top">

**Torbox, built in**
- *"Download this with Torbox?"* with a live cache check
- Cached → HTTP, **16 parallel connections per file**, resumable
- Not cached → waits on Torbox, then a 10-second prompt
- Optionally removed from Torbox once it's on your PC

**Everything else**
- Auto-extract `.zip` / `.7z` / `.rar` (multi-part too)
- Global limits, **alt-speed** toggle, per-torrent limits
- Tray icon with live speed, close-to-tray, start with Windows
- Watch folder · dark and light themes
- **English, Português and Español**, switched instantly in Settings

</td>
</tr>
<tr>
<td width="50%" valign="top">

**Nascente · search**
- One box over every source you have, typed naturally
- Understands *year, quality, season, dubbed / subtitled* in EN, PT and ES
- Copies merged across sites, grouped into works → versions
- A **trust score** for each version, and **Look inside** without downloading
- **⚡ Instant** when Torbox already has it · **waiting lists**

</td>
<td width="50%" valign="top">

**Afluente · download manager**
- Browser extension: downloads go to Clepsidra at full speed
- `.torrent` links open straight in the add dialog
- Videos and audio from YouTube, X, Reddit and 1,000+ sites
- Copied links wait in **Ready to start**, never start on their own
- Small, calm notifications for what it finds, and what fails

</td>
</tr>
</table>

## Nascente · search everything

Press **Ctrl K** anywhere, or open **Search**. Type the way you'd say it,
*“nosferatu 1922 1080p legendado”*, and Nascente asks every source at once, merges the copies of the
same release, groups them into works and versions, and puts the best match first.

<p align="center">
  <img src="docs/screenshots/search.png" alt="Nascente search results grouped into works and versions" width="100%">
</p>

Every version gets a **trust score** from how many sources list it, how many people share it, whether its size
fits the quality it claims and whether its name looks like a program. **Look inside** reads the real file list
from peers (or the `.torrent`) without downloading anything, and flags the classic traps: an `.exe` dressed as
a film, a video packed inside a password-protected `.rar`.

<table>
<tr>
<td width="50%"><img src="docs/screenshots/look-inside.png" alt="Look inside a suspicious release"><p align="center"><sub>Look inside: a fake caught before it reached your disk</sub></p></td>
<td width="50%"><img src="docs/screenshots/palette.png" alt="Ctrl K palette"><p align="center"><sub>Ctrl K: search from anywhere, Tab downloads the best</sub></p></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/waiting-lists.png" alt="Waiting lists"><p align="center"><sub>Waiting lists: searches that run again by themselves</sub></p></td>
<td width="50%"><img src="docs/screenshots/search-light.png" alt="Search, light theme"><p align="center"><sub>Light theme</sub></p></td>
</tr>
</table>

**Where it searches.** Built in, each can be turned off in **Sources**:

- [Internet Archive](https://archive.org): public-domain and freely licensed films, music and software.
- [Torrentio](https://torrentio.strem.fun), the community Stremio addon: films and shows, found by title through Stremio's own catalog.
- [Knaben](https://knaben.org): one search across many public trackers.

You can add more: **Jackett** or **Prowlarr** (Torznab) addresses for any site they support (Bitsearch, 1337x, Nyaa…),
and any **Stremio addon** address, such as your personal [Debrid Media Manager](https://debridmediamanager.com) addon,
Comet or MediaFusion. With Torbox connected, results it already has are marked ⚡ Instant. Searches run from
your PC only: there's no Clepsidra server.

## Afluente · browser, videos, copied links

**The browser extension** hands your downloads to Clepsidra, which pulls them over 16 connections instead of one.
`.torrent` links open straight in the add dialog. Hold **Alt** while clicking to keep one download in the browser,
exclude sites you don't want touched, and if Clepsidra isn't running, nothing changes: the browser downloads as usual.

<p align="center">
  <img src="docs/screenshots/extension.png" alt="The Clepsidra browser extension: connected, and when Clepsidra isn't open" width="720">
</p>

**Copied links.** Copy a YouTube, X or Reddit link, or a direct link to a file, and it's set up in
**Ready to start** with the formats it found: video up to 4K, audio only, subtitles. *Nothing starts until you
press Start.* Clepsidra only looks at links; any other text you copy is ignored and never stored.

<p align="center">
  <img src="docs/screenshots/ready-to-start.png" alt="Ready to start: copied links waiting for you" width="100%">
</p>

<table>
<tr>
<td width="38%" valign="top"><img src="docs/screenshots/toasts.png" alt="Notifications"><p align="center"><sub>Notifications: found, taken over, failed</sub></p></td>
<td width="62%" valign="top"><img src="docs/screenshots/settings-afluente.png" alt="Afluente settings"><p align="center"><sub>Settings → Afluente</sub></p></td>
</tr>
</table>

Videos use the built-in engine, [yt-dlp](https://github.com/yt-dlp/yt-dlp), fetched the first time you need it
(FFmpeg too, when a video needs merging). If you host your own [cobalt](https://github.com/imputnet/cobalt)
server, Clepsidra can use it first; cobalt.tools' public servers are only for its own site.

## Torbox

```mermaid
flowchart LR
    A([Magnet / .torrent]) --> B{Download this<br/>with Torbox?}
    B -- No --> P[Peer-to-peer<br/>download]
    B -- Yes --> C{Cached on<br/>Torbox?}
    C -- Yes --> H[HTTP download<br/>16 streams per file]
    C -- No --> W[Waiting on Torbox]
    W -- finished --> R[/Prompt: Start now · Later<br/>auto-starts after 10 s/]
    R --> H
    H --> X[Extract archives<br/>if ticked]
    X --> D([Done · removed from Torbox])
```

The moment Torbox finishes caching, a small always-on-top prompt appears in the corner:

<p align="center">
  <img src="docs/screenshots/torbox-prompt.png" alt="Torbox ready prompt with countdown" width="440">
</p>

Choose **Start now**, choose **Later** (start it from the list or tray whenever), or do nothing:
after 10 seconds it starts by itself. The countdown length is in Settings.
Your API key is stored in **Windows Credential Manager**, never in a file.

## Screenshots

<table>
<tr>
<td width="50%"><img src="docs/screenshots/add-dialog.png" alt="Add torrent dialog"><p align="center"><sub>Add dialog: pick files, rename anything, choose Torbox</sub></p></td>
<td width="50%"><img src="docs/screenshots/main-light.png" alt="Main window, light theme"><p align="center"><sub>Light theme</sub></p></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/settings.png" alt="Settings"><p align="center"><sub>Settings: General · Torbox · Afluente · Nascente · About</sub></p></td>
<td width="50%"><img src="docs/screenshots/credits.png" alt="Credits"><p align="center"><sub>Credits</sub></p></td>
</tr>
</table>

<sub>Screenshots use the built-in preview data (`CLEPSIDRA_DEMO=1`).</sub>

## Why it's fast

- **No webview, no Electron, no Tauri.** The UI is [Slint](https://slint.dev), rendered natively on the GPU.
- **Pure Rust engine.** [librqbit](https://github.com/ikatson/rqbit) is async, multi-threaded and memory-safe.
- **Torbox over HTTP.** Cached files are split into chunks pulled over many connections at once,
  which usually beats any single swarm. Interrupted downloads resume exactly where they stopped.
- **Tuned defaults.** TCP + uTP, 200 peers per torrent, UPnP on, fast resume on.

Raw peer-to-peer speed still depends on the swarm and your connection. No client changes that,
but Clepsidra gets out of the way.

## Build from source

You need [Rust](https://rustup.rs) and **Visual Studio Build Tools** with *Desktop development with C++*.

```powershell
git clone https://github.com/hellcathisonfire/Clepsidra
cd Clepsidra
cargo build --release
# → target\release\clepsidra.exe
```

Or just double-click **`build.bat`**: it checks for Rust and drops `Clepsidra.exe` into `dist\`.

Every push to `main` is built by [GitHub Actions](.github/workflows/build.yml). To release, bump `version` in `Cargo.toml` and add a section to [`CHANGELOG.md`](CHANGELOG.md): the build publishes the release, notes and `.exe` by itself.

### Translations

The app follows your Windows language (English, Portuguese or Spanish) and can be switched in
**Settings → Appearance → Language**. All strings live in one file,
[`translations/strings.json`](translations/strings.json): add or fix a translation there and run
`python tools/gen_i18n.py`. Want another language? Open an issue or a pull request.

<details>
<summary><b>Project layout</b></summary>

```
src/
  main.rs            startup, single instance, runtime
  manager.rs         owns the engine, Torbox jobs, state; everything the UI calls
  engine.rs          librqbit session wrapper
  torbox.rs          Torbox API client
  httpdl.rs          segmented, resumable HTTP downloader
  extract.rs         zip / 7z / rar extraction
  nascente/          search: query parser, sources (IA, Torznab, Torbox), trust, waiting lists
  afluente/          browser bridge, copied links, yt-dlp / cobalt, web downloads
  ui.rs · ui_more.rs Slint ↔ manager glue
  platform.rs        Windows registry: magnet & .torrent handlers, autostart
  config.rs          settings (TOML)   ·   secrets.rs   API key in Credential Manager
  i18n.rs            interface language (EN / PT / ES)
translations/        strings.json → .po files for Slint + Rust table (tools/gen_i18n.py)
ui/
  app.slint          window, Torbox prompt, tray
  main_view.slint    title bar, sidebar, table, details, status bar
  add.slint          add dialog   ·   settings.slint   ·   overlays.slint
  nascente.slint     search, Look inside, Ctrl K, waiting lists, sources
  afluente.slint     Ready to start, notifications
  theme.slint        colours, fonts, icons
  fonts/             Geist, Geist Mono, Cormorant Garamond (OFL)
extension/           the browser extension (Chromium + Firefox manifests), bundled in the app
```

</details>

## FAQ

<details>
<summary><b>Where are my settings and logs?</b></summary>

| What | Where |
| --- | --- |
| Settings | `%APPDATA%\Hellcath\Clepsidra\config\settings.toml` |
| Torbox API key | Windows Credential Manager → `Clepsidra` |
| Resume data | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\session\` |
| Torbox jobs | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\state.json` |
| Sources, waiting lists | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\nascente.json` |
| Afluente downloads | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\afluente.json` |
| yt-dlp, FFmpeg | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\tools\` |
| Log | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\logs\clepsidra.log` |

Set `CLEPSIDRA_LOG=debug` for a more detailed log.
</details>

<details>
<summary><b>How do I add the browser extension?</b></summary>

**Settings → Afluente → Add extension** next to your browser. Clepsidra saves the extension to a folder and opens
the browser's extensions page (`helium://extensions`, `chrome://extensions`…). Turn on **Developer mode**, click
**Load unpacked** and pick that folder. The same folders are attached to each release as
`clepsidra-extension-chromium.zip` and `clepsidra-extension-firefox.zip`. The extension only ever talks to
`127.0.0.1`. The first time, Clepsidra asks you (a small notification) to **Allow** that browser; until you do,
it answers nothing. Web pages and other extensions can't talk to it. **Disconnect all browsers** in the same
settings page takes that back.
</details>

<details>
<summary><b>What stays private?</b></summary>

- Your **Torbox API key** and **cobalt key** live in Windows Credential Manager, never in a file, a log or the repository.
- Network error messages and logs never include addresses, so a key that travels in a link can't end up in a screenshot or a bug report.
- **Cookies** the extension sends for a download are kept in memory only, for that download, and never written to disk.
- **Copied text** that isn't a link is ignored and never kept; links are compared by fingerprint, not stored.
- Searches go straight from your PC to the sources you chose. There's no Clepsidra server, no account, no telemetry.
</details>

<details>
<summary><b>Does Nascente come with torrent sites?</b></summary>

Out of the box it searches the Internet Archive, Torrentio and Knaben; any of them can be turned off in
**Sources**. Torbox's separate Search API was retired by Torbox in 2026, so it's no longer a source; ⚡ Instant
still works through your Torbox key. What you search for and download is up to you.
</details>

<details>
<summary><b>How do I move over from qBittorrent?</b></summary>

Add the same `.torrent` or magnet in Clepsidra and set **Save to** to the folder qBittorrent used.
Clepsidra checks the existing files and continues (or seeds) from there without downloading again.
</details>

<details>
<summary><b>Why does renaming a file stop seeding?</b></summary>

Renames from the add dialog are applied when the download finishes, because renaming earlier would break it.
After that the files no longer match the torrent, so that torrent stops seeding.
Torbox downloads are simply saved under the new names.
</details>

<details>
<summary><b>Is there sequential download?</b></summary>

Not yet: the engine doesn't support it. Per-torrent speed limits do work, but changing one briefly
restarts that torrent (already verified pieces are kept).
</details>

<details>
<summary><b>Linux?</b></summary>

It builds and runs on Linux already (that's where it's developed and tested). Windows is the focus for now;
proper Linux packaging may come later.
</details>

## Credits

Designed and made by **[Hellcath](https://github.com/hellcathisonfire)**.

Built on the shoulders of
[librqbit](https://github.com/ikatson/rqbit) (Apache-2.0),
[Slint](https://slint.dev) (royalty-free licence, credited in-app) and
[yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense, downloaded on first use).
Fonts: [Geist & Geist Mono](https://vercel.com/font) and
[Cormorant Garamond](https://github.com/CatharsisFonts/Cormorant), under the SIL Open Font License.
Not affiliated with Torbox, cobalt or Helium.

## License

[MIT](LICENSE) © Hellcath
