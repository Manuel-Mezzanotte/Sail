<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/banner-dark.svg">
  <img src="../assets/readme/banner-light.svg" alt="Sail, un browser personale per macOS e Windows" width="100%">
</picture>

<br>

**Un browser personale per macOS e Windows, scritto in Rust.**<br>
Schede e spazi in una barra laterale, un adblock dentro, le estensioni del Chrome Web Store,<br>
e le pagine disegnate dal motore che il sistema ha già.

**[Installa](#installazione)** · [Versioni](https://github.com/Manuel-Mezzanotte/Sail/releases) · [Com'è fatto](#comè-fatto)

<br>

![macOS 13 o successivo](https://img.shields.io/badge/macOS-13%20o%20successivo-24365f?style=flat-square&logo=apple&logoColor=white)
![Apple Silicon](https://img.shields.io/badge/Apple%20Silicon-arm64-24365f?style=flat-square)
![Windows 10 e 11](https://img.shields.io/badge/Windows-10%20%C2%B7%2011%20x64-4a72c4?style=flat-square&logo=windows&logoColor=white)
![Rust 1.100](https://img.shields.io/badge/Rust-1.100-b83d10?style=flat-square&logo=rust&logoColor=white)
![Disegnato con GPUI](https://img.shields.io/badge/interfaccia-GPUI-2f74f5?style=flat-square)
![WebKit e WebView2](https://img.shields.io/badge/pagine-WebKit%20%C2%B7%20WebView2-7ea6f0?style=flat-square)
![In italiano](https://img.shields.io/badge/lingua-italiano-14a37f?style=flat-square)
![macOS in beta, Windows in alfa](https://img.shields.io/badge/stato-macOS%20beta%20%C2%B7%20Windows%20alfa-e2b340?style=flat-square)

[Installazione](#installazione) ·
[Perché Sail](#perché-sail) ·
[Cosa fa](#cosa-fa) ·
[Mac e Windows](#mac-e-windows) ·
[Scorciatoie](#scorciatoie) ·
[Compilarlo](#compilarlo) ·
[Com'è fatto](#comè-fatto) ·
[Privacy](#privacy) ·
[Cosa manca](#a-che-punto-è)

[English](../README.md) · **Italiano**

</div>

<br>

> [!NOTE]
> **La versione per Mac è in beta, quella per Windows in alfa.** Sail la fa una persona sola, prima di tutto per sé, e l'interfaccia è in italiano. Sul Mac è già a un buon punto; su Windows è nuova, e ci sono ancora diverse cose da sistemare e da ottimizzare.

## Installazione

Un comando scarica l'ultima versione, la installa e la apre. Rilanciare lo stesso comando aggiorna.

### macOS · beta

Da incollare nel **Terminale**:

```bash
curl -fsSL https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install-macos.sh | bash
```

Sail va nella cartella Applicazioni. Serve un Mac con Apple Silicon e macOS 13 o successivo; le estensioni chiedono macOS 15.4.

### Windows · alfa

> [!WARNING]
> **La versione per Windows è un'alfa.** Funziona, ma ci sono ancora diverse cose da sistemare e da ottimizzare: aspettati difetti e parti grezze.

Da incollare in **PowerShell**:

```powershell
irm https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install.ps1 | iex
```

Sail va in `%LOCALAPPDATA%\Programs\Sail`, solo per il tuo utente: niente amministratore. Serve Windows 10 o 11 su x64, con WebView2, che è parte di Windows 11 e arriva con Edge su Windows 10.

Per farne il browser predefinito: in Sail, **Impostazioni › Generale › Rendi predefinito**.

<details>
<summary><b>Cosa fanno i comandi</b></summary>

<br>

I due script sono in questa repo, [`scripts/install-macos.sh`](../scripts/install-macos.sh) e [`scripts/windows/install.ps1`](../scripts/windows/install.ps1), e sono allegati a ogni [versione](https://github.com/Manuel-Mezzanotte/Sail/releases) insieme ai due zip.

- Scaricano lo zip dell'ultima versione, circa 30 MB.
- Se Sail è aperta, prima le chiedono di chiudersi, così salva le schede.
- Sostituiscono l'app e nient'altro: schede, cronologia e impostazioni restano dove sono.
- Su Windows mettono anche Sail nel menu Start e fra i browser di **Impostazioni › App › App predefinite**, e registrano i link `sail://`.
- Poi aprono Sail.

Sail non è notarizzata da Apple né firmata per Windows. Installata col comando si apre subito; uno zip scaricato col browser riceve prima l'avviso del sistema (sul Mac **Impostazioni di Sistema › Privacy e sicurezza › Apri comunque**; su Windows **Ulteriori informazioni › Esegui comunque**).

</details>

## Perché Sail

A ogni browser mancava qualcosa, e ogni modifica fatta a uno spariva col primo aggiornamento. Sail è un browser tutto suo, dove ogni funzione c'è perché è stata voluta, e resta.

<table>
  <tr>
    <td><b>Leggero</b></td>
    <td>L'interfaccia è nativa, non una pagina web. Il processo di Sail sta fra 150 e 260 MB con una finestra aperta, e una scheda ferma da 15 minuti si addormenta e restituisce la sua memoria.</td>
  </tr>
  <tr>
    <td><b>Nativo</b></td>
    <td>Rust, disegnato sulla scheda grafica con <a href="https://github.com/zed-industries/zed">GPUI</a>, il motore grafico fatto per Zed: Metal sul Mac, DirectX su Windows.</td>
  </tr>
  <tr>
    <td><b>Il motore del sistema</b></td>
    <td>Le pagine si aprono in WebKit sul Mac e in WebView2, il motore di Edge, su Windows. Niente Chromium da compilare o da portarsi dietro: tutto il download è di circa 30 MB.</td>
  </tr>
  <tr>
    <td><b>Adblock dentro</b></td>
    <td>EasyList, EasyPrivacy ed EasyList Italia, dentro il browser invece che in un'estensione, più script fatti apposta per le pubblicità di YouTube e di Twitch.</td>
  </tr>
  <tr>
    <td><b>Le idee di Arc e Zen</b></td>
    <td>La barra laterale verticale, spazi con il loro colore e i loro accessi, i preferiti in alto, Peek, due schede affiancate, cartelle, un archivio per le schede lasciate indietro.</td>
  </tr>
  <tr>
    <td><b>Privato</b></td>
    <td>Niente account e niente telemetria. Sail va in rete solo per le pagine che apri e per le poche cose elencate in <a href="#privacy">Privacy</a>.</td>
  </tr>
</table>

## Cosa fa

### La barra laterale

In alto i **preferiti**, uguali in tutti gli spazi; sotto, lo **spazio** corrente con le sue schede. Ogni spazio ha nome, colore, icona e, se vuoi, cookie separati, così puoi stare dentro due account dello stesso sito. Trascina una scheda su un'altra per spostarla, sul pallino di uno spazio per mandarla lì, fra i preferiti per tenerla.

La barra si allarga dal bordo e si compatta a sole icone con <kbd>⌘</kbd> <kbd>S</kbd>. Passando sopra una scheda ne vedi la pagina; anche i download stanno nella barra, come in Arc e Zen.

### Una barra per tutto

<kbd>⌘</kbd> <kbd>T</kbd> e <kbd>⌘</kbd> <kbd>L</kbd> aprono una barra sopra la pagina: scrivi un indirizzo o una ricerca, e lei propone le schede aperte, la cronologia e i comandi di Sail. Da qualsiasi altra app, <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>Spazio</kbd> (<kbd>Ctrl</kbd> <kbd>Maiusc</kbd> <kbd>Spazio</kbd> su Windows) porta davanti Sail con il lanciatore: schede, attività, note, download e cronologia.

### Pagine che si comportano bene

- **Niente pubblicità né tracciamento:** le liste si aggiornano da sole ogni quattro giorni, e l'adblock si spegne anche per un solo sito. Via i parametri di tracciamento dai link, prima https, banner dei cookie nascosti.
- **Picture in picture da solo:** lasci la scheda di un video che stai guardando e il video ti segue, nella barra laterale sul Mac o nella sua finestrella.
- **Schede addormentate:** una scheda ferma da 15 minuti, senza nulla che suona, chiude la sua pagina; un clic e torna dov'era. Quando la memoria scarseggia si addormentano prima.
- **Ogni sito a modo suo:** zoom, fotocamera, microfono, posizione e adblock ricordati sito per sito, più Boost per uno stile e uno script tuoi su un sito.

### Le estensioni del Chrome Web Store

Apri il negozio in Sail e il pulsante dice **Aggiungi a Sail**. Le estensioni hanno il loro pulsante sotto l'indirizzo, la loro finestrella, la loro pagina delle opzioni e le parti dell'API di Chrome che servono; prima di dar loro altri permessi Sail lo chiede a te.

### Una nuova scheda, e la tua giornata

La nuova scheda mostra il cielo dell'ora **tessuto in caratteri ASCII** (o un quadro, una tua immagine, o niente), con il saluto, l'ora, la ricerca e i siti più visitati. Accanto alla pagina ci sono i **pannelli della giornata**:

- **Attività** scritte a parole, come «domani alle 10 chiamare Marco», con `#lista` e `!` per la priorità.
- **Note** in Markdown, formattate mentre scrivi.
- **Tempo** su ogni sito, con la concentrazione che mette in pausa i siti che distraggono.
- **Segnalibri**, separati dai preferiti.

### Strumenti per sviluppatori, disegnati da Sail

<kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>I</kbd> apre gli strumenti, con otto schede come in Chrome: Elementi, Console, Rete, Sorgenti, Prestazioni, Applicazione, Sicurezza e Controlli, più la vista dispositivo e la resa della pagina. Hanno l'aspetto del resto di Sail, sui due sistemi.

### Temi e vetro

Mezzanotte, Cielo, Chiaro, Automatico, o il tuo, fatto con fino a tre colori e tenuto fra i tuoi temi. La finestra è di vetro: Liquid Glass su macOS 26, Acrylic su Windows.

<details>
<summary><b>Tutto, area per area</b></summary>

<br>

| Area | Cosa c'è |
|:--|:--|
| **Schede** | Spazi, preferiti, cartelle, due schede affiancate, Peek con <kbd>⌥</kbd>-clic, l'archivio delle schede ferme, le schede addormentate, le schede trascinate fra gli spazi, l'ultima scheda e l'ultima finestra chiuse che tornano |
| **Finestre** | Più finestre, ognuna con i suoi spazi e le sue schede e i preferiti in comune; finestre private; ogni finestra torna dov'era, anche su un altro schermo |
| **Pagine** | Pagine di errore chiare, cerca nella pagina, lettura semplificata, traduzione, stampa e salva come PDF, sorgente della pagina, zoom per sito, l'indirizzo dei link in basso |
| **Privacy** | L'adblock, le pubblicità di YouTube e Twitch saltate, i parametri di tracciamento tolti, prima https, i banner dei cookie nascosti, cookie e dati cancellati sito per sito |
| **Estensioni** | Il Chrome Web Store, finestrelle e opzioni, una cartella con un `manifest.json` caricata così com'è, ognuna accesa e spenta dalle impostazioni |
| **Download** | La cartella che scegli, pausa e ripresa, l'elenco nella barra laterale, i file segnati come scaricati da internet |
| **Password** | Nel portachiavi del Mac o nella Gestione credenziali di Windows, riempite dal campo di accesso |
| **La giornata** | Attività, note, tempo sui siti, concentrazione, segnalibri, il lanciatore da qualsiasi app |
| **Siti come app** | Un sito nel Dock o nel menu Start, che si apre in Sail |
| **Importa** | Da Chrome, Arc ed Edge |
| **Il sistema** | Browser predefinito, link `sail://` per Raycast e Alfred, `mailto:` e `tel:` alle app giuste, Handoff sul Mac, la Jump List su Windows |
| **Memoria** | Le schede addormentate, e un registro della memoria scritto ogni 15 minuti, con ogni processo del motore |

</details>

## Mac e Windows

La versione per Mac è in beta, quella per Windows in alfa. L'app è lo stesso codice sui due sistemi; quello che tocca il sistema sta in un crate per sistema, con gli stessi nomi dalle due parti.

| | macOS | Windows |
|:--|:--|:--|
| **Pagine** | WebKit (`WKWebView`) | WebView2, il motore di Edge |
| **Adblock** | Le liste diventano regole di WebKit, che blocca nel suo processo di rete | Il motore di Brave su ogni richiesta |
| **Estensioni** | `WKWebExtension` di Apple (macOS 15.4), con Sail che aggiunge le parti dell'API di Chrome che WebKit non ha | Quelle di WebView2; niente native messaging, che WebView2 non apre alle app |
| **Picture in picture** | Nella barra laterale, o nella finestra del sistema | La finestrella del browser |
| **Password** | Portachiavi | Gestione credenziali |
| **Vetro** | Liquid Glass (macOS 26) o la sfocatura classica | Acrylic |
| **Tasti** | <kbd>⌘</kbd> | <kbd>Ctrl</kbd>, più <kbd>F5</kbd>, <kbd>Ctrl</kbd> <kbd>F5</kbd> e <kbd>Alt</kbd> con le frecce |

## Scorciatoie

Su Windows <kbd>Ctrl</kbd> prende il posto di <kbd>⌘</kbd> e <kbd>Alt</kbd> quello di <kbd>⌥</kbd>.

<table>
  <tr>
    <td><kbd>⌘</kbd> <kbd>T</kbd></td>
    <td>Nuova scheda, dalla barra comandi</td>
    <td><kbd>⌘</kbd> <kbd>L</kbd></td>
    <td>L'indirizzo della pagina</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>T</kbd></td>
    <td>Riapri l'ultima scheda chiusa</td>
    <td><kbd>⌘</kbd> <kbd>1</kbd> … <kbd>9</kbd></td>
    <td>Scheda da 1 a 9</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>S</kbd></td>
    <td>Compatta o riallarga la barra laterale</td>
    <td><kbd>⌘</kbd> <kbd>D</kbd></td>
    <td>Aggiungi o togli dai preferiti</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd></td>
    <td>Nuovo spazio</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>→</kbd></td>
    <td>Spazio successivo</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>F</kbd></td>
    <td>Cerca nella pagina</td>
    <td><kbd>⌘</kbd> <kbd>Y</kbd></td>
    <td>Cronologia</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>P</kbd></td>
    <td>Picture in picture</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>R</kbd></td>
    <td>Lettura semplificata</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>K</kbd> · <kbd>E</kbd> · <kbd>U</kbd> · <kbd>B</kbd></td>
    <td>Attività · Note · Tempo · Segnalibri</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>I</kbd></td>
    <td>Strumenti per sviluppatori</td>
  </tr>
  <tr>
    <td><kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>Spazio</kbd></td>
    <td>Il lanciatore, da qualsiasi app</td>
    <td><kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>N</kbd></td>
    <td>Finestra privata</td>
  </tr>
</table>

## Compilarlo

La [licenza](LICENZA.it.md) permette di leggere questo codice, non di copiarlo, compilarlo o avviarlo: per usare Sail, [installala](#installazione). Questi passi sono per l'autore, e per chi lui autorizza per iscritto.

**Sul Mac** servono Apple Silicon, macOS 13 o successivo, [rustup](https://rustup.rs) e Xcode con la toolchain di Metal, scelto con `xcode-select`. **Su Windows**, rustup e i Build Tools di Visual Studio con gli strumenti C++ e il Windows SDK. La versione di Rust in `rust-toolchain.toml` si installa da sola.

```bash
git clone https://github.com/Manuel-Mezzanotte/Sail.git
cd Sail

cargo run -p sail                           # avvialo
SAIL_DATA_DIR=/tmp/prova cargo run -p sail  # con una cartella di dati sua, per le prove
scripts/install.sh                          # compilalo e installa /Applications/Sail.app
scripts/release-macos.sh                    # o prepara dist/Sail-macos.zip
```

Su Windows `cargo run -p sail` funziona allo stesso modo, e `powershell -ExecutionPolicy Bypass -File scripts\windows\release.ps1` prepara `dist\Sail-windows-x64.zip`, con il runtime C dentro `sail.exe`.

Indirizzi e ricerche dopo `--` si aprono come schede: `cargo run -p sail -- github.com "meteo trento"`.

## Com'è fatto

Sail è un workspace Cargo. L'app non chiede mai su quale sistema gira: scrive `platform::…`, e la compilazione sceglie il crate di quel sistema.

```mermaid
flowchart LR
    app(["<b>sail</b><br>finestra, barra laterale, nuova scheda,<br>pannelli, impostazioni, strumenti"])

    app --> ui["<b>Il disegno</b><br>GPUI · gpui-component"] --> ui_on["Metal sul Mac,<br>DirectX su Windows"]
    app --> core["<b>core</b><br>sessione, cronologia, regole delle schede,<br>adblock, attività, note"] --> core_on["SQLite,<br>il motore adblock di Brave"]
    app -- "platform::" --> mac["<b>macos</b><br>pagine, portachiavi, Dock"] --> mac_on["WebKit, con objc2"]
    app -- "platform::" --> win["<b>windows</b><br>pagine, Gestione credenziali,<br>menu Start"] --> win_on["WebView2, con webview2-com"]
    mac --> web["<b>web</b><br>eventi delle pagine,<br>il JavaScript di Sail"]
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
<summary><b>I crate, uno per uno</b></summary>

<br>

| Crate | Cosa fa |
|:--|:--|
| `crates/sail` | L'app: finestre, barra laterale, nuova scheda, pannelli della giornata, impostazioni, strumenti per sviluppatori, menu e scorciatoie |
| `crates/core` | Il modello, senza interfaccia e con i suoi test: la barra degli indirizzi, le regole del PiP e delle schede addormentate, la sessione, la cronologia in SQLite, le liste dell'adblock, i nomi dei download, attività e note, estensioni |
| `crates/web` | Quello che è uguale su ogni sistema: gli eventi delle pagine e il JavaScript di Sail |
| `crates/macos` | Il Mac: una `WKWebView` per scheda, il suo posto nella finestra e i suoi eventi, le regole di blocco, le estensioni, le finestre native sopra la pagina, file, immagini, portachiavi |
| `crates/windows` | Windows, con gli stessi nomi: una WebView2 per scheda, download, estensioni, gli strumenti col protocollo di DevTools, il motore di Brave per l'adblock, le finestre di Windows, la Gestione credenziali, una Sail per cartella di dati |

Gli script di Sail girano in un *content world* tutto loro: la pagina condivide il DOM ma non può vederli né fingersi Sail.

</details>

## Sviluppo

```bash
cargo test --workspace                     # 139 test, senza finestre sullo schermo
cargo clippy --workspace --all-targets     # nessuna segnalazione
scripts/window-shot.sh foto.png            # una foto della sola finestra di Sail
scripts/windows/vm.sh try                  # Sail su una macchina virtuale Windows, dal Mac
```

- Per le prove usa `SAIL_DATA_DIR` con una cartella a parte, così schede e impostazioni vere restano intatte. `SAIL_DEBUG=1` scrive nel terminale gli eventi delle pagine.
- Codice e commit sono in inglese, i documenti in `docs/` in italiano.

| Documento | |
|:--|:--|
| [`HANDOFF.md`](HANDOFF.md) | A che punto è il progetto: idea, scelte, com'è fatto, cosa è stato fatto e cosa resta |
| [`PIANO-WINDOWS.md`](PIANO-WINDOWS.md) | La versione per Windows, fase per fase, con cosa WebView2 permette e cosa no |
| [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md) | L'aspetto: barra laterale, vetro, temi e i cieli ASCII |
| [`PIANO-STRUMENTI.md`](PIANO-STRUMENTI.md) | Gli strumenti per sviluppatori, scheda per scheda |

## Privacy

Sail non raccoglie nulla e non ha account. Oltre alle pagine che apri, si collega solo a:

- **le liste dell'adblock** (easylist.to, easylist-downloads.adblockplus.org, secure.fanboy.co.nz), ogni quattro giorni;
- **l'icona di ogni sito**, dal sito stesso;
- **il Chrome Web Store** (clients2.google.com), quando installi estensioni e una volta al giorno per aggiornarle;
- **il motore di ricerca che scegli** (Google, DuckDuckGo, Bing, Ecosia, Kagi o Startpage), quando cerchi;
- **Google Traduttore**, solo quando chiedi di tradurre una pagina;
- **GitHub**, solo quando lanci il comando d'installazione.

I motori sono del sistema: WebKit si aggiorna con macOS, WebView2 con Windows insieme a Edge.

## A che punto è

Sail è nata il 23 novembre 2026 e gira sul Mac dell'autore. Le otto fasi della versione per Windows sono finite il 29 novembre 2026; quello che viene dopo:

- [x] Il Mac: schede, spazi, adblock, estensioni, pannelli della giornata, strumenti per sviluppatori, temi
- [x] Windows, in alfa: la stessa app su WebView2, con il suo comando d'installazione (0.1.0)
- [ ] Windows fuori dall'alfa: i problemi visti sui PC veri sistemati, e la velocità messa a punto
- [ ] Un assistente dentro il browser
- [ ] L'accesso con Google su Windows
- [ ] Gli aggiornamenti da Sail stessa, senza rilanciare il comando

<details>
<summary><b>Limiti conosciuti</b></summary>

<br>

- L'interfaccia è solo in italiano.
- La versione per Mac è solo per Apple Silicon, e non è notarizzata.
- Su Windows: niente native messaging per le estensioni né pulsanti senza finestrella; le estensioni ricevono subito tutti i permessi che il manifest chiede; il video non si aggancia alla barra laterale; gli angoli della pagina restano dritti.
- Alcune estensioni non possono funzionare con WebKit, come Password di iCloud: il negozio le segna, e Sail non le carica.

</details>

## Ringraziamenti

Sail si regge su [GPUI](https://github.com/zed-industries/zed), il motore grafico fatto per Zed, e su [gpui-component](https://github.com/longbridge/gpui-component), entrambi con licenza Apache 2.0. Usa anche [il motore adblock di Brave](https://github.com/brave/adblock-rust) (MPL 2.0), [objc2](https://github.com/madsmtm/objc2) per il Mac, [windows-rs](https://github.com/microsoft/windows-rs) e [webview2-com](https://github.com/wravery/webview2-rs) per Windows, e [rusqlite](https://github.com/rusqlite/rusqlite) per la cronologia. La lettura semplificata è [Readability](https://github.com/mozilla/readability) di Mozilla (Apache 2.0), e le pubblicità di Twitch si saltano con lo script vaft di [TwitchAdSolutions](https://github.com/pixeltris/TwitchAdSolutions) (MIT); le loro note sono in [`crates/web/src/third_party`](../crates/web/src/third_party). Le liste dei filtri sono degli autori di [EasyList](https://easylist.to).

Le idee della barra laterale vengono da Arc, Zen e Zephium. Sail non è legata a nessuno di loro, né ad Apple, Microsoft o Google; Mac, Windows, Edge e Chrome sono marchi dei loro proprietari.

## Licenza

Il codice di Sail è pubblico per essere letto, non riusato: tutti i diritti sono riservati. L'app si scarica gratis dalle [release](https://github.com/Manuel-Mezzanotte/Sail/releases), con i comandi d'installazione o a mano, e si usa gratis, per uso personale e per lavoro, ma non si condivide altrove, non si vende e non si modifica; il codice non si può copiare, compilare, modificare, ridistribuire né usare in altri software. Le condizioni sono in [`LICENZA.it.md`](LICENZA.it.md) (fa fede il testo inglese, [`LICENSE`](../LICENSE)).

Le parti scritte da altri tengono le loro licenze: Readability e lo script vaft in [`crates/web/src/third_party`](../crates/web/src/third_party), e le librerie compilate nell'app, elencate in `Cargo.lock`.

<br>

<div align="center">
  <img src="../assets/brand/sail-icon.svg" alt="L'icona di Sail" width="96">
  <br>
  <sub>Scritto in Rust, disegnato con GPUI.</sub>
</div>
