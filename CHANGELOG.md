# Changelog

All notable changes to Clepsidra. Each version's section becomes its GitHub release notes.

## v1.0.3

**Hydrogen** · fixes.

- **No more crawling at the end of web downloads.** When a download sent from the browser got close to 100%, the last pieces could be stuck on one or two slow connections and trickle in at a few KB/s. Now idle connections split the remaining work between them, and a connection that's far slower than the rest is dropped and reopened. In a test with throttled connections, the same 40 MB file went from 2 min 8 s to 8 s.
- **The window no longer shrinks or leaves an empty area** after selecting a download from the browser (it happened most when maximizing or restoring). The details panel was limiting how wide the whole window could get.
- **The list adapts to narrow windows**: Upload, Activity, Seeds and Ratio hide when there's no room, so names stay readable instead of turning into "…".
- Web downloads now show proper details: size, speed, connections, site, where it came from, a speed graph.

### 🇧🇷 Em português

- **Downloads do navegador não ficam mais lentos no final**: as conexões livres dividem o que falta e conexões muito lentas são trocadas. No teste, de 2 min 8 s para 8 s.
- **A janela não encolhe mais** nem deixa área vazia ao selecionar um download do navegador e maximizar/restaurar.
- A lista se adapta a janelas estreitas, e os downloads web mostram detalhes completos.

## v1.0.2

**Hydrogen** · more places to search.

- **Torrentio and Knaben are built in.** Torrentio (the community Stremio addon) finds films and shows by title through Stremio's catalog; Knaben searches many public trackers at once. Both can be turned off in **Sources**.
- **Add any Stremio addon** in **Sources**: your personal Debrid Media Manager addon, Comet, MediaFusion… Only torrent results are used.
- **Torbox Search removed.** Torbox retired its separate Search API (`search-api.torbox.app` no longer exists), which caused the *“Torbox Search didn't answer”* error. ⚡ Instant still works through your Torbox key.
- Sources now show the full error under their name when one fails.
- Bitsearch, 1337x, Nyaa and hundreds more: add them through Jackett or Prowlarr (Torznab).

### 🇧🇷 Em português

- **Torrentio e Knaben incluídos**, e dá para adicionar qualquer addon do Stremio (como o seu do Debrid Media Manager) em **Fontes**.
- **Busca do Torbox removida**: o Torbox desativou essa API, o que causava o erro *“Torbox Search didn't answer”*. O ⚡ Instantâneo continua funcionando.
- As fontes agora mostram o erro completo quando falham.

## v1.0.1

**Hydrogen** · privacy hardening.

- **The browser extension has to be approved once.** The first time a browser connects, Clepsidra shows a small notification: **Allow** or **Don't allow**. Until then it answers nothing, so no other extension (or web page) can send downloads to Clepsidra or see what you downloaded. **Settings → Afluente → Disconnect all browsers** takes it back.
- **No keys in error messages or logs.** Network errors no longer include the address they failed on, so a Torbox key carried in a download link can never show up on screen, in a screenshot or in the log.
- Update the extension too: the new one is inside the app (**Settings → Afluente → Reinstall**) and attached below.

### 🇧🇷 Em português

- **A extensão precisa ser aprovada uma vez**: na primeira conexão, o Clepsidra mostra uma notificação com **Permitir** / **Não permitir**. Até lá ele não responde nada.
- **Nenhuma chave em mensagens de erro ou logs.**
- Atualize a extensão também (**Configurações → Afluente → Reinstalar**).

## v1.0.0

**Hydrogen** · the first big one. Clepsidra now searches, and takes care of every download, not just torrents.

![Nascente search](https://raw.githubusercontent.com/hellcathisonfire/Clepsidra/main/docs/screenshots/search.png)

### 🔎 Nascente · search everything

- **One search box over every source you have.** Press **Ctrl K** anywhere and type naturally: *“nosferatu 1922 1080p legendado”*. Year, quality, season/episode, dubbed and subtitled are understood in English, Portuguese and Spanish.
- **Works → versions.** Copies of the same release from different sites are merged, grouped by work, and the best match goes first.
- **Trust score.** Each version is checked: how many sources list it, how many people share it, whether its size fits the quality it claims, whether its name looks like a program.
- **Look inside.** See the real file list before downloading anything, with fakes flagged (an `.exe` dressed as a film, a video inside a locked `.rar`).
- **⚡ Instant** when Torbox already has it, plus **Torbox Search** as a source when you're connected.
- **Waiting lists.** Save a search; Clepsidra re-runs it every few hours and tells you, or downloads the best, or only if it's ⚡ Instant.
- **Sources.** Internet Archive built in; add your own **Jackett** or **Prowlarr** (Torznab). No torrent sites ship with the app, and nothing goes through a Clepsidra server.

### 🌊 Afluente · browser, videos, copied links

- **Browser extension** for Helium, Chrome, Edge, Brave, Vivaldi, Opera and Firefox. Downloads go to Clepsidra over 16 connections; `.torrent` links open straight in the add dialog. Hold **Alt** to keep one in the browser, exclude sites, and if Clepsidra is closed the browser just downloads as usual. Add it from **Settings → Afluente**, or use the zips below.
- **Videos and audio** from YouTube, X, Reddit and 1,000+ sites, with format, quality, audio-only and subtitles. Built-in engine (yt-dlp, fetched on first use); your own cobalt server optional.
- **Copied links** are set up in **Ready to start** and **never start on their own**. Only links are looked at; other text is ignored and never stored.
- **Notifications** in the corner for what's found, taken over, finished or failed. They fade after 8 seconds and wait while your mouse is on them.

### ✨ Fluid everywhere

- Dialogs, the search palette and the Look inside drawer glide in with soft spring curves; views fade between each other; toggles and tabs slide; progress bars ease; buttons give under the click.
- **Settings in tabs**: General · Torbox · Afluente · Nascente · About.
- Title bar: **Paste link** (Ctrl V) takes any link, not just magnets; **Search everywhere** (Ctrl K) opens Nascente. The list filter moved to the toolbar.
- Everything new is translated to Português and Español.

### 🇧🇷 Em português

- **Nascente**: busque em todas as suas fontes de uma vez (**Ctrl K**), com obras e versões, nota de confiança, **Ver por dentro** sem baixar, ⚡ Instantâneo pelo Torbox e **listas de espera**. Internet Archive incluído; adicione seu Jackett ou Prowlarr.
- **Afluente**: extensão para Helium, Chrome, Edge, Brave, Vivaldi, Opera e Firefox; vídeos e áudio do YouTube, X, Reddit e mais de 1.000 sites; links copiados esperam em **Prontos para iniciar** e nunca começam sozinhos; notificações no canto da tela.
- Animações suaves em todo o app e Configurações em abas.

### Download

**`Clepsidra.exe`** below: one file, no installer. Updating? Close Clepsidra (tray → Quit) and replace the `.exe`; torrents and settings stay. The browser extension is inside the app (**Settings → Afluente → Add extension**) and also attached as `clepsidra-extension-chromium.zip` / `clepsidra-extension-firefox.zip`.

## v0.2.0

![Clepsidra in Portuguese](https://raw.githubusercontent.com/hellcathisonfire/Clepsidra/main/docs/screenshots/pt/main-dark.png)

### 🌎 Clepsidra now speaks your language

- **English, Português (Brasil) and Español.** Pick one in **Settings → Appearance → Language** and the whole interface switches instantly: no restart, nothing to reload.
- **Follows Windows by default.** On first launch Clepsidra uses your Windows display language when it's one of the three.
- **Everything is translated**: menus, statuses, notices, the add dialog, the Torbox prompt, the tray menu, even dates (*28 nov 2026*).
- **Speed limits understand you**: type *Unlimited*, *Ilimitado* or *Sin límite*.
- **Easy to add a language.** All text lives in one file, [`translations/strings.json`](https://github.com/hellcathisonfire/Clepsidra/blob/main/translations/strings.json). Run `python tools/gen_i18n.py` and it's in the app.

### ✨ Polish

- The search box in the title bar no longer overlaps longer button labels.
- The repository now has a full **[Portuguese README](https://github.com/hellcathisonfire/Clepsidra/blob/main/README.pt-BR.md)**, with Portuguese screenshots and a language switcher on both pages.

### 🇧🇷 Em português

- **Inglês, Português (Brasil) e Espanhol.** Escolha em **Configurações → Aparência → Idioma** e a interface inteira muda na hora, sem reiniciar.
- **Segue o idioma do Windows** na primeira vez que você abre.
- **Tudo traduzido**: menus, status, avisos, a janela de adicionar, o aviso do Torbox, o menu da bandeja e até as datas.
- Os limites de velocidade aceitam *Ilimitado*.
- O repositório ganhou um **[README em português](https://github.com/hellcathisonfire/Clepsidra/blob/main/README.pt-BR.md)**.

### Download

**`Clepsidra.exe`** below: one file, no installer. Already using v0.1.0? Close it (tray → Quit) and replace the `.exe`. Your torrents and settings stay.

## v0.1.0

The first release of **Clepsidra**: a fast, quiet BitTorrent client for Windows, with Torbox built in.

- Pure Rust: librqbit engine + Slint native UI, no webview, about 40 MB of RAM
- Add dialog with a file tree; select and rename anything; Torbox Yes/No with a live cache check
- Torbox: cached → HTTP with 16 parallel connections per file; not cached → waits, then a 10-second "Start now / Later" prompt that starts by itself
- Auto-extract zip / 7z / rar · global, alt-speed and per-torrent limits · seed ratio
- Tray with live speed, close-to-tray, start with Windows, watch folder
- Dark and light themes
