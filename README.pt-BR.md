<p align="right">
  <a href="README.md">English</a> · <b>Português (Brasil)</b>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/banner-light.pt.png">
    <img alt="Clepsidra — um cliente BitTorrent rápido e silencioso para Windows, com Torbox integrado" src="docs/banner-dark.pt.png">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/hellcathisonfire/Clepsidra/releases/latest"><img alt="Download" src="https://img.shields.io/github/v/release/hellcathisonfire/Clepsidra?style=flat-square&label=download&color=e8e6e1&labelColor=0c0d0f"></a>
  <a href="https://github.com/hellcathisonfire/Clepsidra/actions/workflows/build.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/hellcathisonfire/Clepsidra/build.yml?style=flat-square&label=build&labelColor=0c0d0f"></a>
  <img alt="Plataforma" src="https://img.shields.io/badge/plataforma-Windows%2010%20%2F%2011-e8e6e1?style=flat-square&labelColor=0c0d0f">
  <img alt="Rust" src="https://img.shields.io/badge/feito%20em-Rust-e8e6e1?style=flat-square&labelColor=0c0d0f">
  <a href="LICENSE"><img alt="Licença" src="https://img.shields.io/github/license/hellcathisonfire/Clepsidra?style=flat-square&color=e8e6e1&labelColor=0c0d0f"></a>
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#recursos">Recursos</a> ·
  <a href="#nascente--busque-em-tudo">Nascente</a> ·
  <a href="#afluente--navegador-vídeos-e-links-copiados">Afluente</a> ·
  <a href="#torbox">Torbox</a> ·
  <a href="#capturas-de-tela">Capturas</a> ·
  <a href="#compilar">Compilar</a> ·
  <a href="#perguntas-frequentes">Perguntas</a>
</p>

<br>

<p align="center">
  <img src="docs/screenshots/pt/main-dark.png" alt="Janela principal do Clepsidra, tema escuro" width="100%">
</p>

<br>

> **Clepsidra** é o antigo relógio de água, que media o tempo por um fluxo constante e exato.
> A ideia é essa: dados chegando, medidos com precisão, sem complicação.

**Versão atual: 1.0.0 · “Hydrogen”.**

O Clepsidra é um substituto para o qBittorrent: nativo, escrito em Rust puro, sem nenhum navegador embutido.
Abre na hora, usa cerca de 40 MB de memória e parece um instrumento de precisão, não um painel genérico.
Se você usa o **Torbox**, ele já vem integrado: torrents em cache baixam via HTTP na velocidade máxima da sua
conexão, e os que não estão em cache esperam no Torbox e começam sozinhos assim que ficam prontos.
Desde a 1.0 ele também **busca** (Nascente) e funciona como seu **gerenciador de downloads** para o navegador,
para vídeos e para links que você copia (Afluente).

## Download

**[⬇ Baixe o `Clepsidra.exe` mais recente](https://github.com/hellcathisonfire/Clepsidra/releases/latest)**: um único arquivo, sem instalador.

1. Coloque o `Clepsidra.exe` onde quiser, por exemplo em `C:\Program Files\Clepsidra\`.
2. Abra uma vez. Ele se registra para abrir **links magnet** e arquivos **.torrent**.
3. Opcional: vá em **Configurações → Torbox**, cole sua chave da API e clique em **Conectar**.
4. Opcional: vá em **Configurações → Afluente** e clique em **Adicionar extensão** ao lado do seu navegador (Helium, Chrome, Edge, Brave, Vivaldi, Opera, Firefox).

> Na primeira vez, o SmartScreen do Windows pode avisar que o app não é assinado. Clique em **Mais informações → Executar assim mesmo**.
> Toda versão é compilada a partir deste repositório pelo GitHub Actions, e o log da compilação é público.

## Recursos

<table>
<tr>
<td width="50%" valign="top">

**Torrents**
- Links magnet e arquivos `.torrent`
- TCP + uTP, DHT, troca de peers, descoberta local, UPnP
- Retomada rápida depois de reiniciar, sem verificar tudo de novo
- Semeia até um ratio e depois para

**A janela de adicionar**
- Árvore completa de arquivos com caixas de seleção
- *Selecionar tudo · Nenhum · Só vídeo*
- Renomeie a pasta principal, qualquer arquivo ou pasta (clique duas vezes)
- Escolha onde salvar e veja o espaço livre na hora

</td>
<td width="50%" valign="top">

**Torbox integrado**
- *"Baixar isso com o Torbox?"* com verificação de cache ao vivo
- Em cache → HTTP com **16 conexões paralelas por arquivo**, retomável
- Fora do cache → espera no Torbox e depois mostra um aviso de 10 segundos
- Opcionalmente removido do Torbox quando já está no seu PC

**E mais**
- Extração automática de `.zip` / `.7z` / `.rar` (inclusive em partes)
- Limites globais, **velocidade alternativa** e limite por torrent
- Ícone na bandeja com velocidade ao vivo, fechar para a bandeja, iniciar com o Windows
- Pasta monitorada · temas escuro e claro
- **English, Português e Español**, trocados na hora nas Configurações

</td>
</tr>
<tr>
<td width="50%" valign="top">

**Nascente · busca**
- Uma caixa só para todas as suas fontes, escrita do seu jeito
- Entende *ano, qualidade, temporada, dublado / legendado* em PT, EN e ES
- Cópias juntadas entre sites, agrupadas em obras → versões
- **Nota de confiança** para cada versão e **Ver por dentro** sem baixar nada
- **⚡ Instantâneo** quando o Torbox já tem · **listas de espera**

</td>
<td width="50%" valign="top">

**Afluente · gerenciador de downloads**
- Extensão do navegador: os downloads vão para o Clepsidra em velocidade máxima
- Links `.torrent` abrem direto na janela de adicionar
- Vídeos e áudio do YouTube, X, Reddit e mais de 1.000 sites
- Links copiados esperam em **Prontos para iniciar** e nunca começam sozinhos
- Notificações discretas do que ele encontra, e do que falha

</td>
</tr>
</table>

## Nascente · busque em tudo

Aperte **Ctrl K** em qualquer lugar, ou abra **Buscar**. Escreva do jeito que você falaria,
*“nosferatu 1922 1080p legendado”*, e a Nascente pergunta a todas as fontes ao mesmo tempo, junta as cópias do
mesmo lançamento, agrupa em obras e versões e coloca a melhor opção primeiro.

<p align="center">
  <img src="docs/screenshots/pt/search.png" alt="Resultados da Nascente agrupados em obras e versões" width="100%">
</p>

Cada versão ganha uma **nota de confiança**: quantas fontes a listam, quantas pessoas compartilham, se o tamanho
bate com a qualidade anunciada e se o nome parece um programa. **Ver por dentro** lê a lista real de arquivos
pelos peers (ou pelo `.torrent`) sem baixar nada, e aponta as armadilhas clássicas: um `.exe` disfarçado de
filme, um vídeo dentro de um `.rar` com senha.

<table>
<tr>
<td width="50%"><img src="docs/screenshots/pt/look-inside.png" alt="Ver por dentro de um lançamento suspeito"><p align="center"><sub>Ver por dentro: um falso pego antes de chegar ao seu disco</sub></p></td>
<td width="50%"><img src="docs/screenshots/pt/palette.png" alt="Paleta Ctrl K"><p align="center"><sub>Ctrl K: busque de qualquer lugar, Tab baixa a melhor</sub></p></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/pt/waiting-lists.png" alt="Listas de espera"><p align="center"><sub>Listas de espera: buscas que rodam de novo sozinhas</sub></p></td>
<td width="50%"><img src="docs/screenshots/pt/search-light.png" alt="Busca, tema claro"><p align="center"><sub>Tema claro</sub></p></td>
</tr>
</table>

**Onde ela busca.** Já vêm incluídos, e cada um pode ser desligado em **Fontes**:

- [Internet Archive](https://archive.org): filmes, músicas e softwares em domínio público ou de licença livre.
- [Torrentio](https://torrentio.strem.fun), o addon comunitário do Stremio: filmes e séries, achados pelo título no catálogo do próprio Stremio.
- [Knaben](https://knaben.org): uma busca só em vários trackers públicos.

Dá para adicionar mais: endereços do **Jackett** ou **Prowlarr** (Torznab) para qualquer site que eles suportam
(Bitsearch, 1337x, Nyaa…) e o endereço de qualquer **addon do Stremio**, como o seu addon pessoal do
[Debrid Media Manager](https://debridmediamanager.com), Comet ou MediaFusion. Com o Torbox conectado, os resultados
que ele já tem aparecem como ⚡ Instantâneo. As buscas rodam só do seu PC: não existe servidor do Clepsidra.

## Afluente · navegador, vídeos e links copiados

**A extensão do navegador** entrega seus downloads ao Clepsidra, que baixa por 16 conexões em vez de uma.
Links `.torrent` abrem direto na janela de adicionar. Segure **Alt** ao clicar para deixar um download no navegador,
exclua os sites que você não quer que ele toque e, se o Clepsidra não estiver aberto, nada muda: o navegador baixa normalmente.

<p align="center">
  <img src="docs/screenshots/pt/extension.png" alt="A extensão do Clepsidra: conectada, e quando o Clepsidra não está aberto" width="720">
</p>

**Links copiados.** Copie um link do YouTube, X ou Reddit, ou um link direto para um arquivo, e ele fica pronto em
**Prontos para iniciar** com os formatos encontrados: vídeo até 4K, só áudio, legendas. *Nada começa até você
apertar Iniciar.* O Clepsidra só olha links; qualquer outro texto copiado é ignorado e nunca é guardado.

<p align="center">
  <img src="docs/screenshots/pt/ready-to-start.png" alt="Prontos para iniciar: links copiados esperando por você" width="100%">
</p>

<table>
<tr>
<td width="38%" valign="top"><img src="docs/screenshots/pt/toasts.png" alt="Notificações"><p align="center"><sub>Notificações: encontrado, assumido, falhou</sub></p></td>
<td width="62%" valign="top"><img src="docs/screenshots/pt/settings-afluente.png" alt="Configurações do Afluente"><p align="center"><sub>Configurações → Afluente</sub></p></td>
</tr>
</table>

Os vídeos usam o motor embutido, o [yt-dlp](https://github.com/yt-dlp/yt-dlp), baixado na primeira vez que você
precisar (o FFmpeg também, quando um vídeo precisa ser juntado). Se você hospeda seu próprio servidor
[cobalt](https://github.com/imputnet/cobalt), o Clepsidra pode usá-lo primeiro; os servidores públicos do
cobalt.tools são só para o próprio site.

## Torbox

```mermaid
flowchart LR
    A([Magnet / .torrent]) --> B{Baixar com<br/>o Torbox?}
    B -- Não --> P[Download<br/>peer-to-peer]
    B -- Sim --> C{Está no cache<br/>do Torbox?}
    C -- Sim --> H[Download HTTP<br/>16 conexões por arquivo]
    C -- Não --> W[Aguardando o Torbox]
    W -- terminou --> R[/Aviso: Começar agora · Depois<br/>começa sozinho em 10 s/]
    R --> H
    H --> X[Extrai arquivos<br/>se marcado]
    X --> D([Pronto · removido do Torbox])
```

No instante em que o Torbox termina, aparece um pequeno aviso no canto da tela, sempre por cima das outras janelas:

<p align="center">
  <img src="docs/screenshots/pt/torbox-prompt.png" alt="Aviso do Torbox com contagem regressiva" width="440">
</p>

Escolha **Começar agora**, escolha **Depois** (e inicie pela lista ou pela bandeja quando quiser), ou não faça nada:
depois de 10 segundos ele começa sozinho. A duração da contagem fica nas Configurações.
Sua chave da API fica guardada no **Gerenciador de Credenciais do Windows**, nunca num arquivo.

## Capturas de tela

<table>
<tr>
<td width="50%"><img src="docs/screenshots/pt/add-dialog.png" alt="Janela de adicionar torrent"><p align="center"><sub>Adicionar: escolha os arquivos, renomeie o que quiser, decida sobre o Torbox</sub></p></td>
<td width="50%"><img src="docs/screenshots/pt/main-light.png" alt="Janela principal, tema claro"><p align="center"><sub>Tema claro</sub></p></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/pt/settings.png" alt="Configurações"><p align="center"><sub>Configurações: Geral · Torbox · Afluente · Nascente · Sobre</sub></p></td>
<td width="50%"><img src="docs/screenshots/pt/credits.png" alt="Créditos"><p align="center"><sub>Créditos</sub></p></td>
</tr>
</table>

<sub>As capturas usam os dados de demonstração embutidos (`CLEPSIDRA_DEMO=1`).</sub>

## Por que é rápido

- **Sem webview, sem Electron, sem Tauri.** A interface é feita em [Slint](https://slint.dev), desenhada direto na GPU.
- **Motor em Rust puro.** O [librqbit](https://github.com/ikatson/rqbit) é assíncrono, multithread e seguro em memória.
- **Torbox via HTTP.** Arquivos em cache são divididos em partes baixadas por várias conexões ao mesmo tempo,
  o que normalmente supera qualquer swarm. Downloads interrompidos continuam exatamente de onde pararam.
- **Padrões ajustados.** TCP + uTP, 200 peers por torrent, UPnP ligado, retomada rápida ligada.

A velocidade peer-to-peer ainda depende do swarm e da sua conexão. Nenhum cliente muda isso,
mas o Clepsidra não atrapalha.

## Compilar

Você precisa do [Rust](https://rustup.rs) e do **Visual Studio Build Tools** com *Desenvolvimento para desktop com C++*.

```powershell
git clone https://github.com/hellcathisonfire/Clepsidra
cd Clepsidra
cargo build --release
# → target\release\clepsidra.exe
```

Ou dê dois cliques no **`build.bat`**: ele confere se o Rust está instalado e coloca o `Clepsidra.exe` em `dist\`.

Todo push na `main` é compilado pelo [GitHub Actions](.github/workflows/build.yml). Para lançar uma versão, aumente o `version` no `Cargo.toml` e adicione uma seção no [`CHANGELOG.md`](CHANGELOG.md): a compilação publica a release, as notas e o `.exe` sozinha.

### Traduções

O app segue o idioma do seu Windows (inglês, português ou espanhol) e pode ser trocado em
**Configurações → Aparência → Idioma**. Todos os textos ficam num só arquivo,
[`translations/strings.json`](translations/strings.json): adicione ou corrija uma tradução lá e rode
`python tools/gen_i18n.py`. Quer outro idioma? Abra uma issue ou um pull request.

<details>
<summary><b>Estrutura do projeto</b></summary>

```
src/
  main.rs            inicialização, instância única, runtime
  manager.rs         controla o motor, os jobs do Torbox e o estado; tudo que a interface chama
  engine.rs          camada sobre a sessão do librqbit
  torbox.rs          cliente da API do Torbox
  httpdl.rs          downloader HTTP segmentado e retomável
  extract.rs         extração de zip / 7z / rar
  nascente/          busca: leitura da consulta, fontes (IA, Torznab, Torbox), confiança, listas de espera
  afluente/          ponte com o navegador, links copiados, yt-dlp / cobalt, downloads web
  ui.rs · ui_more.rs ligação entre Slint e o manager
  platform.rs        registro do Windows: links magnet, .torrent, iniciar com o Windows
  config.rs          configurações (TOML)   ·   secrets.rs   chave da API no Gerenciador de Credenciais
  i18n.rs            idioma da interface (EN / PT / ES)
translations/        strings.json → arquivos .po do Slint + tabela em Rust (tools/gen_i18n.py)
ui/
  app.slint          janela, aviso do Torbox, bandeja
  main_view.slint    barra de título, menu lateral, tabela, detalhes, barra de status
  add.slint          janela de adicionar   ·   settings.slint   ·   overlays.slint
  nascente.slint     busca, Ver por dentro, Ctrl K, listas de espera, fontes
  afluente.slint     Prontos para iniciar, notificações
  theme.slint        cores, fontes, ícones
  fonts/             Geist, Geist Mono, Cormorant Garamond (OFL)
extension/           a extensão do navegador (manifestos Chromium + Firefox), embutida no app
```

</details>

## Perguntas frequentes

<details>
<summary><b>Onde ficam as configurações e os logs?</b></summary>

| O quê | Onde |
| --- | --- |
| Configurações | `%APPDATA%\Hellcath\Clepsidra\config\settings.toml` |
| Chave da API do Torbox | Gerenciador de Credenciais do Windows → `Clepsidra` |
| Dados de retomada | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\session\` |
| Jobs do Torbox | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\state.json` |
| Fontes, listas de espera | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\nascente.json` |
| Downloads do Afluente | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\afluente.json` |
| yt-dlp, FFmpeg | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\tools\` |
| Log | `%LOCALAPPDATA%\Hellcath\Clepsidra\data\logs\clepsidra.log` |

Defina `CLEPSIDRA_LOG=debug` para um log mais detalhado.
</details>

<details>
<summary><b>Como adiciono a extensão do navegador?</b></summary>

**Configurações → Afluente → Adicionar extensão** ao lado do seu navegador. O Clepsidra salva a extensão numa pasta e
abre a página de extensões do navegador (`helium://extensions`, `chrome://extensions`…). Ligue o **Modo do
desenvolvedor**, clique em **Carregar sem compactação** e escolha essa pasta. As mesmas pastas vão anexadas a cada
release como `clepsidra-extension-chromium.zip` e `clepsidra-extension-firefox.zip`. A extensão só conversa com
`127.0.0.1`. Na primeira vez, o Clepsidra pergunta (numa notificação pequena) se você quer **Permitir** aquele
navegador; até você permitir, ele não responde nada. Páginas da web e outras extensões não conseguem falar com ele.
**Desconectar todos os navegadores**, na mesma página, desfaz isso.
</details>

<details>
<summary><b>O que continua privado?</b></summary>

- Sua **chave da API do Torbox** e a **chave do cobalt** ficam no Gerenciador de Credenciais do Windows, nunca em arquivo, log ou no repositório.
- Mensagens de erro de rede e logs nunca incluem endereços, então uma chave que viaja num link não aparece num print ou num relatório de bug.
- Os **cookies** que a extensão manda para um download ficam só na memória, para aquele download, e nunca são gravados em disco.
- **Texto copiado** que não é link é ignorado e nunca guardado; links são comparados por impressão digital, não armazenados.
- As buscas vão direto do seu PC para as fontes que você escolheu. Não existe servidor do Clepsidra, conta nem telemetria.
</details>

<details>
<summary><b>A Nascente vem com sites de torrent?</b></summary>

De fábrica ela busca no Internet Archive, no Torrentio e no Knaben; qualquer um pode ser desligado em **Fontes**.
A API de busca separada do Torbox foi desativada pelo próprio Torbox em 2026, então não é mais uma fonte; o
⚡ Instantâneo continua funcionando pela sua chave do Torbox. O que você busca e baixa é por sua conta.
</details>

<details>
<summary><b>Como migrar do qBittorrent?</b></summary>

Adicione o mesmo `.torrent` ou magnet no Clepsidra e aponte **Salvar em** para a pasta que o qBittorrent usava.
O Clepsidra confere os arquivos existentes e continua (ou semeia) a partir deles, sem baixar de novo.
</details>

<details>
<summary><b>Por que renomear um arquivo faz parar de semear?</b></summary>

Os nomes escolhidos na janela de adicionar são aplicados quando o download termina, porque renomear antes quebraria o download.
Depois disso os arquivos não batem mais com o torrent, então aquele torrent para de semear.
Downloads do Torbox já são salvos com os nomes novos.
</details>

<details>
<summary><b>Tem download sequencial?</b></summary>

Ainda não: o motor não oferece isso. O limite de velocidade por torrent funciona, mas mudar o limite reinicia
aquele torrent por um instante (os pedaços já verificados são mantidos).
</details>

<details>
<summary><b>E Linux?</b></summary>

Já compila e roda no Linux (é onde ele é desenvolvido e testado). O foco por enquanto é o Windows;
um pacote para Linux pode vir depois.
</details>

## Créditos

Criado e desenvolvido por **[Hellcath](https://github.com/hellcathisonfire)**.

Feito sobre os ombros do
[librqbit](https://github.com/ikatson/rqbit) (Apache-2.0), do
[Slint](https://slint.dev) (licença royalty-free, com crédito dentro do app) e do
[yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense, baixado no primeiro uso).
Fontes: [Geist e Geist Mono](https://vercel.com/font) e
[Cormorant Garamond](https://github.com/CatharsisFonts/Cormorant), sob a SIL Open Font License.
Sem vínculo com o Torbox, o cobalt ou o Helium.

## Licença

[MIT](LICENSE) © Hellcath
