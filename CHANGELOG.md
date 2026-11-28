# Changelog

All notable changes to Clepsidra. Each version's section becomes its GitHub release notes.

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
