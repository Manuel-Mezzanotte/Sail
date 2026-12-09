# Sail — passaggio di consegne

*Scritto il 23 novembre 2026, riordinato da capo il 28 novembre sera e aggiornato il 29 novembre, con le otto fasi della versione per Windows fatte (il codice diviso fra Mac, Windows e parte comune; lo script d'installazione per il PC). L'app installata sul Mac è la build 136: rispetto alla 100 importa anche da Edge e l'anteprima delle schede non sparisce più arrivando da un'altra scheda; il resto è uguale. Il 29 novembre pomeriggio la repo è diventata pubblica, con un README nuovo in inglese e in italiano e la prima versione su GitHub (0.1.0), che si installa con un comando sul Mac e su Windows (punto 3.6). Dal 1° dicembre Claude può usare Sail, con gli account dell'autore (fase 1 di [`PIANO-CLAUDE.md`](PIANO-CLAUDE.md), punto 4.12). Si aggiorna a ogni giro di lavoro (punto 7).*

Questo documento serve a chi prende in mano Sail senza averne seguito la storia: una persona, un'altra sessione, un'altra IA. Dopo averlo letto si deve sapere:
- che cos'è Sail, per chi è e perché esiste;
- come deve essere, nell'aspetto e nel comportamento, e a cosa ci si è ispirati;
- com'è fatto, file per file, fin nei dettagli che il codice da solo non dice;
- come funziona ogni parte, con le trappole già incontrate;
- cosa è stato fatto, giorno per giorno, e come è stato provato;
- cosa resta da fare e cosa non si può fare;
- come si lavora con l'autore.

Altri documenti:
- [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md): le quattro fasi dell'aspetto sul modello di Zephium;
- [`PIANO-STRUMENTI.md`](PIANO-STRUMENTI.md): gli strumenti per sviluppatori confrontati voce per voce con quelli di Chrome e di Safari;
- [`PIANO-WINDOWS.md`](PIANO-WINDOWS.md): la versione per Windows su WebView2, con la divisione del codice fra Mac e Windows, le otto fasi (fatte il 29 novembre, con quello che si è imparato) e il comando di PowerShell per installarla;
- [`PIANO-CLAUDE.md`](PIANO-CLAUDE.md): Claude che usa Sail come browser (MCP), in quattro fasi; la prima è fatta (1° dicembre);
- [`README.md`](../README.md): la presentazione breve, in italiano.

### Le dieci cose da sapere prima di toccare qualcosa

1. Sail è il browser personale dell'autore, che **lo usa tutti i giorni**. La versione installata è `/Applications/Sail.app` e i suoi dati sono veri. Le prove si fanno sempre con una cartella dati a parte, `SAIL_DATA_DIR` (punto 3.6).
2. Le pagine le disegna **WebKit di macOS** (`WKWebView`); tutto il resto è Rust, con l'interfaccia disegnata da **GPUI**. Mai un fork di Chromium.
3. GPUI non sa disegnare sopra una pagina. Quello che deve stare sopra è una finestra a parte (punto 4.1).
4. Il codice è in cinque crate (la versione per Windows è fatta e aspetta le prove sul PC dell'autore, [`PIANO-WINDOWS.md`](PIANO-WINDOWS.md)):
   - `core`: le regole, con i test;
   - `web`: ciò che è uguale su ogni sistema, cioè gli eventi delle pagine e il JavaScript di Sail;
   - `macos`: tutto ciò che tocca il Mac (WebKit, AppKit, portachiavi, `sips`…);
   - `windows`: tutto ciò che tocca Windows (WebView2, Win32…), con gli stessi nomi;
   - `sail`: l'app, che non sa su quale sistema gira e chiama il sistema come `platform::…` (lo sceglie solo `main.rs`).

   La mappa di ogni file è al punto 3.3.
5. Dopo ogni modifica:
   - test e clippy;
   - una prova in una Sail di prova, se la modifica si vede;
   - un commit per ogni cosa;
   - `scripts/install.sh` per reinstallare.
6. I commit vanno su `develop`, con l'account dell'autore e **senza nessuna attribuzione a Claude**. Push e `main` solo quando lo chiede l'autore (spesso lo chiede con «pusha»).
7. Con l'autore si parla **in italiano**, anche nei riquadri finali dell'app. Codice, commenti e commit sono in inglese.
8. Zephium e Nook sono **solo modelli**: se ne prendono le idee, mai il codice.
9. L'interfaccia è essenziale:
   - niente frasi di spiegazione;
   - poca roba in vista;
   - fondi continui con sfumature.
10. Nelle prove:
    - niente foto dello schermo, solo delle finestre della Sail di prova;
    - le password: una Sail di prova le tiene in un file suo (`trial-passwords.json`), mai nel portachiavi; una `cargo run` senza `SAIL_DATA_DIR` invece usa il portachiavi vero;
    - non si scrive negli appunti del Mac.

---

## Indice

1. Cos'è Sail e perché esiste
2. Il design: come deve essere
3. Com'è fatto: tecnologie, mappa del codice, dati, comandi
4. Come funziona, area per area
   - 4.1 La finestra e le pagine
   - 4.2 Schede, spazi e memoria
   - 4.3 I video
   - 4.4 Pubblicità e privacy
   - 4.5 I download
   - 4.6 L'aspetto
   - 4.7 I pannelli della giornata
   - 4.8 Le impostazioni
   - 4.9 Le estensioni
   - 4.10 Gli strumenti per sviluppatori
   - 4.11 Le altre funzioni
   - 4.12 Claude in Sail
5. Cosa è stato fatto: la storia giorno per giorno e le prove
6. Cosa resta da fare, e cosa non si può fare
7. Come si lavora

---

## 1. Cos'è Sail e perché esiste

### In breve

Sail è un **browser web per macOS scritto in Rust**, fatto dall'autore (Manuel) per sé.

| | |
|---|---|
| Nascita | 23 novembre 2026 |
| Repo | `Manuel-Mezzanotte/Sail`, nella cartella `~/Desktop/MiniPCProgram/Sail` |
| Versione | 0.1.0 |
| Commit | 139 al 29 novembre; il numero di build è il numero di commit, e l'app installata è la build 136 (con le otto fasi per Windows) |
| Versioni | sulle release di GitHub: la 0.1.0 del 29 novembre (Mac build 139, Windows dello stesso codice). Per l'autore **il Mac è in beta, Windows in alfa**: dalle prime prove sul PC ci sono molte cose da sistemare e da ottimizzare. I README lo dicono nel riquadro in alto, nell'installazione e nella tabella Mac e Windows |
| Interfaccia | in italiano |
| Requisiti | macOS 15.4 o successivo per le estensioni; il Liquid Glass arriva con macOS 26; il Mac dell'autore ha macOS 27 |

Sail ha tutto quello che ci si aspetta da un browser:
- schede, spazi e preferiti in una barra laterale verticale;
- cronologia, segnalibri, download, ricerca nella pagina, zoom per sito, finestre private;
- picture in picture automatico;
- un adblock dentro il browser;
- le estensioni del Chrome Web Store.

E ci aggiunge le cose che servono all'autore:
- una nuova scheda con il cielo dell'ora;
- i pannelli della giornata: attività scritte a parole, note in Markdown, tempo sui siti con la concentrazione, segnalibri;
- strumenti per sviluppatori disegnati da capo, con otto schede come quelli di Chrome;
- temi suoi;
- un registro della memoria.

### Perché esiste, nelle parole dell'autore

- **Ogni browser aveva qualcosa che mancava.** Nessuno dei browser provati aveva tutto quello che gli serviva. Spesso erano piccoli dettagli che gli altri browser non avevano e che davano fastidio.
- **Le modifiche sparivano con gli aggiornamenti.** Quando sistemava un browser a modo suo, al primo aggiornamento la sua roba spariva e doveva rifarla ogni volta.
- **Troppa RAM.** I browser commerciali occupano quantità enormi di memoria, anche con poche schede.
- **Quindi un browser suo,** dove gestire tutto e fare le cose come vuole lui. Se un giorno vuole una funzione, che sia un piccolo dettaglio o una cosa enorme, la aggiunge lui, e nessun aggiornamento di altri gliela toglie.

### Perché Rust

- L'autore è convinto che **Rust aiuti le prestazioni**: meno RAM, meno CPU, meno lavoro della scheda grafica. Non c'è un garbage collector, e l'interfaccia non gira in un motore JavaScript.
- **L'ha già visto con Keel**, il suo IDE in Rust (`~/Desktop/MiniPCProgram/Keel`), costruito con le stesse librerie grafiche. Con lo stesso progetto aperto, il 27 novembre in Monitoraggio Attività: Keel 180 MB, VS Code 748, Cursor 1.344. Sail riprende da Keel la tecnica (GPUI) e lo stile.
- **In Sail:**
  - il processo di Sail sta fra 150 e 260 MB con una finestra;
  - il grosso della memoria sono le pagine dei siti, che vivono nei processi di WebKit;
  - Sail addormenta presto le schede ferme e libera la loro memoria (punto 4.2).

### I pilastri

- **Poca RAM e alte prestazioni:** le schede ferme dormono presto, l'adblock lavora dentro WebKit e l'interfaccia è nativa.
- **Personalizzazione totale:** uno strumento cucito sul suo modo di lavorare, in cui aggiungere nel tempo flussi, scorciatoie e automazioni.
- **Interfaccia pulita, moderna e curata:** minimale, fluida, senza distrazioni, nello stile di Apple.
- **Adblock nativo:** dentro il browser, non come estensione, per caricare più in fretta e consumare meno.
- **Compilazioni veloci:** l'autore odia aspettare ore per ricompilare. È il motivo per cui Sail non è un fork di Chromium (il punto «La storia del nome»).

### A chi è destinato

Prima di tutto all'autore, sul suo Mac e sul suo PC Windows. Dal 29 novembre la repo è **pubblica** (scelta dell'autore) e le versioni stanno nelle release di GitHub:
- si installa con un comando, sul Mac e su Windows (punto 3.6);
- non è notarizzata né firmata per Windows: è firmata in locale, con il certificato «Sail Local» se c'è, oppure «ad hoc». Col comando si apre lo stesso, perché `curl` non mette la quarantena e lo script di Windows toglie il segno di internet; uno zip scaricato col browser riceve l'avviso del sistema;
- non si aggiorna da sola: si rilancia il comando. Sul Mac dell'autore, dopo ogni modifica, si reinstalla con `scripts/install.sh`;
- **licenza:** dal 29 novembre quella di Keel, adattata a Sail ([`LICENSE`](../LICENSE), in italiano [`LICENZA.it.md`](LICENZA.it.md)): il codice si legge e basta (niente copie fuori da GitHub, compilazioni, modifiche, addestramento di IA), l'app e i comandi d'installazione si usano gratis anche per lavoro, ma l'app non si ridistribuisce, non si vende e non si modifica. Le parti di altri tengono le loro licenze. Manca ancora, rispetto a Keel, il file con gli avvisi delle librerie dentro l'app.

L'interfaccia, le date e i messaggi agli utenti sono in italiano.

### La storia del nome

Prima esisteva un altro «Sail»: un fork di Helium, cioè di Chromium, nella cartella `SailBrowser`. L'autore l'ha eliminato. Il motivo è il punto fermo di tutto il progetto: **mai un fork di Chromium.** Ogni modifica richiedeva ore di compilazione e decine di gigabyte di sorgenti. Il nome Sail è passato a questo progetto, nato il 23 novembre 2026 con la repo `Manuel-Mezzanotte/Sail`.

### Perché è fatto così

La domanda di partenza era: come avere un browser in Rust leggero, senza mantenere un motore? La risposta: **il motore di disegno delle pagine è quello del sistema, tutto il resto è di Sail.**

- **Le pagine:** su macOS la `WKWebView` di sistema (WebKit). Su Windows, in futuro, WebView2 (Chromium di Edge, già installato su Windows 10 e 11). WebView2 esiste **solo** su Windows: sul Mac non c'è.
- **Tutto il resto in Rust:** finestra, schede, spazi, sessione, cronologia, adblock, download, scorciatoie, PiP.

Le alternative scartate, con il motivo:
- **Fork di Chromium (come il vecchio Sail o Helium):** compilazioni di ore, è esattamente ciò che l'autore non vuole.
- **CEF (Chromium incorporato, crate `cef-rs`):** niente compilazione di Chromium, ma Google **blocca l'accesso con Google dalle app basate su CEF**, lo dice in un suo annuncio del 2020. Per l'autore l'accesso con Google è essenziale, quindi CEF è la strada peggiore. In più porta la RAM di Chromium.
- **Servo:** motore in Rust ancora immaturo per i siti veri; Verso, il browser costruito su Servo, risulta fermo.
- **Interfaccia disegnata in una WebView (Tauri, Dioxus):** un processo web in più, circa 40–80 MB fissi, contro il pilastro della RAM.

### Le prove che hanno confermato la strada

Prima di scrivere codice si è verificato su **Nook**, un browser open source per macOS costruito proprio su `WKWebView` (Swift, licenza GPL-3.0, `github.com/nook-browser/Nook`). Quello che funziona su Nook funziona, salvo permessi e dettagli, anche su Sail, perché il motore è lo stesso. Risultati delle prove dell'autore, 23 novembre:

| Requisito | Esito | Note |
|---|---|---|
| Accesso con Google | **funziona** | anche «Accedi con Google» su un sito terzo |
| Estensioni dal Chrome Web Store | **si installano** | Nook usa l'API di Apple `WKWebExtension` (macOS 15.4+); Orion di Kagi dichiara circa il 70% delle API delle estensioni |
| Netflix | **funziona** | WebKit ha FairPlay; non ancora riprovato dentro Sail |
| Passkey | **non funzionano** | serve il permesso `com.apple.developer.web-browser.public-key-credential` chiesto ad Apple; anche Nook aspetta l'approvazione. Per l'autore sono «l'ultimo dei problemi» |

Nook è GPL: **si studia il meccanismo, non si copia il codice.** Da Nook vengono le idee del PiP via `webkitSetPresentationMode`, del video agganciato nella barra laterale e della chiamata privata per il pulsante di ritorno del PiP. Tutto il codice di Sail è scritto da zero.

---

## 2. Il design: come deve essere

### I gusti dell'autore, che valgono sempre

- **Stile Apple:** pulito, moderno, curato. Le animazioni vanno su molle, come nei sistemi di Apple: possono cambiare destinazione a metà senza scatti (`motion.rs`).
- **Interfaccia essenziale:**
  - il contenuto principale a tutta la superficie;
  - niente frasi che spiegano come si usa una cosa, niente esempi nei campi;
  - niente filtri o pulsanti in vista se non servono.

  Quando nella prima versione dei pannelli c'erano righe di spiegazione, sono state tolte.
- **Fondi continui con sfumature, poca roba in vista.** I campi di colore pieni sono stati bocciati (sulla vetrina di MezzaLab, ma il gusto è lo stesso). Gli sfondi animati vanno usati solo in pochi punti.
- **Blocchi da guardare più che da leggere:**
  - le scelte con un'immagine, come i temi disegnati come piccole finestre, invece di elenchi di testo;
  - in orizzontale quando c'è spazio;
  - **mai una scheda dentro una scheda**.
- **Tutto si adatta alla barra laterale stretta.** «Molto importante», nelle parole dell'autore: i pannelli devono stare bene anche a 236 punti, il minimo della barra intera.
- **Angoli arrotondati ovunque, anche nelle immagini.** GPUI ritaglia solo rettangoli, quindi ogni immagine e ogni parte colorata arrotonda i propri angoli.
- **Ogni dettaglio conta.** L'autore guarda con attenzione e manda foto. Un bordo scuro intorno a un vetro, un testo che esce da una scheda, un angolo vivo, un pulsante tagliato vengono notati e vanno corretti.

### A chi ci si è ispirati

Sempre e solo **idee**: il codice di Sail è scritto da zero. Zephium ha licenza MPL-2.0, Nook GPL-3.0.

| Modello | Cosa se n'è preso | Dove sta in Sail |
|---|---|---|
| **Zephium** (zephium.app; l'autore ha mandato immagini e il video YouTube `QbSarcWspvw`) | L'aspetto: il vetro; la nuova scheda con il cielo e le schede del giorno a numero grande; i pannelli della giornata (attività con liste e priorità, note scritte formattate, tempo con l'anello della concentrazione, segnalibri); la barra dei comandi che si apre al posto del campo; le finestre di vetro per estensioni e password; le impostazioni moderne. Mancano ancora l'IA «chiedi alla pagina» e «Work» (agenti su una tela): per ora l'autore non le vuole. | [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md), `browser/start*.rs`, `browser/day_panel.rs`, `browser/note_page.rs`, `browser/vault.rs`, `settings_window.rs`, `frost.rs` |
| **Arc e Zen** | La barra laterale verticale; gli spazi con colore, icona e accessi separati; i preferiti in alto; le schede nuove in cima; le cartelle; il Peek (il Glance di Zen); le anteprime delle schede; l'archivio delle schede ferme; la vista affiancata; i download nella barra laterale | `browser/arc.rs`, `peek.rs`, `browser/folders.rs`, `archive.rs`, `browser/compact.rs` |
| **Safari** | La striscia della ricerca nella pagina; i livelli di zoom; lo user agent di Safari; lo zoom e le impostazioni del sito nel campo dell'indirizzo | `find.rs`, `core/src/sites.rs`, `macos/src/mac.rs` |
| **Chrome** | Gli strumenti per sviluppatori (otto schede); le opzioni delle estensioni in una finestrella; il Chrome Web Store; il native messaging; il primo clic sulle finestre sullo sfondo | `browser/devtools/`, `macos/src/extensions/` |
| **Nook** (browser open source su `WKWebView`) | I meccanismi di WebKit: il PiP con `webkitSetPresentationMode`, il video agganciato nella barra laterale, il pulsante di ritorno del PiP, gli angoli su un contenitore (per non rompere il DRM), l'installazione dal pulsante del Chrome Web Store | `macos/src/mac.rs`, `web/src/scripts.rs` |
| **Impostazioni di Sistema del Mac** | Le pagine a sinistra, con le icone su quadratini colorati | `settings_window.rs` |
| **Keel** | GPUI, gpui-component, lo stile, il metodo di lavoro | — |

### Colori, temi, vetro, cielo

- **Il blu notte** del vecchio marchio: `#1E2B47`, `#070B14`, `#0B1426` sono il riferimento. Lo sfondo della finestra va da `#0F1B33` a `#070B14`, i riquadri sospesi sono `#16223B` (`style.rs`).
- **L'icona:** una barca a vela su blu notte (`assets/brand/sail-icon.svg`).
- **I temi:**
  - Mezzanotte (`dark`), Cielo (`sky`), Chiaro (`light`);
  - Automatico, che segue il Mac;
  - Il tuo (`custom`): una sfumatura di uno, due o tre colori scelti nella tavolozza;
  - i temi tenuti dall'autore.
- **Il vetro:**
  - la finestra è di vetro: la vista sfocata di macOS, coperta in parte dallo sfondo;
  - le finestre sovrapposte usano il Liquid Glass di macOS 26 (`NSGlassEffectView`);
  - i vetri della nuova scheda sono sfocati da Sail stessa (`frost.rs`).
- **Il cielo della nuova scheda:** quattro quadri, mattino, mezzogiorno, tramonto e notte, «tessuti» di caratteri ASCII. I dipinti di base li ha fatti il generatore di immagini di Figma, su scelta dell'autore (punto 4.6).

### Cosa è stato bocciato, e perché

Serve a non riproporre strade già scartate:
- **Le impostazioni, due volte.** La prima versione era «orribile, mal fatta». La seconda aveva il tema in verticale, «una card dentro una card». La terza, a blocchi con le immagini, è piaciuta.
- **La prima tavolozza dei temi**, a cursori: rifatta come un campo di colore con punti da trascinare, poi come finestra di vetro.
- **L'ispettore di WebKit**: «il design dell'inspect fa schifo, rifallo da zero». Da lì sono nati gli strumenti di Sail.
- **Due pulsanti in alto sulla nuova scheda:** ora ce n'è uno solo, «Personalizza».
- **La barra dei comandi che sfoca tutta la pagina:** ora il vetro sta solo sotto il campo e i risultati.
- **La barra laterale che si nasconde:** ora si compatta a sole icone.
- **Il pulsante blu nell'angolo del Chrome Web Store:** ora si usa il pulsante del negozio stesso.
- **Un anello scuro intorno ai vetri della nuova scheda:** era la GPU che allargava pezzi minuscoli. Corretto facendo ogni pezzo della grandezza del suo vetro.

---

## 3. Com'è fatto

### 3.1 Le tecnologie

- **Rust 1.100.0** (`rust-toolchain.toml`), edition 2024, un workspace con cinque crate (punto 3.2).
- **GPUI** (`gpui-pre` e `gpui-pre-platform` 0.3.12): il motore grafico di Zed, che disegna con Metal. Con:
  - **gpui-component** 0.9.1, per campi di testo, menu nativi, `Root` e tema;
  - **gpui-kit-assets** 0.9.1, per le icone Lucide.

  Le versioni sono fissate con `=`.
- **objc2** 0.6.5, con `objc2-foundation`, `objc2-app-kit`, `objc2-web-kit` 0.3.2, `block2` e `dispatch2` 0.3: le chiamate a WebKit e AppKit scritte in Rust, senza Swift né `wry`. Le funzioni di WebKit attive sono elencate nel `Cargo.toml` del workspace.
- **adblock** 0.13.6 (il motore di Brave), con `content-blocking`.
- **rusqlite** 0.43, con SQLite incluso, per la cronologia.
- **image** 0.25 (jpeg, png) per sfocare lo sfondo della nuova scheda.
- **security-framework** 3.7 per i certificati e il portachiavi (nel crate del Mac).
- **Altre:** `serde`/`serde_json`, `base64`, `url`, `futures`, `raw-window-handle`.
- **Strumenti di macOS chiamati come processi:**
  - `curl` (liste dell'adblock, icone, pacchetti delle estensioni);
  - `sips` (immagini e icone);
  - `ditto` (scompattare le estensioni);
  - `xattr` (quarantena dei download);
  - `open`, `footprint`.

Le versioni si aggiornano solo di proposito, con i test.

### 3.2 I crate e come si parlano

Dal 28 novembre notte il codice è diviso per sistema (fase 1 di [`PIANO-WINDOWS.md`](PIANO-WINDOWS.md)). La regola: **l'app non sa su quale sistema gira.** Tutto quello che tocca il sistema sta in un crate per sistema, con la stessa interfaccia.

- **`crates/core` (`sail-core`):** le regole, senza interfaccia e senza sistema, quindi tutte con i test. Per esempio: cosa apre la barra degli indirizzi, quando un video va in PiP, quali schede dormono, dove atterra una scheda trascinata, come si legge un'attività scritta a parole, come si converte una lista dell'adblock, cosa si aggiunge a un'estensione, come Windows scrive le scorciatoie (`keys`). Compila e passa i test anche su Windows.
- **`crates/web` (`sail-web`):** ciò che le pagine e Sail si dicono, uguale su ogni sistema:
  - gli eventi delle pagine (`WebEvent`), con i tipi che portano e la lettura dei messaggi;
  - il JavaScript di Sail (`scripts.rs`), lo script degli strumenti (`devtools.js`) e gli script di altri (`third_party/`).

  `WebEvent` è generico sulle tre cose che appartengono al sistema (download, pagine fatte dal motore, richieste delle estensioni): ogni crate di sistema dà il suo nome, `platform::WebEvent`. Gli script mandano i messaggi con `__sailPost` e `__sailDevtoolsPost`, e ogni sistema li lega alla sua chiamata (`scripts::bind`, `bind_devtools`).
- **`crates/macos` (`sail-macos`):** tutto quello che tocca il Mac. Su un altro sistema il crate è vuoto (`#![cfg(target_os = "macos")]`), così il workspace compila ovunque.
  - Ha **una `WKWebView` per scheda** (`WebView`), le regole di blocco, i download, le estensioni e le finestre native (fogli, sovrapposizioni, vetro).
  - Ha anche quello che l'app chiedeva al Mac di persona: `files` (dove le app tengono i dati, aprire, mostrare, scaricare con `curl`, scompattare, marcare i download), `images` (con `sips`), `passwords` (il portachiavi), `keys` (le scorciatoie come le scrive il Mac), `system`.
- **`crates/windows` (`sail-windows`):** lo stesso per Windows, su WebView2 (`webview2-com` 0.39) e le API di Windows (`windows` 0.62, la stessa di GPUI). Vuoto sugli altri sistemi. Le otto fasi sono fatte (29 novembre); quello che WebView2 non permette, e quello che si è imparato, è in [`PIANO-WINDOWS.md`](PIANO-WINDOWS.md). Sul PC si installa con `scripts/windows/install.ps1` (punto 3.6).
- **`crates/sail`:** l'app GPUI, che usa il crate del suo sistema con un nome solo, `platform`, scelto nel `Cargo.toml`:
  ```rust
  #[cfg(target_os = "macos")]
  extern crate sail_macos as platform;
  #[cfg(windows)]
  extern crate sail_windows as platform;
  ```
  (Cargo non permette un nome di dipendenza con percorsi diversi per sistema: l'app dipende da `sail-macos` e da `sail-windows`, ciascuno sotto il suo sistema, e `main.rs` dà a quello giusto il nome `platform`, che un `extern crate` alla radice porta in ogni modulo.) Fuori da `main.rs` nell'app non ci sono `#[cfg(target_os)]`, programmi o percorsi di un sistema: quello che cambia da un sistema all'altro lo dice il crate del sistema (`platform::system::WINDOW_CONTROLS_ON_LEFT`, `platform::overlays::NATIVE_GLASS`, `platform::keys::shown`…). Una `Browser` per finestra (`browser/mod.rs`), più i globali condivisi da tutte le finestre:
  - `Library`: preferiti e sessione;
  - `Settings`;
  - `Extensions`;
  - cronologia e icone (`services.rs`);
  - download, adblock, la giornata (`day.rs`), statistiche, siti.
- **Le scorciatoie** si legano con `secondary-` (`menus::key`, con `KeyBinding::load`: `KeyBinding::new` non sa risolverlo), che GPUI legge come ⌘ sul Mac e Ctrl su Windows; ⌘H, ⌥⌘H e ⌘M restano del Mac. Le etichette sono scritte alla maniera del Mac («⇧⌘K») e passano da `widgets::keys`, cioè da `platform::keys::shown`: su Windows diventano «Ctrl+Maiusc+K» (`core::keys::on_windows`).

**Come arrivano le cose dalle pagine.** WebKit chiama il delegato di ogni vista (`SailWebViewDelegate` in `mac.rs`). Lo script di Sail nella pagina manda messaggi al gestore `sail` (`__sailPost`, legato da `mac.rs`). Tutto diventa un `WebEvent` in un canale, che la finestra legge e trasforma in stato e ridisegno. Quello che parte da WebKit fuori dal filo principale (programmi delle estensioni, misure) torna sul filo principale con `dispatch2`.

**Come vanno le cose alle pagine.** La finestra chiama i metodi di `WebView`:
- `load`, `run` (uno script nel mondo di Sail), `set_frame` (dove sta la pagina);
- `set_blocking` (l'adblock del sito), `set_devtools`, …

### 3.3 La mappa del codice

Ogni file comincia con un commento `//!` che dice cosa fa. Qui c'è l'elenco completo, con le righe al 28 novembre.

**`crates/core/src` — le regole, con i test**

| File | Righe | Cosa fa |
|---|---|---|
| `lib.rs` | 131 | Il punto d'ingresso; quando una scheda può dormire (`may_sleep`, `sleep_wait` con la pressione sulla memoria); `new_tab_id`, il contatore comune delle schede |
| `address.rs` | 172 | Cosa apre la barra degli indirizzi: un indirizzo così com'è, o una ricerca; i motori di ricerca (`SEARCH_ENGINES`) |
| `navigation.rs` | 187 | Prima e dopo il caricamento: link di altre app (`mailto:`, `tel:`…), parametri di tracciamento tolti, passaggio a https, la pagina d'errore di Sail |
| `adblock.rs` | 173 | Le liste (EasyList, EasyPrivacy, EasyList Italia, cookie, fastidi) convertite nelle regole dei content blocker di WebKit |
| `history.rs` | 338 | La cronologia in SQLite, i suggerimenti, i siti più visitati, «quanto tempo fa» |
| `session.rs` | 274 | Quello che si ricorda fra un avvio e l'altro: preferiti in comune, finestre, spazi, schede, stato di WebKit |
| `order.rs` | 106 | Dove atterra una scheda trascinata nella barra laterale (`landing`) |
| `sleep.rs` | 193 | Quali schede vanno a dormire: attesa, preferiti, altri spazi, tetto delle schede sveglie |
| `pip.rs` | 193 | Quando un video va in PiP da solo e quando torna (`AutoPip`, `MediaState`) |
| `sites.rs` | 268 | Per ogni sito, in `sites.json`: zoom e permessi ricordati; i livelli di zoom di Safari |
| `downloads.rs` | 92 | Dove vanno i download (nome libero) e come si leggono le misure in italiano |
| `rects.rs` | 57 | Rettangoli: la finestra meno le pagine, per il cursore |
| `links.rs` | 52 | I link `sail://open`, `search`, `space`, `new` per Raycast, Alfred e Comandi rapidi |
| `import.rs` | 95 | Cosa sanno gli altri browser: cronologia e barra dei preferiti di Chrome, schede salvate di Arc |
| `day.rs` | 720 | La giornata senza finestra: date, attività scritte a parole («domani alle 10 chiamare Marco», `#lista`, `!` priorità), tempo per sito e per ora |
| `note_blocks.rs` | 411 | Una nota Markdown come blocchi (titoli, paragrafi, elenchi, caselle, citazioni, codice) e le parti in linea (grassetto, corsivo, link…) |
| `extensions.rs` | 140 | Le estensioni del Chrome Web Store prima di WebKit: id da un link, indirizzo del download, lo ZIP dentro il `.crx`, l'indirizzo fisso delle loro pagine, le opzioni in scheda o in finestrella, **quelle che si sa non funzionare** (`INCOMPATIBLE`) |
| `extension_compat.rs` + `extension_compat.js` | 192 | Lo script con le parti dell'API di Chrome che WebKit non ha, e come si mette in pagine e service worker |
| `native_messaging.rs` | 223 | Il native messaging come in Chrome: il manifest di un'app (anche con il percorso relativo, come su Windows), chi è ammesso, i messaggi con la lunghezza, i programmi che il sistema rifiuta. Le cartelle dei manifest le sa il crate del sistema |
| `keys.rs` | 95 | Le scorciatoie come le scrive Windows: «⇧⌘K» diventa «Ctrl+Maiusc+K» |
| `mcp.rs` | 695 | Il protocollo MCP come lo parla Sail con Claude: i messaggi, la versione, gli strumenti, le istruzioni per Claude, il nome del socket, la riga di `CLAUDE.md` (punto 4.12) |

**`crates/web/src` — ciò che è uguale su ogni sistema**

| File | Righe | Cosa fa |
|---|---|---|
| `lib.rs` | 356 | Gli eventi `WebEvent` (generici sulle cose del sistema), i permessi chiesti dalle pagine, la lettura dei messaggi delle pagine, i tipi per gli strumenti (cookie, certificati, richieste) |
| `scripts.rs` | 1.382 | Il JavaScript di Sail nelle pagine: lo script di ogni pagina (media, icone, clic), PiP, aggancio del video, pubblicità di YouTube e Twitch, password, pulsante del Web Store; `bind` e `bind_devtools` per il modo di ogni sistema di mandare i messaggi |
| `devtools.js` | — | Lo script degli strumenti per sviluppatori, attivo solo mentre sono aperti |
| `claude.js` | — | Gli occhi di Claude nella pagina, nel mondo di Sail: testo, albero dei ruoli con i `ref`, ricerca (punto 4.12) |
| `third_party/` | — | Script di altri con le loro licenze: lo script di Twitch (MIT) e Readability di Mozilla (Apache 2.0) |

**`crates/macos/src` — il Mac**

| File | Righe | Cosa fa |
|---|---|---|
| `lib.rs` | 80 | Le esportazioni, `platform::WebEvent` con le cose del Mac, `host_of` (l'`NSView` della finestra), la lettura degli errori di WebKit |
| `mac.rs` | 2.556 | La `WKWebView` di ogni scheda: configurazione, delegato di navigazione e interfaccia (`SailWebViewDelegate`), vista della pagina (`PageView`) e contenitore con gli angoli (`PageFrame`), PiP, zoom, ricerca, adblock per sito, concentrazione, Web Store, ispettore, vista dispositivo |
| `inspector.css`, `inspector-dark.css` | — | L'ispettore di WebKit con i colori di Sail |
| `rules.rs` | 87 | Le regole di blocco compilate da WebKit e attaccate alle pagine |
| `downloads.rs` | 418 | I `WKDownload`: dove vanno, avanzamento, pausa e ripresa (anche senza schede, sempre dai dati della prima pausa), cartella scelta, i pannelli «Salva» uno alla volta, le domande in sospeso chiuse da pausa e × |
| `dialogs.rs` | 253 | I fogli nativi: `alert`, `confirm`, `prompt`, file da caricare, nome e password, permessi, conferme di Sail |
| `overlays.rs` | 416 | Le finestre sopra la pagina: agganciate alla finestra madre, il vetro di macOS sotto GPUI (`frost`), la bolla del link, l'anteprima delle schede |
| `floating.rs` | 1.719 | Il PiP di Sail: la finestra sempre davanti che tiene la pagina della scheda, i controlli di AppKit (simboli di Apple, vetro, linee del tempo e del volume), il puntatore e il ridimensionamento dai bordi, le prove senza mouse (`pip-do`) |
| `system.rs` | 265 | Quello che Sail chiede a macOS: browser predefinito, dati dei siti, pressione sulla memoria, Cestino, condivisione, finestre del PiP, la piccola app per il Dock |
| `claude.rs` | 155 | La porta per Claude: il socket Unix nella cartella temporanea dell'utente, solo per lui; come il ponte apre Sail; dov'è il programma `claude` |
| `files.rs` | 88 | File e cartelle: dove le app tengono i dati, i dati di Chrome e Arc, le app installate, aprire, mostrare nel Finder, aprire nell'editor di testo, scaricare con `curl`, scompattare con `ditto`, marcare i download (quarantena) |
| `images.rs` | 77 | Le immagini con `sips`: PNG e JPEG ridotti, l'icona di un'app, l'icona `.icns` dell'app per il Dock |
| `passwords.rs` | 65 | Le password nel portachiavi («Sail: <sito>») |
| `keys.rs` | 9 | Le scorciatoie come le scrive il Mac: le etichette restano come sono |
| `processes.rs` | 247 | La memoria e la CPU di Sail e dei processi di WebKit, come le conta Monitoraggio Attività |
| `hotkey.rs` | 82 | ⌘⇧Spazio da qualsiasi app (i tasti rapidi di Carbon) |
| `extensions/mod.rs` | 1.034 | Il controller delle estensioni, il caricamento, i pulsanti e le finestrelle, i permessi chiesti dopo, il delegato |
| `extensions/tabs.rs` | 794 | Le schede e le finestre di Sail come le vedono le estensioni |
| `extensions/options.rs` | 246 | Le opzioni di un'estensione in una finestrella sopra la finestra, come in Chrome |
| `extensions/native.rs` | 441 | Il native messaging: le cartelle dei manifest sul Mac, avvio dei programmi delle app, messaggi, connessioni, rifiuti di macOS |

**`crates/windows/src` — Windows** (le otto fasi di [`PIANO-WINDOWS.md`](PIANO-WINDOWS.md), fatte il 29 novembre)

| File | Righe | Cosa fa |
|---|---|---|
| `lib.rs` | 83 | Le esportazioni, `platform::WebEvent` con le cose di Windows, `host_of` (l'`HWND` della finestra), i programmi di Windows senza console |
| `page.rs` | 1.922 | La WebView2 di ogni scheda: l'ambiente (uno per Sail) e i controller asincroni, la posizione con il DPI, gli eventi, gli script di Sail, le scorciatoie dalla pagina (`WebEvent::Keystroke`), le pagine aperte da altre con `window.opener`, i permessi, l'adblock sulle richieste, il menu della pagina con le voci di Sail, il PiP dal protocollo di DevTools, la foto per le anteprime, l'elenco dei processi di WebView2 |
| `devtools.rs` | 437 | Gli strumenti di Sail: lo script condiviso, la console con `Runtime.evaluate`, la rete dagli eventi `Network`, la sicurezza, i cookie, l'emulazione della vista dispositivo |
| `extensions.rs` | 677 | Le estensioni: caricate in ogni profilo (`AddBrowserExtension`), i pulsanti dal manifest, la finestrella del pulsante e le opzioni in finestre di Sail con una WebView2 |
| `downloads.rs` | 198 | I download nel pannello di Sail, con pausa e ripresa dell'operazione di WebView2 e «Salva con nome» |
| `rules.rs` | 66 | Le liste dell'adblock come motori di Brave, tenuti su disco |
| `dialogs.rs` | 201 | Le domande di Sail nei task dialog di Windows, con le sue parole; «Salva con nome» |
| `overlays.rs` | 288 | Le finestre sopra la pagina (proprietario, niente bordo di Windows 11) e l'anteprima delle schede, una finestra «layered» disegnata da Sail |
| `instance.rs` | 105 | Una Sail per cartella di dati: un secondo avvio passa gli argomenti a quella aperta (`WM_COPYDATA`) |
| `claude.rs` | 82 | La porta per Claude: non ancora (fase 4 di [`PIANO-CLAUDE.md`](PIANO-CLAUDE.md)) |
| `passwords.rs` | 106 | Le password nella Gestione credenziali di Windows |
| `system.rs` | 233 | Memoria, tema scuro, Cestino, «Informazioni», ora locale, browser predefinito, il sito come app nel menu Start, le parole del sistema |
| `files.rs` | 126 | `%APPDATA%`, i dati di Chrome, Edge e Arc, Esplora file, Blocco note, curl e tar di Windows, il «Mark of the Web» |
| `hotkey.rs` | 66 | Ctrl+Maiusc+Spazio da ogni programma (`RegisterHotKey`) |
| `processes.rs` | 67 | La memoria di Sail e dei processi di WebView2, con il loro tipo |
| `images.rs` | 50 | Le immagini con il crate `image`, anche le foto delle anteprime |
| `later.rs` | 38 | Fare una cosa un attimo dopo (un timer di Windows): le finestre di dialogo, le risposte che l'app aspetta fuori dal suo aggiornamento |
| `keys.rs` | 17 | Le scorciatoie come le scrive Windows, e i tasti dei browser di Windows (F5, Alt+frecce) |

**`crates/sail/src` — l'app**

| File | Righe | Cosa fa |
|---|---|---|
| `main.rs` | 109 | L'avvio: globali, sessione, link da altre app, menu |
| `library.rs` | 462 | Quello che tutte le finestre condividono: preferiti (con nome e icona propri), sessione, finestre aperte, aprire indirizzi |
| `settings.rs` | 309 | Le preferenze in `settings.json` |
| `settings_window.rs` | 1.995 | La finestra delle impostazioni (⌘,): sette pagine a blocchi |
| `menus.rs` | 225 | La barra dei menu e le scorciatoie (`secondary-`: ⌘ sul Mac, Ctrl su Windows) |
| `paths.rs` | 29 | La cartella dei dati (dentro `platform::files::data_home`), o `SAIL_DATA_DIR` |
| `style.rs` | 310 | Colori, misure, temi, vetro, schede rialzate |
| `motion.rs` | 65 | Molle e animazioni brevi |
| `selectable.rs` | 305 | Il testo che si seleziona col mouse e si copia con ⌘C, con i suoi colori (la selezione di gpui-base; punto 4.10) |
| `widgets.rs` | 139 | Pezzi comuni: icone, icone dei siti, pulsanti a icona, suggerimenti, le etichette dei tasti come le scrive il sistema (`keys`) |
| `overlay.rs` | 123 | Aprire una finestra GPUI sopra la pagina (`open_over`), la vista nativa di una finestra (`ns_view`) |
| `palette.rs` | 932 | La barra dei comandi (⌘T, ⌘L): indirizzi, ricerca, schede, cronologia, segnalibri, attività, note, comandi, lanciatore |
| `find.rs` | 196 | La ricerca nella pagina (⌘F) |
| `peek.rs` | 217 | Il Peek: un link aperto con ⌥ in una carta sopra la pagina |
| `popover.rs` | 512 | I pannelli piccoli: sezioni e conteggio dell'adblock |
| `services.rs` | 213 | Cronologia e icone dei siti condivise |
| `adblock.rs` | 205 | Le regole di blocco pronte per ogni pagina, scaricate e ricompilate in sottofondo |
| `downloads.rs` | 326 | I download condivisi, in corso e recenti; le risposte di WebKit lette al giro dopo |
| `extensions.rs` | 353 | Le estensioni installate: caricamento, Web Store, aggiornamenti, accendere e spegnere, rimuovere, avvisi |
| `archive.rs` | 56 | Le schede archiviate |
| `bookmarks.rs` | 171 | I segnalibri, in cartelle |
| `day.rs` | 360 | La giornata condivisa: attività, tempo per sito, concentrazione |
| `notes.rs` | 87 | Le note, file Markdown in `notes/` |
| `clock.rs` | 138 | L'ora locale e i nomi italiani di giorni e mesi |
| `sky.rs` | 138 | I cieli della nuova scheda |
| `backdrop.rs` | 123 | Lo sfondo della nuova scheda: cielo, dipinto, niente, immagine propria |
| `frost.rs` | 221 | Il vetro sfocato della nuova scheda |
| `thumbs.rs` | 61 | Le miniature degli sfondi per le impostazioni |
| `stats.rs` | 75 | Le pubblicità bloccate oggi |
| `sites.rs` | 39 | Zoom e permessi dei siti, condivisi |
| `import.rs` | 59 | Importare da Chrome e da Arc |
| `memory_log.rs` | 322 | Il registro della memoria ogni 15 minuti |
| `debug.rs` | 42 | I comandi di prova senza mouse (`SAIL_DEBUG`) |
| `claude/mod.rs` | 367 | Claude in Sail: lo stato del collegamento, le sessioni, le chiamate in corso, «Ferma» e «Riprendi», ogni chiamata passata alla finestra con lo spazio Claude |
| `claude/bridge.rs` | 178 | `sail --mcp`, il ponte che Claude avvia: risponde da solo all'avvio e alla lista degli strumenti, passa le chiamate alla Sail aperta, la apre se è chiusa |
| `claude/server.rs` | 122 | La porta di Sail per i ponti: un filo che aspetta, uno che legge e uno che scrive per ogni ponte |
| `claude/setup.rs` | 296 | Claude Code informato di Sail (`claude mcp add`, la riga in `CLAUDE.md`, la chat dell'app Claude) e poi dimenticato |
| `browser/claude.rs` | 725 | Lo spazio Claude in una finestra, gli strumenti, le pagine aperte da Claude, le schede prestate |
| `browser/mod.rs` | 3.659 | Una finestra del browser: stato, schede, eventi delle pagine, azioni, comandi di prova (`debug_command`) |
| `browser/view.rs` | 1.716 | Il disegno della finestra: barra laterale, pannello della pagina, barra in alto |
| `browser/compact.rs` | 273 | La barra laterale compatta (solo icone) |
| `browser/arc.rs` | 289 | Anteprima delle schede, barra dal bordo, siti più visitati |
| `browser/folders.rs` | 146 | Cartelle di schede in uno spazio |
| `browser/tools.rs` | 337 | Quello che una finestra fa alle pagine oltre a mostrarle: ⌘1…9, ricarica senza cache, suono, fotocamera, duplicati, PDF, condivisione… |
| `browser/interface.rs` | 143 | Lettura semplificata, traduzione, Boost, app nel Dock |
| `browser/start.rs` | 518 | La nuova scheda: cielo, nome, ora, ricerca, siti, gettoni |
| `browser/start_cards.rs` | 261 | Le quattro schede del giorno sulla nuova scheda |
| `browser/start_favorites.rs` | 213 | I preferiti sulla nuova scheda, sei per pagina |
| `browser/add_site.rs` | 424 | La finestrella per aggiungere o cambiare un preferito |
| `browser/theme_panel.rs` | 957 | La tavolozza del tema |
| `browser/vault.rs` | 401 | La finestra di vetro con Estensioni e Password |
| `browser/day_panel.rs` | 1.386 | I pannelli della giornata: attività, note, tempo, segnalibri |
| `browser/note_page.rs` | 671 | Le note scritte formattate sul posto |
| `browser/bookmarks_panel.rs` | 296 | Il pannello dei segnalibri |
| `browser/devtools.rs` | 2.026 | Gli strumenti per sviluppatori: telaio, Console, Rete di base |
| `browser/devtools/elements.rs`, `elements/detail.rs` | 2.765 | Elementi: albero e dettaglio dell'elemento in sette schede |
| `browser/devtools/console.rs` | 342 | La console come quella di Chrome |
| `browser/devtools/network.rs` | 1.383 | La rete in pieno |
| `browser/devtools/sources.rs` | 805 | Le sorgenti |
| `browser/devtools/performance.rs` | 461 | Prestazioni e monitor dal vivo |
| `browser/devtools/application.rs` | 1.165 | Applicazione: storage, cookie, IndexedDB, cache, service worker, manifest |
| `browser/devtools/security.rs` | 360 | Sicurezza: certificati, contenuti misti, intestazioni |
| `browser/devtools/audit.rs` | 240 | I controlli: accessibilità, SEO, buone pratiche |
| `browser/devtools/device.rs` | 654 | Vista dispositivo e resa della pagina |

In tutto circa 47.400 righe: 4.300 in `core`, 1.200 in `web`, 6.900 in `macos`, 4.700 in `windows`, 30.400 in `sail`.

### 3.4 Gli altri file

| Percorso | Contenuto |
|---|---|
| `assets/Info.plist` | L'`Info.plist` dell'app: versione e build messe da `install.sh`, gli schemi `http`/`https`, le pagine HTML, le descrizioni d'uso di fotocamera, microfono e posizione |
| `assets/brand/` | `sail-icon.svg` (l'icona) e `Sail.icns` |
| `assets/sky/` | I quattro cieli in ASCII (`morning`, `noon`, `sunset`, `night`, 2000×1125) e in `paintings/` i dipinti di base |
| `scripts/install.sh` | Compila in release e installa o aggiorna `/Applications/Sail.app`, senza cancellare nulla |
| `scripts/release-macos.sh` | La versione per gli altri Mac: compila, mette insieme Sail.app in una cartella temporanea (così Spotlight non vede una seconda Sail) e fa `dist/Sail-macos.zip` |
| `scripts/install-macos.sh` | Il comando per i Mac, con `curl … \| bash`: Apple Silicon e macOS 13, scarica lo zip dell'ultima release, chiude solo la Sail installata, la sostituisce file per file senza cancellare nulla, la registra e la apre. Per le prove: `SAIL_ZIP`, `SAIL_APP`, `SAIL_NO_OPEN=1` |
| `scripts/windows/release.ps1`, `install.ps1` | Lo stesso per Windows (punto 3.6) |
| `README.md`, `docs/README.it.md`, `assets/readme/` | Il README in inglese e in italiano, con i banner animati (chiaro e scuro) |
| `scripts/make-signing-identity.sh` | Crea «Sail Local», un certificato di firma del Mac, così i permessi di macOS restano fra un'installazione e l'altra (chiede la password del portachiavi: lo lancia l'autore) |
| `scripts/window-shot.sh` | Foto della sola finestra di Sail |
| `scripts/memory-bench.sh`, `scripts/memory.swift` | Misure della memoria (punto 4.2) |
| `scripts/render-icon.swift` | Ridisegna l'icona dall'SVG |
| `scripts/weave-sky.swift` | Tesse i cieli in ASCII dai dipinti |
| `scripts/update-twitch.sh` | Prende l'ultima versione dello script per le pubblicità di Twitch |
| `scripts/windows/vm.sh`, `vm-sync.ps1` | La versione per Windows dal Mac: copia il codice nella macchina virtuale Windows e ci lancia un comando (punto 3.6) |
| `docs/` | Questo documento e i tre piani (aspetto, strumenti, Windows) |

### 3.5 Dove tiene i dati

In `~/Library/Application Support/Sail`, oppure nella cartella indicata da **`SAIL_DATA_DIR`** (`paths.rs`). Ci sono:

| File o cartella | Cosa contiene |
|---|---|
| `settings.json` | Tutte le preferenze (`settings.rs`): motore di ricerca, tema, vetro, sonno delle schede, sfondo della nuova scheda, cartella dei download, estensioni spente, profilo di WebKit… |
| `session.json` | Preferiti in comune e, per ogni finestra, spazi, schede (con lo stato di WebKit in base64), scelte e posizione |
| `history.sqlite` | La cronologia (con `-wal` e `-shm`) |
| `sites.json` | Zoom e permessi ricordati per sito |
| `downloads.json` | Gli ultimi download |
| `bookmarks.json`, `activities.json`, `site-time.json`, `archive.json`, `stats.json` | Segnalibri, attività, tempo per sito, schede archiviate, pubblicità bloccate oggi |
| `notes/` | Le note, un file Markdown ciascuna |
| `adblock/` | Le liste scaricate e `state.json` (cosa è compilato) |
| `favicons/` | Le icone dei siti, PNG di 64 pixel |
| `favorite-icons/` | Le icone proprie dei preferiti |
| `app-icons/` | Le icone delle app (browser da importare) |
| `backgrounds/` | L'immagine scelta per la nuova scheda |
| `boosts/` | CSS e JS propri per sito |
| `extensions/` | Le estensioni, una cartella ciascuna, con il nome uguale all'id del Chrome Web Store (dentro: `.sail-granted` con i permessi concessi, `sail-compat.js` e `sail-background.js` aggiunti da Sail) |
| `NativeMessagingHosts/` | Se c'è, i manifest delle app per il native messaging registrati per Sail |
| `native-refused` | I programmi delle app che macOS non lascia avviare a Sail |
| `memory/` | Il registro della memoria (`memory-log.csv` e un `jsonl` al giorno) |
| `debug-commands` | Solo con `SAIL_DEBUG`: i comandi di prova |
| `claude-code/` | Solo in una Sail di prova: la registrazione per Claude e la riga di `CLAUDE.md`, al posto di quelle vere (punto 4.12) |

Cookie, accessi e dati dei siti non stanno qui: sono di WebKit (sotto). Nemmeno la porta per Claude: è un socket nella cartella temporanea dell'utente (punto 4.12).

Cookie, accessi e dati dei siti sono di WebKit, in un **profilo** (`WKWebsiteDataStore` con un identificatore, macOS 14+). L'identificatore, un UUID, sta in `settings.json` (`profile`) e nasce al primo avvio. La cartella è `~/Library/WebKit/<app>/WebsiteDataStore/<profile>`: `com.manuelmezzanotte.sail` per l'app installata, `sail` per la versione di sviluppo, quindi le due hanno accessi separati.

**Gli accessi vengono da Nook.** Il 23 novembre, su richiesta dell'autore, il profilo di Nook (`a96ee16d-25d8-46ab-962a-eb7fc33367df`, in `~/Library/WebKit/com.gstudios.nook/WebsiteDataStore/`) è stato copiato con le due app chiuse in quello di Sail, con lo stesso identificatore. Sono stati copiati cookie, localStorage e IndexedDB, 25 MB, senza `NetworkCache` e `MediaCache` (628 MB di sola cache). Nook non è stato toccato; il vecchio archivio predefinito di Sail resta su disco, inutilizzato. Le password di Nook non passano, perché stanno nel Portachiavi.

### 3.6 Compilare, provare, installare

```bash
cargo build -p sail                                  # compila la versione di sviluppo
cargo test --workspace                               # tutti i test (172 al 1° dicembre: 115 core, 8 web, 16 macos, 33 sail)
scripts/release-macos.sh                             # la versione per gli altri Mac, in dist/Sail-macos.zip
cargo clippy --workspace --all-targets               # controlli, devono essere puliti
scripts/install.sh                                   # compila in release e aggiorna /Applications/Sail.app
SAIL_DATA_DIR=<cartella> SAIL_DEBUG=1 ./target/debug/sail   # una Sail di prova, con dati a parte
cargo run -p sail-core --example convert --release -- lista.txt   # misura una lista dell'adblock
scripts/windows/vm.sh cargo build -p sail                         # copia il codice nella macchina virtuale Windows e ci compila Sail
scripts/windows/vm.sh try https://example.com                      # la Sail di prova sulla scrivania della macchina virtuale
scripts/windows/vm.sh input "click 1650 1200" "key ctrl+t"         # clic, tasti, spostamenti sulla scrivania; shot foto.png, windows, log, do, stop
scripts/windows/vm.sh again https://example.com                    # un secondo avvio della Sail di prova: quella aperta prende l'indirizzo
scripts/windows/vm.sh serve                                        # le pagine di prova su http://localhost:8123/ (download lento, accesso, video)
scripts/windows/vm.sh release                                      # la versione per i PC (x64), impacchettata in dist/Sail-windows-x64.zip
```

**Sail sul PC Windows.** `scripts/windows/release.ps1` (lanciato da `vm.sh release`) compila in release per x64 con il runtime C dentro `sail.exe` (`.cargo/config.toml`; il caricatore di WebView2 è già dentro) e fa `dist/Sail-windows-x64.zip`. `scripts/windows/install.ps1` lo scarica, chiude solo la Sail installata, la mette in `%LOCALAPPDATA%\Programs\Sail`, crea il collegamento nel menu Start, registra Sail fra i browser e per `sail://` (solo per l'utente) e la avvia; rilanciarlo aggiorna. Il comando da incollare in PowerShell è `irm https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install.ps1 | iex`.

**Le versioni su GitHub.** Dal 29 novembre la repo è pubblica e ogni versione è una release con quattro file: i due zip e i due script d'installazione. I comandi puntano a `releases/latest/download/…`, quindi prendono sempre l'ultima:

```bash
curl -fsSL https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install-macos.sh | bash   # Mac
irm https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install.ps1 | iex                 # Windows, in PowerShell
```

Per farne una nuova: alzare `version` in `Cargo.toml`, poi `scripts/release-macos.sh` e `scripts/windows/vm.sh release`, poi `gh release create vX.Y.Z --target develop --title "Sail X.Y.Z" --notes-file <note> dist/Sail-macos.zip dist/Sail-windows-x64.zip scripts/install-macos.sh scripts/windows/install.ps1`. **Mai come «pre-release»:** `latest/download` le salta. Il push e la release li chiede l'autore.

**Windows dal Mac.** Dal 28 novembre notte c'è una macchina virtuale Windows 11 ARM sul Mac dell'autore (app VMPal, «Windows VM 1», 6 CPU, 12 GB), con Rust 1.100 (anche il target `x86_64-pc-windows-msvc` per il PC dell'autore), Git e Visual Studio Build Tools 2026. Si entra con `ssh sailvm` (chiave `~/.ssh/id_ed25519_sailvm`, impronta fissata in `~/.ssh/known_hosts_sailvm`, indirizzo 192.168.128.4), la shell è PowerShell 5.1 e il codice sta in `C:\src\Sail`. `scripts/windows/vm.sh` copia l'albero (con le date dei file, così cargo ricompila solo quello che cambia; i file tolti sul Mac spariscono anche lì, la cartella `target` mai) e lancia il comando; `--no-sync` lo lancia senza copiare. La grafica di VMPal non ha Direct3D: Windows disegna in software (WARP), quindi le prove di velocità e di video vanno sul PC. Tempi misurati: i test di `core` da zero 53 secondi, dopo una modifica 4.

**La cartella `target`** cresce con le compilazioni: il 28 novembre aveva 21 GB di versioni vecchie. Su richiesta dell'autore si svuota con `cargo clean`, poi si ricompila. È tutta roba che si rigenera. Fuori da `cargo clean`, niente cancellazioni ricorsive senza chiedere.

#### Le prove in una Sail di prova

L'autore usa la Sail installata, quindi **una prova non deve mai toccare i suoi dati**:
- si usa sempre `SAIL_DATA_DIR`, con una cartella nuova (per esempio nella cartella temporanea della sessione);
- la versione di sviluppo si chiama `sail`, quella installata `com.manuelmezzanotte.sail`, quindi i profili di WebKit sono già separati;
- la Sail di prova si ferma **per PID**, mai con `pkill` su nomi generici.

**Guardare senza mouse:**
- **`SAIL_DEBUG=1`:** scrive nel terminale gli eventi delle pagine e i comandi eseguiti.
- **`debug-commands`:** con `SAIL_DEBUG`, ogni riga scritta nel file `debug-commands` della cartella dati gira nella finestra davanti, e il file si svuota. Comandi (`browser/mod.rs`, `debug_command`):
  - **pagine e schede:** `open <url>`, `load <url>`, `blank`, `split`, `peek <url>`, `private`, `folder`, `color #rrggbb`, `sleep-others`, `pip`, `toggle-sidebar`, `downloads`;
  - **barra dei comandi:** `palette`, `close-palette`, `launcher`;
  - **nuova scheda:** `backdrop sky|painting|none|image|<percorso>`, `sky`, `home-page <n>`, `fav-edit <n>`;
  - **temi:** `theme-panel`, `theme-ready <n>`, `theme-knob <n> <valore>`;
  - **PiP:** `pip` (come ⌘⇧P), `pip-do …` (la finestra del PiP di Sail: pulsanti, linee, clic e trascinamenti finti, misura, disegno; punto 4.3), `float-back` e `float-close` (i messaggi dei suoi pulsanti), `tab <n>` (la scheda n della barra, da 0), `js <codice>` (codice nella pagina in vista, risultato nel log), `pip-dump` (le finestre del PiP di sistema, i loro limiti e i metodi delle classi private, nel log);
  - **Claude:** `claude on|off` (il collegamento, come l'interruttore delle impostazioni), `claude-space` (lo spazio Claude, come dal menu degli spazi);
  - **clic vero:** `page-click <x> <y>` (il mouse vero sulla pagina in vista, ai suoi pixel CSS: per quello che una pagina permette solo all'utente, come il pannello dei file);
  - **selezione:** `window-drag <x1> <y1> <x2> <y2>` (un trascinamento del mouse vero sulla finestra di Sail, in punti dall'alto a sinistra), `selected-text` (il testo selezionato nel log; punto 4.10). Servono con la finestra di prova davanti: GPUI non disegna una finestra coperta;
  - **download:** `downloads-state` (l'elenco nel log), `download-pause N`, `download-resume N`, `download-cancel N` (i pulsanti della riga N, da 0; punto 4.5);
  - **finestre e impostazioni:** `vault extensions|passwords`, `settings aspetto|nuova|generale|schede|privacy|password|estensioni|info`, `ext-options <id>`;
  - **password:** `password-offer <sito> <nome> <password>` (il riquadro «Salvare la password?»), `password-answer save|later|never`, `passwords-open` (apre le password senza Touch ID, solo in una prova);
  - **giornata:** `activity <testo>`, `compose <testo>`, `note [file.md]`, `note-edit <n>`, `time-week on|off`, `focus <minuti>`;
  - **strumenti:** `devtools <scheda o codice>`, `inspect <x> <y>`, e molti sotto-comandi (punto 4.10);
  - **qualsiasi azione dei menu:** `action sail::NomeAzione`, per esempio `action sail::ShowInspector`, che apre e chiude gli strumenti.
- **`SAIL_DEBUG_SWITCH=4`:** passa alla scheda successiva dopo 4 secondi, e di nuovo dopo altri 4. Serve per i video.
- **`SAIL_SKY=morning|noon|sunset|night`:** forza un cielo.
- **`SAIL_PAGE_CORNERS=frame|view|none`:** dove si arrotondano gli angoli della pagina.
- **`SAIL_MEMORY_LOG_SECONDS`:** l'intervallo del registro della memoria.
- **Gli indirizzi sulla riga di comando** si aprono in schede nuove; gli argomenti che iniziano con `-` sono ignorati.

**Le foto:**
- Solo della finestra di Sail di prova, mai di zone dello schermo, perché si catturerebbero le finestre private dell'autore.
- `scripts/window-shot.sh foto.png` fotografa la finestra di Sail. A volte sbaglia finestra, per esempio con la finestra delle impostazioni aperta. In quel caso si cerca il numero con `CGWindowListCopyWindowInfo` filtrando per PID e si usa `screencapture -x -o -l <numero>`; nella sessione del 28 novembre un piccolo programma Swift fotografava così ogni finestra del processo di prova.
- **La finestra deve essere visibile.** Coperta o su un'altra scrivania, macOS non la fa ridisegnare: le foto vengono vecchie o vuote, e un video di prova finisce nel PiP sullo schermo dell'autore. Il vetro di macOS nelle foto viene nero: si giudica a occhio.
- **I campi di GPUI** non si riempiono con il controllo delle app sullo sfondo. Per scrivere si usano i comandi di prova (`compose`, `note-edit`, `dom-write`…).

**Mai nelle prove:**
- Touch ID: «Mostra le password» in una prova chiede davvero a macOS, sullo schermo dell'autore; si usa `passwords-open`;
- `copy()` nella console degli strumenti (scrive negli appunti veri);
- un suono (i video di prova sono muti);
- un download o un'installazione da internet senza il permesso dell'autore;
- un clic su «Accetta» nei banner dei cookie: in un profilo di prova si sceglie «Rifiuta tutto».

### 3.7 L'app installata

`scripts/install.sh`:
- compila in modalità release;
- scrive `/Applications/Sail.app` (`Info.plist` da `assets/`, con la versione dal `Cargo.toml` e il numero di build dal numero di commit), l'icona e il programma;
- firma con il certificato «Sail Local» se c'è (`scripts/make-signing-identity.sh`), altrimenti in locale (`codesign --sign -`), e avvisa Launch Services.

Lo script **non cancella mai nulla**: ogni file viene scritto accanto al vecchio e poi rinominato sopra, quindi una Sail aperta continua a funzionare fino alla riapertura. L'icona (una barca a vela su blu notte) si ridisegna da `assets/brand/sail-icon.svg` con `scripts/render-icon.swift` e `iconutil`.

---

## 4. Come funziona, area per area

Il dettaglio di ogni parte, con le trappole già incontrate. I titoli corrispondono alle aree del codice (punto 3.3).

### 4.1 La finestra e le pagine

#### Come sta una pagina dentro la finestra

GPUI disegna tutta la finestra in un suo `NSView` (con uno strato Metal). Sail prende quel `NSView` da `raw-window-handle` (`RawWindowHandle::AppKit`, campo `ns_view`) e ci aggiunge sopra, come sottovista, **una `WKWebView` per scheda**. Conseguenze da sapere:

- **La pagina sta sempre sopra a ciò che disegna GPUI.** GPUI non può disegnare nulla sopra una pagina. Quello che deve stare sopra è una finestra a parte (vedi «Le sovrimpressioni»); il resto (schede, download, video agganciato) sta nella barra laterale, fuori dall'area della pagina.
- **La posizione:** GPUI disegna un `canvas` dove va la pagina; nel suo `prepaint` riceve il rettangolo e chiama `WebView::set_frame`. Le coordinate di GPUI partono dall'alto, quelle di AppKit dal basso se la vista non è «flipped»: `set_frame` lo controlla con `isFlipped` e ricorda l'ultimo rettangolo per non toccare la vista se non cambia.
- **Una sola pagina visibile:** le altre sono nascoste con `setHidden`, così WebKit le rallenta.
- **Gli angoli arrotondati (10 punti) stanno su una vista contenitore** (`PageFrame`), che contiene la `WKWebView`; è il contenitore che si sposta e si nasconde. Arrotondare lo strato della `WKWebView` stessa costringe macOS a disegnarla fuori schermo, e lì il video protetto da DRM diventa nero. Netflix mostrava circa un minuto e mezzo (i segmenti iniziali non cifrati) e poi solo l'audio. Nook fa lo stesso, e lo scrive nel suo codice. Per confrontare c'è `SAIL_PAGE_CORNERS`: `frame` (di serie), `view` (il modo vecchio) o `none` (niente angoli), per esempio `open -a Sail --env SAIL_PAGE_CORNERS=none`. La correzione va confermata dall'autore su Netflix.
- **I clic:** GPUI non ridefinisce `hitTest`, quindi i clic sulla pagina arrivano alla `WKWebView` da soli. La sottoclasse `PageView` (in `mac.rs`) può invece lasciarli passare a GPUI (`set_passthrough`): serve al video agganciato.
- **Prove con la finestra nascosta:** se l'autore sta usando un'altra app o un'altra scrivania, una Sail di prova parte con la finestra non «in vista». Un video di prova va allora subito nel PiP di sistema, sullo schermo dell'autore, e le foto della finestra danno immagini vecchie o vuote. Prima di provare video o aspetto, controllare che la finestra sia davvero visibile.
- **La tastiera:** il primo risponditore di AppKit decide chi riceve le lettere. Quando si va in un campo di GPUI (la ricerca nella pagina, il nome di uno spazio) Sail chiama `focus_host` (rende primo risponditore la vista di GPUI); quando si va sulla pagina chiama `WebView::focus`. Un clic nella pagina viene segnalato dallo script (`focus`) e Sail riprende il fuoco di GPUI sul browser, altrimenti ⌘A o ⌘C finirebbero in un campo.
- **Il fuoco di GPUI all'apertura:** scorciatoie e voci di menu agiscono su ciò che ha il fuoco di GPUI. Una finestra appena aperta lo dà subito al browser (`focus_page` in `Browser::new`): prima, con una scheda ripristinata dalla sessione, ⌘T e i menu restavano spenti fino al primo clic.
- **Le scorciatoie:** GPUI vede i tasti con ⌘ prima di WebKit (`performKeyEquivalent`), quindi ⌘T, ⌘L e le altre funzionano anche con la pagina attiva. Copia, Incolla, Taglia e Seleziona tutto del menu Modifica sono «azioni del sistema» (`OsAction`): AppKit le manda al primo risponditore, quindi alla pagina quando è lei ad avere la tastiera.

#### Le sovrimpressioni

Sopra la pagina viva stanno quattro cose, ognuna nel modo che ha funzionato:
- **La barra comandi** (⌘T, ⌘L, un clic sull'indirizzo nella barra laterale): una **finestra GPUI figlia** di quella di Sail (`overlay.rs`, `macos/src/overlays.rs`).
  - È una finestra `PopUp` trasparente, grande quanto il pannello della pagina. `attach_overlay` la aggancia con `addChildWindow`: le toglie titolo, pallini e ombra e le dà il livello della finestra madre. Così si muove con lei, non copre le altre app e non segue l'utente sulle altre scrivanie.
  - Il `Root` di gpui-component, attraverso il tema, dipinge lo sfondo: alla sovrimpressione va dato uno sfondo trasparente (`Root::new(…).bg(transparent_black())`), altrimenti la pagina non si vede.
  - Per ricevere i tasti la finestra figlia deve diventare quella attiva e la sua vista GPUI il primo risponditore (`makeKeyWindow`, `makeFirstResponder`): senza, le lettere non arrivano al campo.
  - Viene creata mentre il browser è in aggiornamento, quindi non può leggere il browser: le schede aperte le vengono passate all'apertura (`palette_tabs`).
  - Si chiude con Esc, con un clic sul velo scuro o quando perde il primo piano, per esempio con un clic nella barra laterale, che arriva alla barra laterale. Le righe: aprire ciò che si è scritto (indirizzo o ricerca), le schede aperte, la cronologia, i comandi di Sail (`palette::Command`). Le frecce scelgono, Invio esegue.
- **La ricerca nella pagina** (⌘F, ⌘G, ⌘⇧G): una **striscia in cima al pannello della pagina** (`find.rs`), come il banner di Safari, che abbassa la pagina di 44 punti.
  - Prima era una piccola finestra figlia come la barra comandi, ma GPUI la disegnava solo all'apertura: i fotogrammi successivi venivano calcolati e non arrivavano sullo schermo.
  - Il motivo più probabile: con un display link Metal attivo GPUI scarta i fotogrammi disegnati fuori dal suo battito, e la finestra si crede già aggiornata. Non è stato chiarito fino in fondo. Nella finestra di Sail la tastiera resta comunque dov'è, e ⌘G funziona sempre.
  - WebKit trova, seleziona ed evidenzia (`findString`); il numero dei risultati lo conta uno script sul testo visibile (`count_matches`). Scrivendo, la ricerca riparte dall'inizio; Invio e ⇧Invio vanno avanti e indietro.
- **L'indirizzo del link sotto il puntatore:** una piccola finestra **nativa** (`StatusBubble`) in basso a sinistra della pagina, che lascia passare i clic. Lo script riferisce `hover <url>` solo quando il link cambia.
- **I menu del clic destro** (schede, preferiti, spazi, download): **menu nativi di macOS** (`NativeMenu` di gpui-component), che escono dalla finestra e stanno sopra la pagina. Ogni voce è un'azione con il suo oggetto (`CloseTabById(id)` e simili). Prima di mostrarli Sail dà il fuoco di GPUI al browser, perché l'azione scelta parte da lì.

**Quando la pagina è «in vista»:** la finestra perde il primo piano quando lo prende la sua barra comandi. Sail aspetta 60 ms prima di decidere (`schedule_in_view`) e conta come in vista anche la barra comandi attiva. Senza, aprire la barra manderebbe nel PiP il video che si sta guardando.

#### Cosa sente Sail dalle pagine

Ogni scheda ha un oggetto delegato (`Delegate` in `mac.rs`, classe Objective‑C `SailWebViewDelegate`) che riceve da WebKit e trasforma tutto in `WebEvent`, mandati in un canale che la finestra legge:
- **osservazione** (KVO) di `title`, `URL`, `loading`, `canGoBack`, `canGoForward` → `Changed`;
- **navigazione:** inizio, conferma (`didCommit`, che segna anche che la vista ha mostrato almeno una pagina), fine ed errori;
- **⌘‑clic su un link** → `OpenTab` (la navigazione viene annullata);
- **nuove finestre** (`target="_blank"`, `window.open`) → `NewPage` (vedi «Le pagine aperte da altre pagine»);
- **download** (vedi sotto);
- **finestre di dialogo e permessi** → `Attention`, `Permission` (vedi «Le finestre di dialogo delle pagine»);
- **`window.close()`** di una pagina aperta da un'altra → `CloseRequested`; **processo della pagina caduto** → `Crashed`, e Sail la ricarica;
- **messaggi dello script** della pagina: `media …`, `icon …`, `focus`.

Lo script (`scripts::PAGE`) gira all'inizio di ogni documento del frame principale, in un **content world chiamato «Sail»**: la pagina condivide il DOM ma non vede le funzioni di Sail e non può mandare messaggi al suo gestore. Riferisce:
- `media <guardato> <pip> <audio> <in riproduzione>`, quando cambia e, mentre qualcosa va, ogni 4 secondi; un documento che se ne va dice «niente» (`pagehide`). «Guardato» vuol dire un video in riproduzione, con audio, più largo che alto e non in loop: i feed muti, i reel e gli sfondi animati non contano;
- `icon-png <base64>`: l'icona della pagina disegnata dalla pagina stessa, in un PNG di 64 pixel (sotto, «Le icone dei siti»); `icon <url>`, l'indirizzo, solo se non si è potuta disegnare;
- `focus` a ogni clic.

#### Le pagine aperte da altre pagine

`target="_blank"` e `window.open` ricevono una **vista vera**, creata dentro la chiamata di WebKit con la configurazione che WebKit passa (`WebView::build`). Così la pagina nuova e quella che l'ha aperta si conoscono (`window.opener`). È quello che serve agli accessi in finestrella, come «Accedi con Google» in modalità popup e i pagamenti PayPal: rispondono alla pagina di partenza con `postMessage` e poi si chiudono. Prima Sail apriva una scheda slegata e quei flussi si rompevano.

Le cose da sapere:
- **Identificativi:** la vista nasce prima che la finestra ne sappia qualcosa, quindi l'identificativo delle schede viene da un contatore comune (`sail_core::new_tab_id`). Gli spazi tengono il contatore della finestra.
- **Controller dei contenuti:** la configurazione passata da WebKit porta il controller della pagina di partenza, dove il gestore «sail» è già registrato. Registrarne un secondo con lo stesso nome farebbe chiudere l'app, quindi ogni pagina riceve un `WKUserContentController` suo.
- **La scheda:** finisce in cima allo spazio della pagina di partenza (`Tab::opener`). Quando si chiude, con `window.close()` o a mano, Sail torna alla pagina di partenza.

#### Le finestre di dialogo delle pagine

Tutte usano finestre native di macOS agganciate alla finestra (`macos/src/dialogs.rs`), che stanno sopra la pagina. Hanno l'aspetto scuro anche con il sistema chiaro. Prima di mostrarne una, la pagina manda `Attention` e la sua scheda torna in vista.
- **`alert`, `confirm`, `prompt`:** intitolate «Messaggio da <sito>». Senza queste risposte WebKit annullava: un `confirm` riceveva sempre «no».
- **`<input type="file">`:** il pannello di sistema per scegliere i file (`runOpenPanel`), con selezione multipla e cartelle come chiede la pagina. Nelle schede di Claude solo se l'ha chiesto l'autore con il mouse o un tasto (punto 4.12).
- **Nome e password chiesti dal server** (autenticazione HTTP Basic, Digest o NTLM): una finestra con i due campi. Dopo un tentativo sbagliato dice «Nome utente o password non corretti» e ripropone il nome. Le credenziali valgono per la sessione. Senza questa risposta WebKit rifiutava e quei siti non si aprivano.
- **Attenzione:** l'oggetto della richiesta è un `WKNSURLAuthenticationChallenge`, cioè un `NSProxy` che inoltra i messaggi. Nella versione di sviluppo `objc2` cerca i metodi sulla classe del proxy, non li trova e chiude l'app. Sail chiede l'oggetto vero con `forwardingTargetForSelector:` (`real_challenge`).
- **Fotocamera, microfono, posizione:** WebKit manda `Permission` con una risposta che, se nessuno risponde, rifiuta da sola (`PermissionRequest`).
  - Sail guarda se c'è una scelta ricordata in `sites.json`; se no chiede «<sito> vuole usare …», con la casella «Ricorda la scelta per questo sito».
  - La posizione passa da metodi privati di WebKit (`_webView:requestGeolocationPermissionForOrigin:…` e la variante più vecchia `…ForFrame:…`); senza di loro WebKit rifiuta ogni pagina.
  - Per fotocamera e microfono **macOS chiede prima il suo permesso all'app**, e solo dopo WebKit interpella Sail. Le descrizioni d'uso sono nell'`Info.plist`: senza, macOS chiude l'app quando una pagina accende la fotocamera.

#### Le impostazioni di WebKit

In `configure` (`mac.rs`):
- **PiP e ispettore** sono interruttori privati su macOS: `allowsPictureInPictureMediaPlayback` e `developerExtrasEnabled`, impostati con il key-value coding **solo dopo aver controllato** che esista il metodo `_set…:`. Un nome che WebKit avesse tolto farebbe chiudere l'app.
- **Fullscreen degli elementi:** `setElementFullscreenEnabled:` dove esiste.
- **User agent:** a quello di WebKit si aggiunge `Version/<versione di Safari> Safari/605.1.15`. La versione è letta da `/Applications/Safari.app/Contents/Info.plist`, con ripiego 26.0. Così i siti trattano Sail come Safari (è ciò che fa anche Nook).
- `setInspectable(true)`: le pagine si ispezionano con il Web Inspector di Safari.

#### Zoom, stampa e schede chiuse

- **Zoom per sito:** ⌘+ (o ⌘=), ⌘− e ⌘0 seguono i livelli di Safari (`sites::ZOOM_LEVELS`), dal 50 al 300%.
  - Il livello vale per il sito senza `www.` e sta in `sites.json`; il 100% non viene scritto.
  - Ogni finestra osserva il registro (`SiteStore`), così tutte le pagine dello stesso sito cambiano insieme.
  - Quando non è al 100%, la riga in alto mostra la percentuale; un clic la riporta al 100%.
  - Lo zoom di WebKit è il prodotto di due fattori: quello del sito e quello del video agganciato (`set_site_zoom`, `set_dock_scale`).
- **Stampa (⌘P):** `printOperationWithPrintInfo`, come finestra agganciata. La vista di stampa di WebKit nasce senza dimensioni e stamperebbe pagine bianche: Sail le dà quelle della pagina.
- **Riapri scheda chiusa (⌘⇧T):** ogni finestra ricorda le ultime 25 schede chiuse, con la loro cronologia, e le riapre nel loro spazio.
- **Ripristino di macOS spento:** le finestre di Sail non sono «restorable» (`opt_out_of_restoration`). Sail riapre già da sola la sua sessione; dopo una chiusura improvvisa macOS chiedeva anche lui di riaprire le finestre.

#### Finestre

Sail può avere più finestre: File → Nuova finestra (⌘N), oppure il clic destro sull'icona nel Dock. Ogni finestra ha **i suoi spazi e le sue schede**; **i preferiti sono in comune**, scelta dell'autore del 23 novembre.

- **Il registro comune** (`library.rs`, globale `Library`) tiene l'elenco dei preferiti, ognuno con un suo `FavoriteId`, e le finestre aperte.
- **Le copie dei preferiti:** ogni finestra tiene una sua copia addormentata della pagina di ogni preferito (`Tab::favorite`). Quando un preferito viene aggiunto o tolto in una finestra, l'elenco comune cambia e tutte le finestre lo seguono (`sync_favorites`). Se un preferito naviga altrove, il suo indirizzo comune si aggiorna.
- **Il salvataggio** è unico per tutte le finestre: ogni 3 secondi se qualcosa è cambiato (le finestre segnano `dirty`, il registro lo raccoglie) e all'uscita.
- **La chiusura:** chiudere una finestra (pallino rosso o ⌘⇧W) la toglie dalla sessione, come in Safari. L'ultima finestra invece viene salvata così com'è, perché Sail esce subito dopo. Con nessuna finestra aperta non si scrive nulla.
- **La posizione:** ogni finestra ricorda dove stava (`bounds`) e si riapre lì, anche su un altro schermo. Una finestra nuova senza posizione salvata si apre un po' più in basso e a destra dell'ultima.

#### I link dalle altre app

Quando un'altra app apre un indirizzo in Sail (l'«Accedi» dell'app di Claude, `open -a Sail <url>`), macOS non lo passa come argomento: manda un evento Apple, che AppKit consegna a `application:openURLs:`. Fino al 23 novembre Sail lo ignorava, e si apriva con la sola finestra.
- **Il percorso:** GPUI inoltra gli indirizzi con `on_open_urls`, ma senza il contesto dell'app e, a un avvio da fermo, prima che esistano le finestre. Per questo `main.rs` li mette in un canale, letto solo dopo `open_session`.
- **Dove finiscono:** `library::open_addresses` li apre come schede nuove della finestra in primo piano (`window_stack`; altrimenti l'ultima aperta; altrimenti una finestra nuova). Porta avanti la finestra e l'app e dà la tastiera alla pagina, così la barra degli indirizzi mostra l'indirizzo.
- **Browser predefinito:** come Safari e Chrome, l'`Info.plist` dichiara:
  - gli schemi `http` e `https` (`CFBundleURLTypes`);
  - le pagine `public.html` e `public.xhtml` (`CFBundleDocumentTypes`).

  Così Sail compare in Impostazioni di Sistema → Scrivania e Dock → Browser web predefinito. La scelta resta all'autore: il 23 novembre il predefinito era ancora Safari.
- **I file aperti dal Finder** arrivano dalla stessa strada, come indirizzi `file://`, e `loadRequest` li carica.
- **Come si prova:** serve un'app vera, perché l'evento passa da Launch Services.
  - La versione di sviluppo va in un pacchetto di prova in una cartella temporanea, con identificatore `sail`: è il nome con cui gira la versione di sviluppo, quindi WebKit usa la stessa cartella e in `~/Library` non nasce nulla di nuovo.
  - L'`Info.plist` del pacchetto non dichiara tipi di URL: altrimenti la prova comparirebbe fra i browser del Mac. Per `open -a` non servono.
  - Si lancia con `open -n -a <pacchetto> --env SAIL_DATA_DIR=… <url>`; un secondo `open -a <pacchetto> <url>` manda l'indirizzo all'app già aperta.
  - Alla fine `lsregister -u <pacchetto>` lo toglie da Launch Services.

### 4.2 Schede, spazi e memoria

#### Schede e barra laterale

- **Trascinare le schede** (`on_drag` / `on_drop` di GPUI, `DraggedTab`):
  - lasciata su un'altra scheda ne prende il posto, e quella scende;
  - su un preferito diventa preferito in quel punto, e i preferiti si riordinano per tutte le finestre (`library::move_favorite`);
  - sul pallino di uno spazio, o sulla riga «Nuova scheda», va in cima a quello spazio;
  - nel gruppo dei preferiti, o nella zona «Lascia qui per i preferiti» che compare durante il trascinamento quando non ce ne sono, diventa preferito;
  - un preferito lasciato fra le schede torna una scheda dello spazio.

  Dove atterra lo decide `core::order::landing`, che ha i test. Se si sposta la scheda in vista, la barra laterale la segue nel suo spazio.
- **«Sposta in»** nel menu del clic destro della scheda, con gli altri spazi.
- **La larghezza della barra laterale** si trascina dal bordo destro, fra 236 e 420 punti.
  - Il bordo da prendere è largo 8 punti, dentro la barra laterale: passandoci sopra compare una linea sottile, durante il trascinamento la linea diventa del colore d'accento e il cursore resta quello del ridimensionamento anche sopra la pagina (`set_window_cursor_style` in un `canvas`).
  - Un doppio clic sul bordo torna alla larghezza di partenza, 248 punti (`reset_sidebar_width`).
  - Durante il trascinamento la larghezza vive solo nel browser (`resizing`) e si scrive in `settings.json` al rilascio: le finestre osservano le impostazioni, e riscriverle a ogni movimento sarebbe inutile.
- **Il pulsante della barra laterale** sta dopo i pallini della finestra, a 86 punti dal bordo (`render_sidebar_toggle`): 30 punti, icona da 18. **Compatta la barra** (`panel-left-close`, «Compatta la barra laterale ⌘S») o la riallarga. Le frecce e «Ricarica» stanno a destra nella riga in alto.
- **⌘S, o quel pulsante, compatta la barra laterale** (dal 27 novembre; punto 4.6, «Viste, temi e pannelli»). Prima la nascondeva, e al suo posto c'era una barra sottile in alto. Un video agganciato va nel PiP di Sail, perché nella barra compatta non ci sta.
- **La larghezza della barra compatta** va su una molla (`Browser::width_motion`, con `SpringConfig::step` di GPUI): una molla cambiata a metà riparte da dove si trova, senza scatti, e la pagina si ridimensiona a ogni fotogramma.
- **Il codice della barra nascosta resta, ma non si attiva più.** `Settings::sidebar_hidden` viene rimesso a `false` all'avvio (`settings::init`) e niente lo accende; con lui restano spenti la molla dello scorrimento (`Browser::sidebar_motion`, la «fase» da 0 a 1 con la barra sottile che scendeva dall'alto), la barra che esce dal bordo sinistro (`arc.rs`, `follow_edge`, `Settings::reveal_sidebar_on_edge`) e il ramo «Mostra la barra laterale» di `render_sidebar_toggle`. Si può togliere, quando l'autore lo vuole.
- **Le altre animazioni** (`motion.rs`): le schede, il contenuto di uno spazio e la vista dei download entrano con dissolvenza e scivolamento (`with_animation` di GPUI, 260 ms, ease-out); la barra comandi scende un poco apparendo; la striscia della ricerca si apre verso il basso; il pallino dello spazio attuale cresce su una molla; i pulsanti si scuriscono alla pressione (`active`). GPUI non sa animare il passaggio del mouse (`hover`), che resta istantaneo.
- **Nel campo dell'indirizzo**, a destra:
  - lo zoom della pagina, quando non è al 100%, come in Safari: un clic lo azzera;
  - il pulsante del **PiP a mano**, quando la pagina ha un video in riproduzione: acceso mentre il video è nel PiP;
  - il pulsante delle **impostazioni del sito** (`show_site_menu`), un menu di macOS: l'adblock del sito, fotocamera, microfono e posizione (chiedi, consenti, blocca), lo zoom, il PiP, «Copia indirizzo», «Cancella cookie e dati del sito» (`system::clear_site_data`, i record di WebKit con il nome del sito) e «Impostazioni dei siti…».
- **I download nella barra laterale:** la freccia in basso non apre più un riquadro sopra le schede, ma cambia il contenuto della barra laterale, come in Zen e Arc: in alto il titolo con la freccia per tornare alle schede e «Apri cartella», poi gli ultimi 60 download.
- **Il cursore a manina** su tutto ciò che si clicca. GPUI rimette il cursore solo quando cambia quello che ha scelto lui, mentre le pagine di WebKit lo cambiano da sole, a volte in ritardo: tornando dalla pagina su un pulsante restava la freccia della pagina. Ora a ogni movimento del mouse fuori dalle pagine Sail ricostruisce i rettangoli del cursore della finestra (`webkit::refresh_cursor`, `invalidateCursorRectsForView`), e lo rifà 150 ms dopo l'ultimo movimento, quando l'ultimo cambio della pagina è arrivato. I pulsanti spenti (indietro senza pagina precedente, per esempio) tengono apposta la freccia.
- **Il cursore dentro le pagine:** GPUI stende un solo rettangolo del cursore su tutta la sua vista, pagine comprese, e AppKit teneva la freccia di GPUI anche sui link dei siti. Sail aggiunge alla classe della vista di GPUI (`GPUIView`) un suo `addCursorRect:cursor:` (`keep_cursor_rects_off_pages`, con il runtime di Objective-C) che passa ad AppKit il rettangolo meno le pagine visibili (`core::rects::subtract`, con i test): sopra una pagina decide WebKit. Quando una pagina si sposta, si mostra o si nasconde, i rettangoli si rifanno (`pages_moved`).
- **Il primo clic su una finestra sullo sfondo** arriva alla pagina, come in Chrome (`acceptsFirstMouse` della `PageView`): prima serviva un clic per portare avanti la finestra e un altro per la pagina.
- **⌘Y, la cronologia:** la barra comandi in modalità cronologia (`PaletteMode::History`). A campo vuoto mostra le ultime pagine, scrivendo quelle che corrispondono, con «quanto tempo fa» (`history::ago`). Una pagina scelta si apre in una scheda nuova.

#### Spazi, preferiti e sessione

Tutte le schede di una finestra stanno in **una lista sola** (`Browser::tabs`); il campo `place` dice se una scheda è un **preferito** (`Place::Favorite`, i riquadri in alto, uguali in ogni spazio) o appartiene a uno **spazio** (`Place::Space(id)`). L'ordine nella lista è l'ordine nella barra laterale. Ogni spazio ricorda la scheda scelta per ultima. Le nuove schede entrano in cima allo spazio corrente, come in Arc.

- **⌘W su un preferito** non lo toglie: lo addormenta e passa alla scheda dello spazio.
- **Togliere un preferito** (clic destro) lo rimette in cima allo spazio corrente.
- **Eliminare uno spazio** (cestino accanto al nome, solo se ce n'è più di uno) chiude le sue schede.

La sessione (`core/src/session.rs`) sta in `session.json`. Contiene i preferiti in comune e, per ogni finestra, i suoi spazi con le schede, lo spazio corrente, la scheda scelta e la posizione. Il formato di prima, con una finestra sola scritta in cima al file, viene letto e diventa la prima finestra. Per ogni scheda salva indirizzo, titolo e lo **stato di WebKit** (`interactionState`: cronologia avanti/indietro e scorrimento) in base64. Si scrive ogni 3 secondi se qualcosa è cambiato, e all'uscita. All'avvio **tutte le schede ripartono addormentate**, tranne quella scelta. Un file illeggibile dà una sessione nuova con uno spazio «Personale»; indici fuori misura vengono corretti.

#### Le schede addormentate

Una pagina è il costo più grosso di Sail (da 40 a 700 MB, misurato il 27 novembre), quindi le schede dormono presto. Ogni 30 secondi la regola di `core/src/sleep.rs` (`tabs_to_sleep`, con i test) sceglie fra le schede sveglie:
- una scheda ferma da **15 minuti** (`sleep_after_minutes`, scelta nelle impostazioni), meno se macOS segnala memoria scarsa (`sleep_wait`);
- un **preferito** lasciato da **5 minuti** e una scheda di **un altro spazio** da **2**, se l'attesa scelta è più lunga;
- un **tetto di schede sveglie** per finestra (`max_awake_tabs`, di serie **4**): oltre, dormono quelle usate meno di recente, purché lasciate da almeno 30 secondi, così andare avanti e indietro fra poche schede non le ricarica.

Non dormono mai la scheda in vista, quella accanto nella vista divisa, il video agganciato, e tutto ciò che suona o è in PiP; contano comunque nel tetto. Con «Mai» non dorme nessuna scheda, preferiti compresi, nemmeno con la memoria in avviso (dal 9 dicembre, punto sotto). Le scelte sono nelle impostazioni, sezione Schede.

Addormentare una scheda vuol dire salvare il suo `interactionState` e **chiudere la sua `WKWebView`**, liberando il processo della pagina. Quando la si sceglie, Sail crea una vista nuova e le ridà lo stato salvato: WebKit ricarica la pagina dov'era. Nella barra laterale le schede addormentate hanno il testo più chiaro, i preferiti addormentati sono più trasparenti.

**L'anteprima al risveglio:** quando si lascia una scheda Sail ne tiene una foto piccola (`keep_preview`, la stessa delle anteprime al passaggio del mouse). Una scheda che si risveglia resta nascosta (`waking`) e al suo posto si vede quella foto, appena attenuata, finché la pagina **ha finito di caricare**, più 250 ms per disegnarla, e comunque non oltre 4 secondi. La conferma della pagina da parte di WebKit (`didCommit`) arriva troppo presto: la pagina è ancora bianca.

#### Il sonno quando la memoria scarseggia

- **Le schede dormono prima quando la memoria scarseggia:** a ogni controllo, ogni 30 secondi, Sail legge la pressione sulla memoria che macOS dà alle app (`kern.memorystatus_vm_pressure_level`, `system::memory_pressure`).
  - Con «avviso» una scheda ferma dorme dopo al massimo un minuto, **ma non con «Mai»** (dal 9 dicembre). Prima dormiva anche con «Mai»: l'autore si lamentava delle schede che, lasciate per poco, si ricaricavano piano quando ci tornava, e il suo Mac (24 GB) segna «avviso» per ore di fila (35 controlli su 84 il 7 e l'8 dicembre, dal registro della memoria). Chi sceglie «Mai» ha scelto proprio contro quei ricaricamenti.
  - Con «critica» dorme subito, sempre che non sia in vista e non suoni, anche con «Mai» (`core::sleep_wait`, con i test): lì macOS sta per chiudere le pagine da sé, e una scheda addormentata da Sail almeno torna dov'era. Nel registro dell'autore «critica» non compare mai.

#### La cronologia e i suggerimenti

`history.sqlite` (`core/src/history.rs`, SQLite in modalità WAL): una riga per indirizzo con titolo, numero di visite e ultima visita. Una visita si conta quando la pagina ha finito di caricare e l'indirizzo è cambiato; il titolo si aggiorna se arriva dopo. Si salvano solo pagine `http` e `https`.

Mentre si scrive nella barra comandi compaiono fino a 6 pagine della cronologia, tolte quelle già aperte in una scheda. Devono corrispondere **tutte** le parole scritte, nell'indirizzo o nel titolo. Vengono prima gli indirizzi che iniziano con la prima parola (anche dopo `www.`), poi i più visitati, poi i più recenti. I caratteri jolly di SQL sono trattati come testo.

Quello che si scrive (`core/src/address.rs`) apre un indirizzo così com'è se ha uno schema noto (`http`, `https`, `file`, `about`, `data`). Altrimenti aggiunge `https://` a ciò che sembra un sito (parola senza spazi con un punto) e `http://` agli indirizzi locali (`localhost`, `127.…`). Tutto il resto va in ricerca su Google.

#### Le icone dei siti

**Dal 1° dicembre l'icona la disegna la pagina stessa** (`scripts::PAGE`, `drawIcon`): la più grande dichiarata, altrimenti `/favicon.ico`, presa con `fetch` e la sessione della pagina (i suoi cookie), disegnata su un canvas di 64 pixel e mandata come `icon-png`; Sail la salva così com'è (`Favicons::store`), se il sito non ne ha già una. Prima Sail scaricava l'icona per conto suo, senza i cookie: i siti dietro un accesso (FilieraFacile, l'area riservata dell'ISMEA) gli davano la pagina di accesso invece dell'immagine, e le icone SVG o scritte nella pagina (`data:`) erano escluse, così le loro schede mostravano un globo (segnalato dall'autore). Provato con un sito di prova che dà l'icona solo con il cookie di sessione e con un'icona SVG. Quando la pagina non riesce a disegnarla (un'icona di un altro sito senza CORS, un CSP che lo vieta), resta il modo di prima: Sail la scarica una volta con `curl` e la converte con `sips` in un PNG di 64 pixel: `favicons/<sito>.png`. Il nome è il sito senza `www.`, solo caratteri sicuri. Un sito fallito non si riprova nella stessa sessione. Le icone appaiono nelle schede, nei preferiti e nei suggerimenti; senza icona compare un globo, oppure l'iniziale nei preferiti.

#### Misurare la memoria

Sail non è un processo solo: ogni pagina gira in un processo `com.apple.WebKit.WebContent`, più uno per la grafica (`WebKit.GPU`) e uno per la rete. macOS li attribuisce all'app che li ha fatti nascere (il suo processo «responsabile»), e Monitoraggio Attività somma tutto sotto Sail.

- **`swift scripts/memory.swift <pid>`** elenca Sail e i suoi processi WebKit con la memoria come la conta Monitoraggio Attività (`phys_footprint`). Una Sail aperta dal Finder è responsabile di se stessa; una lanciata dal terminale condivide il responsabile del terminale, e allora contano solo i processi WebKit nati dopo di lei. Quelli di Safari o di Chrome non contano mai.
- **`scripts/memory-bench.sh <pagine>`** lancia `target/release/sail` con la cartella dati `target/bench-data`, aspetta `WAIT` secondi (30) e misura. Le liste dell'adblock si scaricano e compilano al primo giro e restano, quindi il primo giro non vale come misura. Per confrontare due build: `SAIL_BIN` e `SAIL_BENCH_DATA` diversi.
- **La finestra deve essere visibile.** Una finestra coperta GPUI non la disegna, e la sua memoria grafica non si vede. Le prove sulla grafica vanno fatte con la finestra di prova scoperta, per esempio sullo schermo esterno.
- **Dentro un processo:** `footprint -p <pid>` divide per categoria (memoria di WebKit, grafica, IOSurface, malloc); `heap <pid>` conta gli oggetti vivi, per esempio `CAMetalLayer` per sapere quante finestre di GPUI sono ancora in memoria.

Cosa si è visto il 27 novembre:
- la parte grossa sono le pagine, ed è memoria dei siti («WebKit Malloc»): Gmail e YouTube stanno sui 450–700 MB l'uno, come in WebKit nudo;
- il processo di Sail sta fra 150 e 260 MB con una finestra: circa 100 MB di grafica di GPUI vanno e vengono da un avvio all'altro, senza un motivo trovato. La barra dei comandi non perde memoria: dopo 20 aperture resta viva una sola superficie Metal;
- la Sail dell'autore, accesa da due giorni e mezzo, era a 442 MB. Aveva anche 490 MB di superfici grafiche, ma nella colonna **«Reclaimable»** di `footprint` (le colonne sono Dirty, Clean, Reclaimable): memoria che macOS può riprendersi quando vuole, che Monitoraggio Attività non conta. Non è una perdita. La crescita da 150–260 a 442 MB invece va osservata nel tempo, con il registro della memoria.

#### Il registro della memoria

`memory_log.rs`: ogni **15 minuti** (il primo dopo un minuto) Sail scrive quanta memoria usa, in `memory/` dentro la cartella dei dati:
- `memory-log.csv`: una riga per campione, da aprire in Numbers. Contiene ora, minuti di accensione, totale, Sail, pagine, GPU, rete; la memoria di Sail per tipo (grafica, IOSurface e IOSurface recuperabile, malloc, malloc di WebKit); finestre, schede sveglie e addormentate, pressione sulla memoria e la pagina più pesante;
- `memory-AAAA-MM-GG.jsonl`: lo stesso, con ogni processo e ogni scheda (sito senza indirizzo completo, sveglia o no, MB del suo processo). Un file al giorno.

I processi vengono da `macos/src/processes.rs` (`app_processes`, come `scripts/memory.swift`); la memoria di ogni scheda dal processo della sua pagina, che WebKit dice con il metodo privato `_webProcessIdentifier`, usato solo dove esiste. La divisione per tipo viene da `/usr/bin/footprint` (circa un secondo, in sottofondo). Si spegne nelle impostazioni («Registro della memoria»). Nel menu Sviluppo ci sono «Mostra registro della memoria» e «Registra la memoria adesso». Per le prove `SAIL_MEMORY_LOG_SECONDS` cambia l'intervallo. I comandi di prova `sleep-others` (addormenta tutte le schede tranne quella in vista) e `palette`/`close-palette` sono in `debug_command`.

Misurato il 27 novembre con 6 schede leggere e il tetto di 4: dopo un minuto le sveglie sono scese a 4 e il totale da 706 a 292 MB.

### 4.3 I video

#### Il PiP automatico

Le regole stanno in `core/src/pip.rs` (`AutoPip`) e sono testate:
- un video va in PiP (quello di Sail, sotto) da solo quando la sua scheda **esce dalla vista** mentre qualcuno lo guarda: cambio scheda, oppure finestra che non si vede più (coperta da altre, altra scrivania, ridotta a icona). Passare a un'altra app o cliccare sull'altro schermo non basta: se la finestra si vede ancora, il video resta nella pagina (richiesta dell'autore del 24 novembre, con due schermi);
- torna nella pagina quando la scheda torna in vista, **solo se ce l'ha mandato Sail**; un PiP aperto a mano (⌘⇧P) è dell'utente;
- un solo video alla volta;
- **chiuso con la sua ×, non si riapre da solo** per quella scheda finché il suo video non riparte (`pip_dismissed`, tolto dal primo `Media` che passa da fermo a in riproduzione). Vale anche quando la finestra si chiude perché non c'è un video (`pip-lost`): niente giri a vuoto.

**Il video guardato si decide sullo stato di adesso.** Ogni frame della pagina dice dei suoi video (`media <frame> …`, punto 4.1) e il delegato li somma. Fino al 30 novembre un frame che spariva mentre il suo video andava (il lettore di un sito di anime che cambia episodio, una pubblicità tolta) lasciava per sempre il suo ultimo «in riproduzione»: la pagina restava «guardata» anche con il video in pausa, e a ogni cambio di scrivania partiva il PiP. Anche chiudendolo con la ×, ripartiva (segnalato dall'autore). Ora:
- mentre qualcosa va, il frame ridice il suo stato ogni 4 secondi (`scripts::PAGE`);
- un documento che se ne va lo dice (`pagehide`: niente in riproduzione);
- un frame che tace da più di 10 secondi (`PLAYING_HOLDS`) non conta più (`MediaState::combine_fresh`, con i test);
- uscendo da una scheda o dalla vista, Sail ricalcola lo stato in quel momento (`WebView::media_now`), non si fida dell'ultimo arrivato;
- una pagina nascosta non può chiedere il PiP da sola, nemmeno subito dopo un clic: alcuni lettori lo chiedono quando si lascia la scheda (`sail-pip-request` ignorato con `visibilityState` «hidden»).

La finestra sa di essere «in vista» con `observe_window_visibility` di GPUI, che segue `windowDidChangeOcclusionState` di AppKit: basta che una parte della finestra si veda. Il primo piano conta solo per nascondere la bolla del link.

#### Il PiP di Sail (dal 30 novembre, rifatto lo stesso giorno)

Su macOS **c'è solo il PiP di Sail** (`macos/src/floating.rs`): una finestra sua, grande quanto si vuole, con la barra del tempo che si clicca e si trascina. Il PiP di sistema è spento (`allowsPictureInPictureMediaPlayback` a `false` in `configure`), perché si ferma a metà schermo e la sua barra non si clicca (sotto, «I limiti del PiP di sistema»).

La prima versione (controlli in HTML dentro la pagina) l'autore l'ha bocciata il 30 novembre, con ragione:
- su YouTube vero la finestra mostrava la pagina, con il video chiuso nel riquadro del lettore;
- sugli altri siti partiva ancora il PiP di macOS (video in un riquadro di un altro sito, pulsanti PiP delle pagine);
- i ±10 erano brutti, mancavano il volume e le misure adatte alla finestra, il cursore sui bordi non cambiava.

Rifatta così: **la pagina mostra solo il video, i controlli sono di AppKit.**

**La finestra** (`Panel`, un `NSPanel`):
- non prende mai la tastiera (`canBecomeKeyWindow` falso) e non porta Sail davanti (`NonactivatingPanel`): l'app in primo piano resta quella;
- con barra del titolo, per ridimensionarla dai bordi e avere gli angoli arrotondati, ma senza titolo né pulsanti, e il contenuto sotto la barra;
- sempre davanti, su tutte le scrivanie, sopra le app a tutto schermo e con ogni app di Stage Manager, fuori da ⌘`; e **ferma quando si cambia scrivania** (`Stationary`, come consiglia Apple per questi pannelli): prima scompariva con l'animazione di Ctrl+frecce e ricompariva dopo (segnalato dall'autore il 30 novembre; da confermare con le sue mani);
- tiene le proporzioni del video (`pip-aspect`), larga almeno 256 punti;
- la prima volta 480 × 270 in basso a destra dello schermo della finestra di Sail, poi dove era l'ultima volta (finché Sail resta aperta);
- **niente animazione di apertura e chiusura** (`NSWindowAnimationBehavior::None`): con i livelli della pagina dentro, l'animazione di macOS si fermava a metà e la finestra chiusa restava sullo schermo (visto il 30 novembre: AppKit la dava per nascosta, il window server la mostrava ancora);
- una per Sail: se un'altra finestra di Sail ci manda un video, quella di prima riporta il suo nella scheda (`Holder::give_back`, cioè `Lander::land` di `mac.rs`, più `FloatClose` al suo browser).

**La pagina resta di una misura, la finestra la scala** (`stage`, `base`, `fit_stage`): mentre è nella finestra la pagina è impaginata a 1280 punti sul lato più lungo, alle proporzioni del video, dentro una vista (`stage`) che ha quei limiti (`setBoundsSize`) e la misura della finestra. AppKit la disegna scalata: il suo livello ha i limiti della pagina e una trasformazione (0,375 per una finestra di 480 × 270, verificato con `pip-do geometry`). Così ridimensionare la finestra scala solo quello che è già disegnato, all'istante, come il PiP di macOS. Prima la pagina seguiva la finestra: WebKit la reimpaginava a ogni passo e la disegnava un attimo dopo, con i bordi grigi scoperti in mezzo (segnalato dall'autore il 30 novembre). 1280 basta perché il sito scelga una qualità nitida anche a finestra grande (YouTube la sceglie dalla misura del lettore); cambia solo quando arrivano le proporzioni del video (`set_aspect`), una volta all'apertura.

**Il video da solo** (`scripts::isolate_video`, sotto) e **l'agente** (`scripts::pip_agent`, nel frame del video):
- l'agente riferisce lo stato del video: `pip-state <tempo> <durata> <caricato> <pausa> <volume> <muto>` (durata `inf` in diretta, `nan` se non si sa), al più quattro volte al secondo mentre va e subito a ogni cambio; `pip-aspect <larghezza> <altezza>`; `pip-lost` se non trova un video (la finestra allora si chiude e la pagina torna nella scheda);
- esegue quello che chiedono i controlli con `__sailPipDo(comando, valore)`: `toggle`, `pause`, `skip`, `seek`, `volume`, `mute`;
- spegne i controlli del video stesso finché è nella finestra;
- `pip_on` mette video e agente, e non fa niente se ci sono già: per questo gira a ogni cambio della pagina (`float_again`) e li rimette dopo un documento nuovo. `pip_off` li toglie.

**I controlli** (sopra la pagina, `Overlay`, che prende tutti i clic: la pagina non ne riceve):
- in alto a sinistra chiudi (`xmark`, mette in pausa), in alto a destra torna alla scheda (`pip.exit`), su vetro tondo;
- al centro `gobackward.10`, `play.fill`/`pause.fill`, `goforward.10`: i simboli di Apple, bianchi con un'ombra, senza sfondo;
- in basso, su una capsula di vetro: tempo passato, la linea del tempo (`Track`, disegnata da Sail: si ingrossa sotto il puntatore, mostra il pallino e una bolla col tempo, si clicca e si trascina), tempo che manca («IN DIRETTA» per le dirette), l'altoparlante (`speaker.slash`/`wave.1`/`wave.2`/`wave.3`): un clic toglie o rimette l'audio, passandoci sopra sale una linea verticale per il volume;
- il vetro è `NSGlassEffectView` (macOS 26), scurito un poco perché il bianco si legga su un video chiaro; prima di macOS 26 `NSVisualEffectView` scuro;
- le misure seguono la finestra (`lay_out`, rispetto a 560 × 315): i tasti al centro da 0,62 a 1,5; la barra, i tasti agli angoli e il volume solo da 0,7 a 1,1, perché su un video grande restino piccoli e lascino vedere i sottotitoli (la barra è alta 26 punti, a finestra grande 29: prima arrivava a 54). Sotto i 330 punti spariscono ±10 e il tempo che manca, sotto i 170 di altezza i tasti al centro;
- compaiono quando il puntatore è sulla finestra, anche con Sail dietro (un `NSTrackingArea` sempre attivo); spariscono 1,8 s dopo che il puntatore si è fermato sul video, o appena esce. Restano finché il puntatore è su un controllo o un tasto è premuto. A controlli nascosti un clic non preme niente: li mostra e trascina la finestra;
- trascinare il video sposta la finestra (`performWindowDragWithEvent`, del sistema); il doppio clic torna alla scheda;
- **bordi e angoli**: entro 6 punti dal bordo il puntatore diventa quello di macOS per ridimensionare (`NSCursor::frameResizeCursorFromPosition…`), e premendo la finestra segue il puntatore tenendo le proporzioni e il lato opposto fermo (`resized`, con i test). Perché il puntatore cambi anche con un'altra app davanti, mentre è sulla finestra Sail accende l'interruttore privato del window server `SetsCursorInBackground` (`cursor_in_background`, cercato quando serve: se non c'è, niente).

**Quando si apre e quando torna** (`browser/mod.rs`: `float`, `unfloat`, `FloatingTab`):
- quando un video va in PiP lo decide sempre `AutoPip` (sopra, «Il PiP automatico»): cambia solo la finestra;
- quello che ci manda Sail (`by_sail`) torna quando la scheda torna in vista. Quello mandato a mano (⌘⇧P, il pulsante nella barra degli indirizzi, «stacca» del video agganciato, il pulsante PiP della pagina) resta finché non lo si riporta; se la sua scheda è quella in vista, al posto della pagina c'è solo il pulsante «Riporta qui»;
- la scheda del video nella finestra non dorme mai (`in_sight`); chiusa o addormentata, la finestra si chiude;
- un video agganciato che va nella finestra perché Sail esce dalla vista rientra nell'aggancio al ritorno;
- **mai con una pagina a schermo intero** (`WebView::is_fullscreen`, il `fullscreenState` di WebKit). In quel momento WebKit ha portato la pagina in una finestra sua e ha lasciato nella scheda un segnaposto («Fai clic per uscire dalla modalità a tutto schermo»). Il 30 novembre, andando a schermo intero, la finestra di Sail usciva dalla vista e partiva il PiP automatico: prendeva il segnaposto (sull'altro schermo) e impaginava la pagina a 1280 punti dentro la finestra a schermo intero, con il video spostato e tagliato. Ora né `float`, né `leave`, né l'uscita dalla vista (`update_in_view`, nemmeno per il video agganciato) fanno niente mentre una pagina della finestra è a schermo intero.

**I video in un riquadro di un altro sito** (`isolate_frame`): il frame del video lo dice alla pagina con `postMessage` (`{ __sailPipFrame: true }`). La pagina trova quale dei suoi riquadri lo contiene, a qualunque profondità, scorrendo i `frames` delle finestre, e mette quel riquadro sopra tutto come il video. Il frame del video viene da `Delegate::video_frame`:
- quello che ha chiesto il PiP da 5 secondi;
- altrimenti la pagina stessa, se ha un video che va;
- altrimenti il frame guardato, o uno che riproduce.

Se la pagina cambia documento, la finestra si chiude (`didCommitNavigation`).

**I pulsanti PiP delle pagine** (YouTube, i lettori dei siti): `scripts::PIP_REDIRECT`, nel mondo della pagina e in ogni frame, sostituisce `requestPictureInPicture` e `webkitSetPresentationMode('picture-in-picture')` con un evento `sail-pip-request` sul video, e dice alla pagina che il PiP c'è (`pictureInPictureEnabled`), così mostra il suo pulsante. Lo script di Sail (`PAGE`) lo accetta solo subito dopo un clic o un tasto dell'utente (`navigator.userActivation`) e chiede il PiP di Sail (`pip-request` → `WebEvent::FloatRequest`): apre, o riporta nella scheda se c'è già.

**Prove senza mouse** (con `SAIL_DEBUG`):
- `pip-do` (`floating::debug`): `show [volume|tip]` (controlli sempre in vista), `hide`, `toggle`, `skip <s>`, `seek <frazione>`, `volume <livello>`, `mute`, `back`, `close`, `size <larghezza>`, `state` (nel log), `geometry` (la scena e i suoi livelli: misura, limiti, scala), `click x y`, `double x y`, `drag x1 y1 x2 y2` (eventi del mouse mandati alla finestra, in punti dal suo angolo in alto a sinistra), `snapshot <file.png>` (il disegno di AppKit: il vetro e il video escono vuoti o sbagliati) e `shot <file.png>` (la finestra com'è sullo schermo, dove macOS lo permette);
- `js <codice>`: il codice nella pagina in vista, il risultato nel log. Con questo si verifica che il video riempia la finestra, per esempio `getBoundingClientRect()` e `matches(':popover-open')`.

Il 30 novembre, nella sessione, le foto delle finestre erano negate da macOS (anche `shot`, che dava un'immagine vuota). L'aspetto si è controllato con `snapshot`, il resto con `js`, `state` e i clic finti, che passano dallo stesso percorso di quelli veri. I trascinamenti finti a volte perdono gli ultimi eventi, quelli veri no; per sicurezza una linea che crede di essere tenuta, con il tasto su, si libera da sola (`set_state`).

#### Il video da solo

`scripts::isolate_video`, per il PiP di Sail e per il video agganciato nella barra laterale. Il video è quello che la pagina ha chiesto di mettere in PiP, altrimenti il più grande che va, altrimenti il più grande, anche dentro le radici d'ombra aperte.

Il video viene **tenuto sopra la pagina** (`HOLD`, `take` e `release`):
- **nello strato superiore** (top layer), come popover (`popover="manual"`, `showPopover()`): lì nessun antenato lo può tagliare, intrappolare o coprire. Su YouTube vero il riquadro del lettore teneva prigioniero il video anche con `position: fixed` e le trappole tolte (visto il 30 novembre);
- con la sua posizione e misura scritte nel suo stile come importanti, di nuovo ogni volta che la pagina riscrive lo stile (un `MutationObserver`): il lettore di YouTube le riscrive a ogni ridimensionamento;
- **rimesso nello strato superiore ogni 200 ms se ne esce**: YouTube, quando la finestra cambia misura, sposta il suo lettore nella pagina, e lo spostamento lo fa uscire senza dire niente.

Se il popover non c'è, si torna al modo di prima: il resto della pagina invisibile (`body *`) e gli antenati senza trappole. Disfare rimette lo stile com'era, toglie il popover e il foglio, e riporta la pagina dov'era scorsa.

Provato il 30 novembre:
- su YouTube vero: video nello strato superiore, 480 × 270 su 480 × 270, al centro c'è solo il video, ancora così dopo alcuni secondi; tornando alla scheda il lettore torna com'era;
- su una pagina che ne imita i trucchi;
- su un video in un riquadro `localhost` dentro una pagina `127.0.0.1`.

#### I limiti del PiP di sistema

Quando il PiP di sistema si apre, Sail cerca le sue finestre nel processo (`PIPPanel`) e alza il loro limite al 90% dello schermo (`system::enlarge_pip_windows`). **Non serve a niente**, e il 30 novembre si è capito perché.

**La misura massima del PiP di sistema la decide macOS: metà larghezza dello schermo.** Il comando di prova `pip-dump` (`system::describe_pip`: finestre, viste, vincoli e metodi delle classi private, nel log) e la lettura di `PIP.framework` e di `PIPAgent` hanno mostrato:
- la finestra visibile del PiP è del servizio di sistema `PIPAgent` (processo «PiP»). La `PIPPanel` di Sail gli passa solo il contenuto e non è nemmeno ridimensionabile per AppKit; è il servizio che ridimensiona e rimanda la misura al controllore (`_pipSetWindowContentRect:completion:`);
- il servizio ha i suoi limiti (`SizeConstraints`) e si ricorda l'ultima misura in proporzione allo schermo: `defaults read com.apple.PIPAgent` dà `Size = {0.5, 0.447}`.

Sono stati provati, uno dopo l'altro, con la build installata e il trascinamento dell'autore:
1. il limite della finestra;
2. quello del controllore privato `PIPViewController` (`maxSize`, `preferredMaximumSize`);
3. un aggiornamento forzato verso il servizio con la misura preferita (`updatePlaybackStateUsingBlock:`).

Nessuno ha cambiato niente, e `Size` è rimasto a 0,5. Il codice di quei tentativi è stato tolto; resta solo `pip-dump`. Le preferenze del servizio non si toccano: sono di sistema.

**La barra del tempo del PiP di sistema non si può cliccare.** La finestra contiene solo il video (`WebVideoViewContainer`): play, ±10 secondi e la barra li disegna il servizio, fuori dal processo. Il protocollo con cui il PiP parla a WebKit (`PIPViewControllerDelegate`) ha play, pausa, chiudi, torna, salta l'anteprima, vai alla diretta e `pipAction:skipInterval:` (i ±10, che WebKit gestisce), ma **nessun messaggio per andare a un punto**.

Il PiP di sistema, com'era (oggi spento su macOS, il codice resta per Windows e per il ritorno indietro): lo script `picture_in_picture` chiama `webkitSetPresentationMode('picture-in-picture')` sul video in riproduzione più grande. Va lanciato con `evaluateJavaScript`, che per WebKit vale come gesto dell'utente. **La pagina deve essere ancora visibile** quando WebKit avvia il PiP. Per questo, cambiando scheda, la pagina vecchia diventa trasparente (`fade_out`), non nascosta, e viene nascosta solo 700 ms dopo (`PIP_SETTLE`), lasciando a WebKit l'animazione. Il pulsante del PiP che riporta il video nella pagina chiama il metodo privato del delegato `_webViewFullscreenMayReturnToInline:`: Sail riapre quella scheda e porta avanti l'app.

#### Il video agganciato nella barra laterale

È il comportamento predefinito al **cambio scheda**, e si spegne dal menu Vista → «Picture in picture nella barra laterale» (salvato in `settings.json`). Quando si lascia la scheda di un video guardato:
- **la stessa `WKWebView` della scheda** viene messa nello spazio in basso nella barra laterale (16:9, largo quanto la barra meno i margini);
- lo script `isolate_video(true)` fa riempire la pagina al video, tenendolo nello strato superiore (sopra, «Il video da solo»); `isolate_video(false)` rimette tutto com'era;
- la pagina viene **rimpicciolita con lo zoom di WebKit**: `set_dock_scale` = larghezza dello spazio / larghezza del pannello, moltiplicato per lo zoom del sito. Così mantiene la larghezza in pixel CSS e non si reimpagina;
- la vista lascia passare i clic (`set_passthrough`): li riceve GPUI. Un clic senza trascinare torna alla scheda. Un trascinamento oltre il bordo della barra laterale (`SIDEBAR_WIDTH + 8`) manda il video nel **PiP di Sail**;
- sotto il video ci sono titolo, pausa/riproduzione, stacca (PiP di Sail), torna alla scheda e chiudi (mette in pausa e sgancia);
- se la finestra esce dalla vista con un video agganciato, il video va nel PiP di Sail e rientra nell'aggancio al ritorno. Se è in vista anche il video della scheda attiva, il PiP va a quello: ce n'è uno solo.

#### I video nei frame incorporati

- **I video nei frame incorporati:** lo script di Sail ora gira in ogni frame, e ognuno riferisce i suoi video con un suo identificativo (`media <frame> …`). Il delegato li somma (`MediaState::combine`) e ricorda il frame che riproduce il video guardato.
  - Il PiP di Sail prende il video da quel frame e la pagina tiene il riquadro sopra tutto (sopra, «Il PiP di Sail»).
  - Un video in un frame non si aggancia nella barra laterale (`MediaState::framed`), perché l'aggancio isola il video solo nella pagina.
  - Le icone vengono solo dalla pagina.

### 4.4 Pubblicità e privacy

#### L'adblock

- **Le liste:** EasyList, EasyPrivacy ed EasyList Italia (`core/src/adblock.rs`, `FILTER_SOURCES`).
- **La conversione:** il crate `adblock` di Brave converte le regole nel formato dei **content blocker di WebKit** (JSON), sia per bloccare richieste sia per nascondere elementi (`css-display-none`). Sail scarta le regole con caratteri non ASCII, perché una sola regola sbagliata farebbe rifiutare a WebKit l'intera lista. Le liste si spezzano oltre 100.000 regole (il limite di WebKit è 150.000).
- **I numeri, misurati il 23 novembre:** EasyList 74.253 regole, EasyPrivacy 56.710, EasyList Italia 4.187. La conversione richiede circa 50 ms per lista; la compilazione la fa WebKit una volta sola.
- **La compilazione:** WebKit compila le regole con `WKContentRuleListStore` e le tiene lui fra un avvio e l'altro. Gli identificatori sono `sail-<lista>-<impronta>-<n>`, dove l'impronta è FNV-1a del testo della lista. `adblock/state.json` ricorda cosa è stato compilato.
- **All'avvio** Sail cerca subito le liste già compilate, così il blocco c'è dalla prima pagina. Poi, in sottofondo, riscarica con `curl` ogni lista più vecchia di **4 giorni**. Se il testo è cambiato la riconverte, la ricompila, la passa a tutte le pagine aperte (globale `Adblock`, osservato dalle finestre) e cancella la versione vecchia.
- **Il costo:** il blocco avviene nel processo di rete di WebKit, quindi le pagine non pagano nulla.
- **Il limite:** i content blocker non eseguono gli *scriptlet* di uBlock, quindi alcune pubblicità «furbe», per esempio quelle di YouTube, possono passare.
- **Le liste «fastidi» (banner dei cookie e Fanboy Annoyance) senza le regole generiche:** dal 27 novembre per queste due liste si tengono solo le regole che bloccano richieste e quelle che nascondono elementi **su siti precisi** (`if-domain`). Le circa 42.000 regole «nascondi su qualunque sito» sono escluse (`hides_everywhere`). WebKit le trasformava in un foglio di stile enorme in ogni pagina: misurato su YouTube con il banco di misura, la pagina costava circa 160 MB in più (613 MB contro 450 senza quelle liste, 433 senza adblock, 487 in una `WKWebView` nuda); dopo la correzione circa 120 MB in meno per pagina (prima 738 e 663 MB in totale, dopo 614 e 543). EasyList generica invece costa poco (circa 17 MB per pagina) e resta intera. Qualche banner dei cookie coperto solo da regole generiche può tornare a vedersi.
- **La versione della conversione** (`CONVERSION`) entra nell'impronta delle liste (`list_fingerprint`): quando la conversione cambia, le liste già compilate vengono ricompilate al primo avvio anche se il testo non è cambiato. Va aumentata a ogni cambio di `to_webkit_rules`.

#### Le regole che nascondono su tutti i siti (dal 30 novembre)

- **Il difetto trovato dall'autore:** su Gmail, aprendo un'email, il corpo restava tutto bianco; spento l'adblock si vedeva. La causa sta nella conversione di Brave (`into_content_blocking`):
  - **scarta** le eccezioni `$generichide` (`NetworkGenerichideUnsupported`). EasyList ne ha 169: Gmail, Calendar, Amazon, Apple, Bing, Atlassian, le pagine locali e altre. Sono i siti dove le sue regole generiche (`##.classe`) rompono le pagine, e Sail le applicava lo stesso. Nelle newsletter ogni immagine è dentro un link di tracciamento che quelle regole nascondono;
  - **sbaglia** le eccezioni `sito#@#selettore` (340): le trasforma in un'altra regola che nasconde quel selettore su tutti gli altri siti.
- **Come funziona adesso** (`core/src/adblock.rs`, `CONVERSION` = 3), per le liste delle pubblicità (le liste dei fastidi tengono la vecchia strada, senza le regole generiche):
  - **le regole semplici** (`##.classe`, `###id`: 13.077 su 13.636 in EasyList, più 383 di EasyList Italia) non vanno più a WebKit. Le tiene Sail (`GenericHides`, in `Adblock::generic`, letto dai file delle liste all'avvio e quando cambiano). Lo script `scripts::GENERIC_HIDE`, nel frame principale e nel mondo di Sail, dice quali classi e id compaiono nella pagina: subito mentre si costruisce, poi ogni nuovo nome, osservando la pagina (`hide-scan <indirizzo>\n<classi>\n<id>`). Sail risponde con quelli da nascondere (`WebView::hide_generic`), che lo script mette in un foglio di stile adottato dal documento (`adoptedStyleSheets`, invisibile ai nodi della pagina). Su una pagina esentata da `$generichide`, o con l'adblock spento per il sito, Sail risponde «basta» e lo script smette. Quando arrivano regole nuove, le pagine aperte ridicono tutti i nomi (`hide_generic_again`);
  - **le regole complesse** (`a[href^=…]` e simili) vanno a WebKit in **una lista loro**, l'ultima della lista di partenza (`generic_rules`). Ognuna ha i siti dove non deve valere (`unless-domain`, da `~sito##` e `sito#@#`). In fondo c'è una regola `ignore-previous-rules` per le pagine di `$generichide`: `if-domain` per `||sito^`, oppure un pezzo di indirizzo (`://localhost:`). Deve stare in una lista a parte, perché ignora tutte le regole prima di lei nella sua lista: nella lista principale spegnerebbe anche il blocco delle richieste;
  - **le eccezioni `#@#`** non passano più dalla conversione di Brave.
- **Il guadagno:** WebKit non mette più in ogni pagina un foglio di stile di 13.000 selettori, e una pagina ne riceve poche decine. EasyList passa da 74.253 a 62.357 regole per WebKit. Misurato con `scripts/memory-bench.sh` sulla stessa pagina sveglia (repubblica.it), contro la build di prima: il processo della pagina da 192 a 164 MB e da 219 a 184 MB, circa 30 MB in meno per pagina. YouTube varia troppo da un caricamento all'altro per dire qualcosa.
- **Provato** in una Sail di prova con una pagina locale (una classe, un id, un link complesso, una classe con eccezione solo su un altro sito, un elemento aggiunto dopo due secondi):
  - da `[::1]` tutto nascosto tranne l'elemento normale;
  - da `localhost`, esentato come Gmail, tutto visibile, sia con l'esenzione `://localhost:` sia con `||localhost^` (la stessa forma di `||mail.google.com^`).
  
  Non provato su Gmail vero, che nelle prove non ha l'accesso: lo prova l'autore. Su YouTube, in un profilo nuovo, lo script ha mandato un solo messaggio in 40 secondi.
- **Su Windows** non cambia niente: lì blocca il motore di Brave, che conosce `$generichide`. La vista ha gli stessi due metodi (`hide_generic`, `hide_generic_again`), ma lo script non viene messo nelle pagine. Le regole per classi e id su Windows sarebbero un passo in più. Il 30 novembre la macchina virtuale era spenta: la versione Windows non è stata ricompilata dopo questa modifica.

#### Le pubblicità di YouTube e Twitch

- **Le pubblicità di YouTube:** i content blocker non le fermano, perché arrivano con i dati del video. Uno script nel mondo della pagina, solo su youtube.com e all'inizio di ogni documento (`scripts::YOUTUBE_ADS`), fa come gli scriptlet di uBlock:
  - toglie gli annunci (`adPlacements`, `adSlots`) dal JSON che il lettore legge e scarica, anche dalle risposte che il browser legge da sé come JSON (XHR con `responseType = 'json'`);
  - **dal 1° dicembre, come le regole di uBlock Origin di quel giorno** (`quick-fixes.txt`): l'autore vedeva il video nero in caricamento per 30 secondi–1 minuto. YouTube fa aspettare una pagina che toglie i suoi annunci con un timer di 17 secondi (una funzione nativa); Sail lo accorcia a 17 ms come `nano-stb [native code], 17000, 0.001`, neutralizza il controllo `onAbnormalityDetected` (un `Promise.prototype.then` che lo riceve non fa nulla) e non toglie più `playerAds` e `adBreakHeartbeatParams`, che uBlock lascia perché YouTube ne nota la mancanza. In una Sail di prova l'attesa lunga si è vista una volta sola (22 secondi, alla prima visita); dopo, i video partivano in 1–8 secondi con l'una e l'altra versione, secondo la rete. Va confermato con l'account dell'autore;
  - **dal 4 dicembre, il video rifiutato:** l'autore vedeva al posto del video il messaggio di YouTube «I blocchi degli annunci non sono consentiti / violano i Termini di servizio di YouTube», con «Consenti annunci di YouTube» e «Prova YouTube Premium». Non è un riquadro della pagina: è il server che, per un account che ha già segnato come «blocca gli annunci», risponde senza video (`playabilityStatus.status` = `ERROR`, con `errorScreen.enforcementMessageViewModel`, e la finestra `auxiliaryUi.messageRenderers.bkaEnforcementMessageViewModel`). Provato quel giorno con l'account dell'autore, nello spazio di Claude: la pagina aperta da zero e `get_watch` (un video aperto da un altro) davano il rifiuto, mentre la richiesta del lettore stesso (`movie_player.loadVideoById`, cioè `/youtubei/v1/player`) dava il video. Quindi Sail:
    - toglie la finestra del messaggio dalle risposte (ogni `…EnforcementMessageViewModel` in `auxiliaryUi.messageRenderers`) e chiude quella che si aprisse lo stesso (`tp-yt-paper-dialog` con `ytd-enforcement-message-view-model`), facendo ripartire il video;
    - quando la risposta del video in vista è un rifiuto, lo richiede **una volta** con `loadVideoById`, dal punto giusto (`playbackStartConfig.startSeconds` o `t=` dell'indirizzo). Il video del rifiuto si riconosce da `videoDetails.videoId` o, quando manca (succede), da `microformat.playerMicroformatRenderer.externalVideoId`;
    - arrivato il video, la pagina crede ancora che non ci sia: Sail toglie `player-unavailable` da `ytd-watch-flexy` e nasconde il messaggio (`#error-screen`) con l'attributo `sail-unblocked`, tolto a ogni navigazione (`yt-navigate-start`), così un video davvero non disponibile mostra il suo errore;
    - toglie gli annunci anche dalle risposte che sono liste (`get_watch`), che prima passavano intere.

    Il ripiego di uBlock Origin di quel giorno (`clientScreen: "CHANNEL"` nella richiesta del lettore, e i suoi `params`) con l'account dell'autore dava «Questi contenuti non sono disponibili» (`UNPLAYABLE`, il link di aiuto 3037019): non è stato messo. Quando YouTube rifiuterà anche `/youtubei/v1/player`, il rifiuto resta in vista (un solo tentativo per video, niente giri a vuoto) e va ripreso da capo guardando le regole del momento (`quick-fixes.txt` di uAssets). In una playlist il video richiesto così perdeva la playlist nel lettore: dal 9 dicembre gliela ridà la pagina (punto sotto);
  - **dal 9 dicembre, l'attesa nera:** l'autore cronometrava circa 12 secondi di schermo nero (o copertina) con il caricamento che gira prima di ogni video, «come guardare una pubblicità senza skip». Misurato con il suo account nello spazio di Claude: la risposta del video è regolare (`OK`, nessun rifiuto), ma il lettore resta in caricamento (stato 3, `0x0`, `s:49` nelle statistiche) **senza chiedere nessun pezzo del video** per 13–25 secondi secondo il video, più o meno quanto le pubblicità tolte. Il vecchio timer di 17 secondi non c'entra più (nessun `setTimeout` da 17000), e non c'entrano nemmeno le richieste bloccate provate una per una (`googleads.g.doubleclick.net/pagead/id` fatta riuscire vuota, `googlevideo.com/generate_204` fatto riuscire: l'attesa restava). Senza account, in una Sail di prova, il video partiva in 1,7 secondi: è una punizione dell'account. Rimedio, preso da uBlock Origin di quel giorno: richiedere il video al lettore (`loadVideoById`) con `params: "eAFgAQ"` e `#reloadxhr` in fondo al `referer` della richiesta (`quickly`, nel `JSON.stringify` della pagina). Misure: così il video partiva circa un secondo dopo la richiesta (8 volte su 8), richiesto senza `params` dopo 5–13 secondi, con l'altra variante di uBlock (`oAEBogYBLg`) dopo 22. Sail lo fa (`unstick`) **una volta per video e per pagina** quando il video principale (`#movie_player`) resta in caricamento senza immagine (`videoWidth` 0, a 0 secondi, senza pubblicità in vista) per **1,5 secondi**; i video che partono da soli (0,9–1,3 secondi misurati) non vengono toccati. Risultato misurato: partenza in 3–6 secondi invece di 13–25;
  - **la playlist ridata:** un video richiesto con `loadVideoById` toglie la playlist al lettore (`getPlaylistId` vuoto, «Avanti» non la segue più). Appena il video ha l'immagine, Sail gliela ridà dal gestore della pagina (`yt-playlist-manager`: `getPlaylistData`, `setPlaylistData`, `setPlayerPlaybackControlData`), come uBlock (`relist`, `giveListBack`). Provato su una playlist di 179 video: 4 volte su 4 la posizione, il video evidenziato e «Avanti» restavano giusti;
  - un annuncio che parte lo stesso viene silenziato, portato alla fine e saltato, e poi l'audio torna;
  - nasconde gli spazi pubblicitari.

  Segue l'adblock del sito (`WebView::set_blocking`), dal documento successivo. YouTube cambia spesso: va riguardato quando smette di funzionare.
- **Le pubblicità di Twitch:** sono cucite dentro il flusso video, quindi le liste non le fermano. Sail mette nelle pagine di twitch.tv, nel mondo della pagina e in ogni frame (anche il lettore incorporato in altri siti), lo script «vaft» di TwitchAdSolutions, con licenza MIT (`web/src/third_party/`, `scripts::TWITCH_ADS`). Mentre passa una pubblicità, prende il video da un flusso di riserva senza pubblicità, per qualche secondo a qualità più bassa. Segue l'adblock del sito come quello di YouTube. Twitch cambia spesso: `scripts/update-twitch.sh` prende l'ultima versione, poi si rilegge la differenza e si aggiorna il `README.md` di `third_party`.

### 4.5 I download

- **Quando si scarica:** è WebKit a decidere che una risposta diventa un download, in tre casi: un tipo che non sa mostrare (`canShowMIMEType` falso), un'intestazione `Content-Disposition: attachment`, oppure un link con l'attributo `download`. Sail riceve il `WKDownload` e gli dà un suo delegato (`SailDownloadDelegate`).
- **Il nome:** il file va in `~/Downloads`, o nella cartella scelta nelle impostazioni (`Settings::download_folder`, se esiste ancora), con il primo nome libero (`report.pdf`, `report (1).pdf`…). Il nome perde le cartelle e i punti iniziali che un server ci avesse messo (`unique_destination`, testato).
- **A fine download** il file viene marcato con l'attributo di quarantena (`com.apple.quarantine`), come fa Safari, così macOS lo controlla alla prima apertura.
- **L'avanzamento** si legge ogni 400 ms dal `progress` del download.
- **La vista dei download:** la freccia in basso a sinistra mostra l'avanzamento e cambia il contenuto della barra laterale con l'elenco degli ultimi download: clic per aprire il file, cartella per vederlo nel Finder, pausa e ripresa, × per annullare uno in corso **o in pausa** (dal 2 dicembre; prima, su uno in pausa, la × apriva la cartella), clic destro per toglierlo dall'elenco. La freccia in cima riporta alle schede. Sotto il nome: «In attesa…» per un download che non ha ancora una cartella (aspetta «Chiedi dove salvare» o il sì dell'autore a un download di Claude), «Annullato» per uno annullato (dal 2 dicembre; prima restava «In pausa…» o spariva).
- **La memoria:** gli ultimi 30 download finiti sono ricordati in `downloads.json`.

**I difetti del 2 dicembre** (segnalati dall'autore: «si bloccano i download, cioè non partono; se clicco pausa o × per annullare crasha l'app; se si blocca un download non mi lascia più scaricare altro»). Le cause e cosa è cambiato:
- **Pausa e × chiudevano Sail.** WebKit, fermando un download (`cancel:` con o senza il blocco per i dati di ripresa), può rispondere **dentro la chiamata**, per esempio per un download già finito o non ancora partito. Il blocco poi aggiornava l'elenco dei download mentre l'elenco era già in prestito per il clic: GPUI chiude l'app (`double_lease_panic`, il rapporto `sail-2026-12-02-140623.ips`). Ora la risposta va in un `oneshot` e si legge in un compito successivo (`downloads::pause`); la × segna «Annullato» subito e chiama WebKit fuori dal prestito dell'elenco (`downloads::cancel`). **Regola:** dai blocchi di WebKit non si chiama mai `update` dell'app; si manda un messaggio e lo si legge al giro dopo.
- **Un download fermo bloccava tutti gli altri.** Con «Chiedi dove salvare» il pannello di salvataggio era un foglio della finestra (`beginSheetModalForWindow`): un secondo download ne apriva un altro sulla stessa finestra, che restava in coda dietro al primo, e un pannello chiuso male lasciava la domanda di WebKit (`decideDestination`) senza risposta per sempre: il download restava «in corso» a 0 byte e i successivi aspettavano dietro. In più, **su macOS 27 un foglio di salvataggio aperto così risponde «Salva» da solo**, subito (visto nella prova). Ora (`crates/macos/src/downloads.rs`) il pannello è una finestra libera (`beginWithCompletionHandler`), portata davanti con Sail attivata, e **uno alla volta**: gli altri download aspettano in una coda (`SAVE_QUEUE`), e la chiusura di un pannello apre il successivo. Ogni domanda in sospeso (il pannello, il posto in coda, il foglio «Scarica?» di un download di Claude) è ricordata nel delegato (`Question`), così pausa e × la chiudono e rispondono a WebKit con «niente» (`end_question`): il download si ferma davvero e la coda va avanti.
- **«Riprendi» non faceva nulla** quando nella finestra non c'era più una scheda: la ripresa passava dalla pagina di una scheda (`resumeDownloadFromResumeData` è un metodo della `WKWebView`), e la scheda aperta solo per il file si chiude da sola. Ora riprende **una pagina mai mostrata, una per profilo** (`resume_download`, `RESUMERS`), con il profilo della scheda da cui il download era partito (`Item::profile`), così cookie e accessi sono gli stessi. Quella di una finestra privata se ne va con il suo archivio (`forget_private_store`). Su Windows la ripresa non ha mai avuto bisogno di una pagina (WebView2 tiene il download): la funzione ha lo stesso nome e passa all'operazione di WebView2.
- **Un download messo in pausa due volte veniva rovinato.** I dati di ripresa sono un archivio di `NSKeyedArchiver` con dentro un altro archivio (`NWURLSessionDownloadResumeInfo`, con l'intestazione nascosta da uno XOR con «TedLasso»): la richiesta, la risposta e il percorso del file, **ma non quanti byte sono arrivati**: il sistema lo legge dalla lunghezza del file sul disco. Dalla seconda pausa in poi la richiesta salvata ha già il `Range` della ripresa precedente, e il sistema somma la lunghezza del file a quel punto di partenza: nella prova, file di 3,5 MB, partenza della ripresa prima 1,7 MB, richiesta `Range: bytes=5242880-`, file finale di 10,9 MB invece di 12 (1,7 MB persi nel mezzo). La prima pausa non ha `Range` e riparte giusta. Ora **ogni ripresa usa i dati della prima pausa** dello stesso download (`resume_data`, `FIRST_STOP`): la richiesta è quella senza `Range` e il sistema chiede il file da dove finisce quello sul disco. Provato con tre pause e riprese di fila: le richieste partono ogni volta dal punto giusto e il file arriva intero (12 MB, tutti i byte giusti).
- **La dimensione non scende più:** dopo una seconda ripresa WebKit dava come totale solo quello che mancava, e la barra sarebbe andata oltre il 100%: l'elenco tiene il totale più grande visto (`poll`).

**Comandi di prova** (con `SAIL_DEBUG`, punto 3.6): `downloads-state` scrive nel log l'elenco come lo mostra il pannello (`0: nome Stato ricevuti/totale`, il più recente per primo, «(resume data)» se si può riprendere); `download-pause N`, `download-resume N`, `download-cancel N` fanno quello che fanno i pulsanti della riga N. Il server di prova della sessione dava tre file: uno piccolo, uno lento (12 MB a 64 KB ogni 150 ms, con `Range`, `ETag` e `If-Range`) e uno che si ferma dopo 100 KB; con «Chiedi dove salvare» acceso i pannelli si vedono sullo schermo (sono finestre della Sail di prova).
- **Schede aperte solo per scaricare:** una scheda che non ha mai mostrato una pagina, per esempio quella aperta per un link a un file, si chiude da sola. Attenzione: per capirlo non basta l'`URL` della vista, che WebKit imposta già durante il caricamento. Serve il segnale `committed` del delegato.

### 4.6 L'aspetto

#### Il vetro

Dal 27 novembre, fase 1 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md) (l'aspetto sul modello di Zephium):
- **la finestra è di vetro** (`Settings::glass`, acceso di serie, «Vetro» nelle impostazioni): GPUI mette sotto l'interfaccia la vista sfocata di macOS (`WindowBackgroundAppearance::Blurred`, una `NSVisualEffectView`) e lo sfondo della finestra copre la scrivania solo in parte (`style::glass_cover`; dal 28 novembre sera 54–74% col tema scuro, 50–68% col Cielo, 48–62% col chiaro, prima 62–80% e 55–68%). Lo sfondo si cambia anche a finestra aperta (`Browser::background` ricorda quello impostato, perché GPUI non lo dice);
- **le sovrapposizioni** (barra dei comandi, Peek) con il vetro sono finestre sfocate anch'esse: la pagina sotto si appanna, e la barra dei comandi ha un velo più leggero e la scheda semitrasparente;
- **il pannello della pagina** ha un'ombra morbida e un filo di luce sul bordo.

Costo misurato: nessuno (Sail 147 MB con il vetro, 146 senza, una pagina). Le foto della sola finestra (`scripts/window-shot.sh`) non mostrano il vetro, perché dietro risulta nero: l'effetto si giudica a occhio. **Non fotografare zone dello schermo**: si catturano le finestre dell'autore che stanno sopra o sotto.

#### La nuova scheda col cielo

Dal 27 novembre, fase 2 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md). Una scheda senza indirizzo mostra (`browser/start.rs`):
- **un cielo** del mattino, di mezzogiorno, del tramonto o della notte secondo l'ora e il mese (`sky.rs`, `Sky::at`: mattino dall'ora prima dell'alba a due ore dopo, tramonto dall'ora prima del tramonto a quella dopo). Dal 27 novembre i cieli sono **quadri tessuti di caratteri ASCII**, nello stile chiesto dall'autore: i quattro dipinti di base (`assets/sky/paintings/`, paesaggi romantici di cielo su un lago italiano) li ha fatti il generatore di immagini di Figma, su sua scelta; `scripts/weave-sky.swift` li riduce a una tinta sola (tre toni dello stesso colore per ogni ora) e li copre di una griglia di caratteri monospazio (6×10 punti), più fitti dove il quadro è scuro. Le immagini finali sono in `assets/sky/` (2000×1125, circa 1 MB l'una) e stanno dentro il programma con `include_bytes!`; si decodifica solo il cielo in vista e quello dell'ora passata viene lasciato (`Image::remove_asset`). Per provarli: `SAIL_SKY=morning|noon|sunset|night`. Per rifarli: `swiftc -O scripts/weave-sky.swift -o /tmp/weave-sky && /tmp/weave-sky assets/sky/paintings assets/sky`;
- **«SAIL»** spaziato, l'ora e la data in italiano (`clock.rs`, ora locale con `localtime_r`), la ricerca a pillola che apre la barra dei comandi, i siti più visitati in riquadri di vetro;
- **i gettoni in basso:** le pubblicità e i tracker bloccati oggi, le schede che dormono con la memoria liberata, i download in corso (gli ultimi due solo se ci sono).

**Più cose sulla nuova scheda** (dal 27 novembre): un saluto secondo l'ora sopra il nome; i siti più visitati su una riga sola (6), e col clic destro «Togli dalla nuova scheda» (`Settings::hidden_top_sites`); sotto, le schede del giorno (`browser/start_cards.rs`). Dal 28 novembre sera sono quattro, come quelle di Zephium: un nome, **un numero grande** e una riga sotto — **Bloccati** (pubblicità e tracker di oggi; il gettone in basso compare solo se le schede non ci stanno), **Oggi** (quante attività entro oggi, quante in ritardo, la prima da spuntare lì), **Tempo** (il tempo sul web di oggi, o la concentrazione e la sua fine), **Note** (quante, le ultime due). Un clic apre il loro pannello. Le schede si vedono solo se la pagina è alta almeno 700 punti (`ROOM_FOR_CARDS`). Le note vuote (una nuova mai scritta) non compaiono negli elenchi.

**Il vetro sfocato della nuova scheda** (28 novembre sera, `frost.rs`): GPUI non sa sfocare quello che ha disegnato, ma lo sfondo della nuova scheda sta fermo. Sail lo sfoca una volta sola, piccolo (360 punti di larghezza, sfocatura gaussiana del crate `image`), in sottofondo; sotto ogni vetro (campo, siti, schede, gettoni, pulsanti; `start::frost`) disegna il pezzo di quell'immagine che il vetro copre, come lo copre `object-fit: cover`, più un velo neutro con un filo di luce in alto (più chiaro sotto il puntatore). **Il pezzo si fa già della grandezza del vetro** (2 pixel per punto, `frost::PIECE_SCALE`), leggendo ogni pixel dall'immagine sfocata dove cade (`frost::sample`): nella prima versione (build 62) il pezzo era minuscolo e la GPU lo allargava di circa 5 volte, mescolando ai bordi i pixel vuoti vicini nel suo atlante; il bordo diventava trasparente e lasciava vedere il fondo scuro del vetro, un anello scuro intorno a tutto (corretto il 28 novembre sera). Sotto un pezzo pronto il vetro non ha più fondo scuro. Dove sono la pagina e i vetri lo dicono dei `canvas` dopo l'impaginazione (`Browser::start_area`, `start_glass`); i pezzi si rifanno solo se si spostano, si lasciano andare quando la finestra mostra una pagina (`frost::release`) e tornano alla GPU (`frost::drop_stale`). Senza sfondo (tema) niente vetro sfocato.

**I tasti laterali del mouse** vanno indietro e avanti (dal 1° dicembre), sulla pagina (`PageView`, `otherMouseDown:`, pulsanti 3 e 4) come sulle parti di Sail (`MouseButton::Navigate` di GPUI). Lo scorrimento laterale del trackpad o del Magic Mouse sulla pagina c'era già (`allowsBackForwardNavigationGestures`).

**Home (⇧⌘H)**: il pulsante con la casetta accanto a indietro e avanti (e nella barra compatta, sotto la ricerca). **Dal 1° dicembre è un posto suo, non una scheda** (richiesta dell'autore): nessuna scheda scelta, la pagina iniziale in vista e la casetta accesa finché si è lì (`on_go_home`, `at_home`). Prima apriva o riusava una scheda vuota, che restava nella lista con un globo. Scegliere una scheda ne esce; un indirizzo scritto lì apre una scheda nuova; tornando nello spazio si ritrova la Home. Comando di prova: `home`. Per fargli posto la barra laterale intera è larga almeno 236 punti.

**Lo sfondo si sceglie** (dal 27 novembre, `backdrop.rs`; dal 28 novembre sera nelle impostazioni, pagina Nuova scheda, con le miniature): «Cielo in ASCII», «Cielo dipinto» (i quadri di base senza caratteri, `painting`), «Nessuno», «La mia immagine» e «Scegli un'immagine…» (`Settings::new_tab_background` = `sky`, `painting`, `none` o `image`, `new_tab_image`). **In alto a destra della nuova scheda c'è un solo pulsante**, «Personalizza», che apre le impostazioni su quella pagina (prima c'erano due pulsanti: lo sfondo con un menu di macOS e la tavolozza). L'immagine scelta viene copiata in `backgrounds/` nei dati di Sail come JPEG di al massimo 2400 punti con `sips` (legge anche HEIC; le più piccole restano come sono), con un nome nuovo a ogni scelta perché GPUI non mostri quella vecchia, che viene cancellata. Sopra l'immagine c'è un velo scuro leggero per leggere le scritte; senza sfondo le scritte e il vetro prendono i colori del tema. Comando di prova: `backdrop sky|none|image|<percorso>`.

**I preferiti sulla nuova scheda** (28 novembre sera, `browser/start_favorites.rs`), se le impostazioni li vogliono lì al posto dei siti più visitati: sono gli stessi preferiti della barra laterale (un clic mostra la loro scheda, il clic destro il loro menu), **sei per pagina**, con i puntini sotto; **due dita di lato** girano la pagina (una pagina per gesto, `swipe_favorites`, 50 punti) e la nuova arriva dal lato giusto. Dopo l'ultimo c'è **+ Aggiungi**, che apre una finestrella di vetro con Nome e Indirizzo (`browser/add_site.rs`, `AddSiteWindow`). **Ogni preferito si modifica** (dal 28 novembre sera): il «…» che compare passando sopra la sua tessera nella nuova scheda (Modifica…, Elimina), «Modifica preferito…» nel clic destro della barra laterale e la matita nell'elenco delle impostazioni aprono la stessa finestrella in modo modifica: l'icona (quella del sito, o «Cambia icona…» per un'immagine propria, ridotta a 128 pixel con `sips` in `favorite-icons/` nei dati; «Icona del sito» torna a quella), il nome, l'indirizzo (la scheda del preferito ci va), «Elimina». Nome e icona propri stanno in `Favorite::name` e `Favorite::icon` e nella sessione (`SavedTab::name`, `icon`), a parte da titolo e indirizzo che seguono la pagina; la barra laterale, quella a icone e la nuova scheda li usano (`Browser::favorite_icon`, `favorite_label`). Comando di prova: `fav-edit <n>`. Se le impostazioni lo dicono, i preferiti non stanno più nella barra laterale (né in quella intera né in quella a icone). Comando di prova: `home-page <n>`.

Ora e gettoni si ridisegnano ogni 15 secondi, solo mentre la nuova scheda è in vista (`START_REFRESH`).

**Le pubblicità bloccate:** WebKit avvisa con il metodo privato del delegato di navigazione `_webView:contentRuleListWithIdentifier:performedAction:forURL:` (in `mac.rs`, `rule_acted`), che arriva come `WebEvent::Blocked { tab, host }` solo quando l'azione è un blocco (`blockedLoad`), non quando nasconde un elemento. Il totale del giorno sta in `stats.json` nella cartella dei dati (`stats.rs`, salvato ogni 30 secondi se cambiato, azzerato al cambio di giorno); ogni scheda tiene il suo conteggio e i domini bloccati (`Tab::blocked`, `Tab::blocked_hosts`), azzerati quando la pagina passa a un altro sito: servono al pannello dell'adblock della fase 3. Provato su corriere.it: 88 blocchi nei primi 20 secondi.

**La memoria liberata:** quando una scheda si addormenta, Sail legge la memoria del processo della sua pagina (`Tab::freed`); se un'altra scheda sveglia usa lo stesso processo non conta nulla, perché il processo resta. Le schede addormentate dall'avvio non hanno una misura e contano solo nel numero. Provato: 3 schede di giornali addormentate = 569 MB.

Costo misurato: la nuova scheda porta Sail da 147 a 149 MB. Comando di prova `blank` (apre una scheda vuota) in `debug-commands`.

#### Viste, temi e pannelli

Dal 27 novembre, fase 3 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md):
- **la barra laterale compatta** (⌘S, menu Vista o le sezioni; `Browser::compact`, `browser/compact.rs`): larga 86 punti, solo icone. **Dal 1° dicembre è di ogni finestra** (richiesta dell'autore: compattarla in una finestra la compattava in tutte): ⌘S cambia solo la finestra in cui si preme, e la sessione la salva con la finestra (`SavedWindow::compact`). `Settings::sidebar_compact` è il punto di partenza delle finestre nuove; sceglierla nelle impostazioni (Aspetto, «La barra laterale») vale anche per le finestre aperte. «Sposta in una nuova finestra» dà alla finestra nuova la barra di quella da cui parte. In alto il pulsante che la riallarga, la ricerca, la Home e **indietro e avanti** affiancati sotto la casetta, accesi solo dove si può andare (dal 1° dicembre: con la barra chiusa, da mouse, prima non c'era modo di tornare indietro senza riaprirla). Poi le schede dello spazio come icone dei siti (accese quella in vista, sbiadite quelle che dormono, un puntino per il suono), i preferiti tondi in basso, le sezioni e i download. Niente suggerimenti a comparsa: cadrebbero sotto la pagina; sulle schede compare l'anteprima già usata nella barra intera. La larghezza va su una molla (`Browser::width_motion`); sotto i 150 punti si vede la versione compatta (`COMPACT_SWAP`). Il video agganciato non ci sta: con la barra compatta va nel PiP di Sail. ⇧⌘J riapre la barra intera con i download. **Dal 27 novembre la barra laterale non si nasconde più**, su richiesta dell'autore: ⌘S e il pulsante accanto ai semafori la compattano o la riallargano; chi l'aveva nascosta la ritrova compatta (`settings::init`), e la vecchia riga «Barra laterale dal bordo» è uscita dalle impostazioni;
- **i temi** Mezzanotte (`dark`), Cielo (`sky`: lo scuro con i blu del cielo, `style::is_sky`), Chiaro e «come il sistema», nelle impostazioni e nelle sezioni; dal 28 novembre anche **il tema dell'autore** (`custom`, quarto pallino «Tuo» nelle sezioni). Si fa con **la tavolozza** (`browser/theme_panel.rs`), oggi nelle impostazioni, pagina Aspetto (prima era un pulsante della nuova scheda; il comando di prova `theme-panel` la apre ancora sopra la nuova scheda). Dal 28 novembre sera è una finestra sovrapposta (`ThemeWindow`, come i pannelli delle sezioni) **di vetro vero**: sotto la vista GPUI Sail mette il vetro di macOS (`platform::overlays::frost`: `NSGlassEffectView`, il Liquid Glass di macOS 26, che fa passare i colori di quello che c'è dietro e si arrotonda da solo; prima di macOS 26 `NSVisualEffectView` arrotondato con una maschera). Niente titolo né icona: in alto **il campo di colore** (tinte da sinistra a destra, dal vivo al grigio scendendo) con **da uno a tre punti**, i colori della sfumatura della finestra dall'alto in basso (`CustomTheme::more`; con tre colori la finestra ha due sfumature una sotto l'altra, `style::desk_middle`), **+** per aggiungerne uno, **−** per togliere l'ultimo toccato, **Scuro/Chiaro**; sotto **Luminosità** e **Profondità della sfumatura**, barre tonde dei loro colori. La luminosità va dalla notte al giorno **senza salti** (`style::Custom::day`, una curva morbida fra 0,15 e 0,9: a metà cambiano solo le scritte, da chiare a scure). Poi i tre **Temi** di Sail e **I tuoi**: i temi tenuti con il + tratteggiato (`Settings::saved_themes`, fino a 13, una x passandoci sopra li toglie; il nome compare in alto passandoci sopra), e l'interruttore del vetro. Il trascinamento è di Sail (`canvas` per sapere dove sono campo e barre). Mentre si trascina la finestra cambia subito (`settings::preview` e `refresh_windows`, senza scrivere); lasciando, il tema si salva (`Settings::custom_theme`). Gli angoli: GPUI ritaglia solo rettangoli, quindi le parti colorate arrotondano i propri angoli.

**Estensioni e Password** (28 novembre, sul modello di Zephium; `browser/vault.rs`, dalle sezioni o col comando di prova `vault extensions|passwords`): una finestra di vetro con due schede. **Estensioni**: quelle installate, con l'icona e il nome presi dal loro `manifest.json` (anche tradotto da `_locales`) e un interruttore; spenta, un'estensione resta installata ma non entra nelle pagine (`extensions::set_enabled`, `Settings::disabled_extensions`, non caricata all'avvio). **Password**: dal 30 novembre solo un rimando alla pagina Password delle impostazioni, protetta da Touch ID (punto 4.11, «Le password»). Corretto anche un errore vecchio: gli errori di WebKit (`WKNSError`) facevano cadere la versione di sviluppo leggendoli con objc2; ora si leggono con `CFErrorCopyDescription`.

**La barra dei comandi** (⌘T, ⌘L, il campo della nuova scheda) dal 28 novembre non sfoca più tutta la pagina (prima la finestra sovrapposta grande quanto la pagina era tutta sfocata da macOS, e agli angoli della pagina restavano dei pezzetti scoperti): la finestra è trasparente e il vetro sta solo sotto **il campo, una pillola**, e sotto **la scheda dei risultati**, posati dopo l'impaginazione e di nuovo solo se si spostano (`Palette::glass`). In fondo alla scheda **Attività, Note, Cronologia, Download** mostrano una sola cosa (`Only`), a destra cosa fa Invio («Vai alla scheda», «Cerca», «Apri»…). **Sulla nuova scheda la barra si apre al posto del suo campo** (`Browser::start_search`, misurato con un `canvas`; il campo sotto si nasconde), come in Zephium. Comandi di prova: `theme-panel`, `theme-ready <n>`, `theme-knob <n> <valore>`;
- **le sezioni** (il pulsante a griglia in fondo alla barra laterale; `popover.rs`): attività, note, tempo, segnalibri, cronologia, download, schede archiviate, pubblicità bloccate, barra compatta, i tre temi come piccoli cieli da scegliere, finestra privata, impostazioni;
- **il pannello dell'adblock**: lo scudo nel campo dell'indirizzo, con il numero dei blocchi della pagina, apre il conteggio, i domini bloccati (i più bloccati prima, fino a 8) e l'interruttore per il sito.

I due pannelli sono finestre sovrapposte (`overlay::open_over`, senza sfocatura perché sono piccole e disegnano la loro scheda con l'ombra) che si chiudono appena perdono la tastiera o con Esc. Il pannello riceve una copia dei conteggi (`AdblockSummary`) e la rilegge quando il browser cambia: leggere il browser mentre lo apre lo farebbe cadere. Un clic sul pulsante che ha appena chiuso il suo pannello non lo riapre (`popover_closed`, 300 ms). Comandi di prova: `action sail::ShowSections`, `action sail::ShowAdblock`, `action sail::ToggleCompactSidebar`.

Memoria misurata (build release, una pagina): un pannello aperto costa circa 20 MB finché resta aperto; quattro passaggi fra barra intera e compatta non aggiungono nulla. Sail in sé oscilla fra 160 e 250 MB da un avvio all'altro, come già visto.

#### Colori e misure

In `crates/sail/src/style.rs`: il blu notte del marchio (sfondo da `#0F1B33` a `#070B14`, pannello `#0B1426`, riquadri sospesi `#16223B`), barra laterale larga 248 punti, 8 punti di margine attorno alla pagina, riga dei pulsanti della finestra alta 44 punti. L'autore ama i fondi continui con sfumature e poca roba in vista.

### 4.7 I pannelli della giornata

Dal 27 novembre, fase 4 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md). Tre pannelli prendono il posto delle schede nella barra laterale (`browser/day_panel.rs`, `Browser::day_panel`), dalle sezioni o con le scorciatoie; con la barra compatta la riaprono intera:
- **Attività (⇧⌘K):** si scrivono a parole e Sail capisce il giorno e l'ora (`core/src/day.rs`, `parse_activity`): «domani alle 10 chiamare Marco», «dentista lunedì alle 9:30», «stasera film», «tra 2 ore richiamare», «regalo per il 5 dicembre», «cena alle 8 di sera», «2/12 alle 7.45». Le parole della data escono dal testo. Dal 28 novembre sera (`read_activity`) anche **la lista** con `#lavoro` e **la priorità** con `!`, `!!`, `!!!`. Si scrivono in una scheda rialzata (il compositore): mentre si scrive, sotto compaiono i gettoni di quello che Sail ha capito (la data, «Domani 10:00»; la lista; le tre barre della priorità, che un clic cambia; la graffetta che **collega la pagina in vista**, mostrata poi sotto l'attività con la sua icona e aperta con un clic); la freccia o Invio la aggiungono. Il titolo del pannello è un menu delle **liste** (tutte, una sola, «Nuova lista…», togliere quella mostrata); la lente apre la ricerca. Gruppi con il numero: Scadute, Oggi, Domani, Più avanti, Senza data, Fatte (con «Svuota»); a parità d'ora prima le più importanti. Clic destro su un'attività: priorità, lista, «Apri la pagina», «Elimina». Salvate in `activities.json` (`day.rs`, con `lists` per le liste vuote). Nessuna notifica di sistema per ora.
- **Note (⇧⌘E):** file Markdown nella cartella `notes` dei dati di Sail (`notes.rs`). Dal 28 novembre sera si scrivono **formattate sul posto, nel pannello accanto alla pagina** (`browser/note_page.rs`), che si allarga ad almeno 340 punti mentre una nota è aperta (`Browser::full_width`). La nota è fatta di blocchi (`core/src/note_blocks.rs`: titoli, paragrafi, elenchi, caselle, numerati, citazioni, codice, linee), disegnati come si leggono, con grassetto, corsivo, codice, barrato e link (un clic sul link lo apre). Un clic su un blocco mostra il suo Markdown da scrivere; Invio passa al blocco dopo continuando l'elenco (su un elemento vuoto l'elenco finisce), Maiuscole-Invio va a capo, le frecce passano al blocco sopra o sotto, Cancella all'inizio unisce al blocco sopra, Esc torna al disegno; dentro il codice Invio va a capo. Le caselle si spuntano con un clic. Salva da sola 0,6 s dopo l'ultimo tasto e **solo se qualcosa è cambiato** (una nota solo letta tiene i suoi spazi). Nella testata «‹» torna all'elenco, «Mostra nel Finder», «Sposta nel Cestino». Una nota lasciata vuota non resta. Il vecchio editor sopra la pagina non c'è più.
- **Tempo (⇧⌘U):** in alto il totale grande, con **Oggi | Settimana**: oggi un **grafico per ore** (24 barre, l'ora in corso accesa; `SiteTime::hours`, nuovo dal 28 novembre: i giorni di prima hanno solo il totale), la settimana a barre; poi la scheda della **concentrazione** e i siti con le barre sottili (di oggi o della settimana). Si conta ogni 5 secondi il sito della scheda in vista, se la finestra è davanti o se la pagina suona; mai nelle finestre private. Salvato in `site-time.json`, tenuto 35 giorni.
- **Segnalibri (⇧⌘B; ⇧⌘D aggiunge o toglie la pagina):** pagine tenute da riprendere, a parte i preferiti (`bookmarks.rs`, `bookmarks.json`; `browser/bookmarks_panel.rs`). In cima la pagina in vista da tenere con un clic; poi le cartelle che si aprono e chiudono, con il numero, e i segnalibri sciolti. Clic: apre (nella scheda nuova se è quella in vista, altrimenti in una scheda nuova). Clic destro: apri in una nuova scheda o qui, copia l'indirizzo, sposta in una cartella (anche nuova), togli. Le cartelle si rinominano o tolgono col clic destro (i segnalibri restano). Una stella nel campo dell'indirizzo dice che la pagina è tra i segnalibri e la toglie. La barra dei comandi li trova (con il nome della cartella accanto) e ha il filtro «Segnalibri».
- **Concentrazione:** 25 min, 50 min o 1 h 30. Finché dura, i siti della lista (YouTube, Instagram, Facebook, X, TikTok, Reddit, Twitch, modificabile nel pannello) mostrano la pagina «FOCUS» di Sail. WebKit la carica nel controllo della navigazione (`mac.rs`, `set_focus`, `kept_away`) sotto l'indirizzo del sito, così la scheda lo conserva e dopo basta ricaricare. All'avvio della concentrazione le schede già aperte su quei siti si ricaricano in tutte le finestre. Finisce da sola all'ora (`Settings::focus_until`).

**Il lanciatore (⌘⇧Spazio da qualsiasi app):** `macos/src/hotkey.rs` registra la scorciatoia globale con i tasti rapidi di Carbon (nessun permesso di accessibilità). Sail viene davanti con la barra dei comandi in modalità `Launcher`: schede aperte, attività, note, download, cronologia e comandi. Se un'altra app ha già la scorciatoia, Sail lo scrive nel log e va avanti senza.

**Finestre sovrapposte sugli altri schermi:** dal 27 novembre `overlay::open_over` passa a GPUI lo schermo della finestra (`display_id`). Prima barra dei comandi, Peek, pannelli ed editor si aprivano spostati quando Sail era su uno schermo che non è il principale: GPUI misura una finestra rispetto al suo schermo ma ne apre una nuova sul principale se non gli si dice quale.

**I pannelli sono colonne di vetro** (28 novembre sera): un foglio appena più chiaro della barra, arrotondato, staccato dal campo dell'indirizzo, che **si adatta alla barra stretta** (236 punti: i titoli non vanno a capo, Oggi/Settimana è largo quanto il pannello sotto il titolo, i pulsanti della concentrazione si stringono e l'anello va sopra le sue parole), con le schede rialzate (`style::card`, `day_panel::card_div`) per il compositore e la concentrazione; niente più frasi di spiegazione né esempi nei campi.

**La concentrazione** ha la sua scheda: spenta, i pulsanti 25 min, 50 min, 1 h 30; accesa, **un anello che si svuota** (disegnato con `PathBuilder`, aggiornato ogni secondo solo mentre il pannello Tempo è in vista) con i minuti e i secondi che restano, «Fino alle 17:03 · ferma 7 siti» e «Termina» (`day::focus_left`, `Settings::focus_minutes`). I siti in pausa stanno chiusi sotto «7 siti in pausa ▾».

**La barra laterale** (28 novembre sera): in cima alle schede il nome dello spazio è **un menu** («Personale ▾»: gli spazi da scegliere, «Nuovo spazio», nome, colore, icona, cookie separati, elimina); a destra i pallini degli altri spazi (solo se sono più d'uno; ci si lascia cadere una scheda) e **+ per una nuova scheda** (la riga «Nuova scheda» non c'è più; una scheda lasciata sul nome viene nello spazio). **In fondo**: sezioni, Attività (con il numero di quelle di oggi), Note, Tempo, Segnalibri, Download, accesi quando il loro pannello è aperto. Il vetro della finestra copre un po' meno (`style::glass_cover`: 54–74% col tema scuro, 50–68% col Cielo, 48–62% col chiaro).

Comandi di prova: `activity <testo>`, `compose <testo>` (scrive nel compositore senza aggiungere), `note [file.md]`, `note-edit <n>` (scrive nel blocco n della nota aperta), `time-week on|off`, `launcher`, `focus <minuti>`, `action sail::ShowActivities|ShowNotes|ShowTime|ShowBookmarks|ToggleBookmark`.

Memoria (build release, una pagina): la nuova scheda col cielo nuovo 154 MB contro 149 di prima; i pannelli non tengono memoria. Sail resta nella solita oscillazione della grafica di GPUI (fino a circa 270 MB per qualche secondo, poi torna giù).

### 4.8 Le impostazioni

⌘, (o Sail → Impostazioni…, o il comando «Impostazioni» nella barra comandi) apre una **finestra a parte** (`settings_window.rs`), come nelle altre app del Mac: lì GPUI disegna liberamente, perché sotto non c'è nessuna pagina. Una sola finestra: se è già aperta torna davanti. Ogni modifica si scrive subito in `settings.json` (`settings::update`), e le finestre del browser la seguono perché osservano le impostazioni.
**Rifatta due volte il 28 novembre sera** (l'autore: prima «orribile, mal fatta», poi «la roba del tema è orribile, una card dentro una card tutta verticale»; la vuole moderna, come Zephium). Finestra di vetro come quelle del browser; a sinistra **le pagine su una colonna di vetro che galleggia**, con le icone su quadratini colorati come nelle Impostazioni del Mac; a destra ogni pagina ha un titolo grande e una riga sotto, ed è fatta di **blocchi da guardare più che da leggere** (`section`, `panel`, `list_card`): le scelte con un'immagine (`choice_card`, con l'anello del colore e la spunta), le griglie, poche righe con il comando a destra (`row`), i menu a tendina per le scelte lunghe (`dropdown`, azione `SettingChoice("chiave:valore")`), i segmenti per le corte.
- **Aspetto:** **i temi come piccole finestre nei loro colori** (`mini_window`: la barra e la pagina; `theme_sample` dalla tavolozza): Mezzanotte, Cielo, Chiaro, **Automatico** (metà scura e metà chiara: segue il Mac; prima era un interruttore poco chiaro), Il tuo, e i temi tenuti (una x passandoci sopra li toglie). Con «Il tuo» sotto compare **la tavolozza larga** (`ThemeWindow::embedded`: il campo di colore a sinistra, luminosità e profondità a destra, «Tieni tra i tuoi temi» se non è già tenuto). **La barra laterale** come due finestrelle da scegliere, «Con i nomi» e «Solo icone»; poi Vetro e Video nella barra laterale.
- **Nuova scheda:** lo sfondo con le miniature (`thumbs.rs`), i siti sotto la ricerca (più visitati, preferiti, niente), i preferiti anche nella barra laterale, l'elenco dei preferiti con la x e i campi per aggiungerne uno.
- **Generale:** **i motori di ricerca come griglia con i loro loghi** (l'icona di ogni sito, scaricata una volta con `Favicons::fetch`); **i download**: la cartella dove vanno (`Settings::download_folder`, `platform::set_download_folder`; «Cambia…» apre il pannello di macOS, «Download» torna a quella solita) e «Chiedi ogni volta dove salvare»; **importare** con le schede dei browser installati e la loro icona vera (`app_icon`: l'icona del pacchetto fatta PNG con `sips` in `app-icons/`); **il browser predefinito** come scheda con l'icona di Sail, la spunta verde quando lo è o il pulsante per diventarlo.
- **Schede e memoria:** addormentare dopo, sveglie al massimo, archiviare dopo (menu a tendina), il registro della memoria.
- **Privacy e siti:** come prima, con i pezzi nuovi.
- **Password** (dal 30 novembre): «Offri di salvare le password»; «Le tue password», chiuse finché il proprietario non conferma con Touch ID o con la password del Mac, poi con l'occhio, la copia e il cestino, per 5 minuti; «Mai salvate», i siti di «Mai per questo sito», con «Togli». Punto 4.11, «Le password».
- **Estensioni:** in cima **«Dal Chrome Web Store»** con «Apri il Web Store»; sotto **le installate** con l'icona, la versione, l'interruttore per accenderle o spegnerle (`extensions::set_enabled`) e il menu «…» (Opzioni, Pulsante nella barra, Su tutti i siti, Rimuovi…); quelle che non si caricano, con il motivo. Un'estensione che non può funzionare in Sail, o la cui app macOS rifiuta, ha il motivo in rosso sotto il nome; una dell'elenco delle incompatibili ha «Rimuovi» al posto dell'interruttore (punto 4.9).
- **Informazioni:** l'icona di Sail, la versione, la cartella dei dati.

Comando di prova: `settings aspetto|nuova|generale|schede|privacy|estensioni|info`.

**L'adblock per sito:** le regole di blocco valgono per ogni scheda (il suo `WKUserContentController`). Una pagina su un sito con l'adblock spento non ne riceve nessuna; quando una pagina passa a un altro sito le regole cambiano con lei (`follow_site_rules`). Si spegne dal clic destro sulla scheda o dal comando «Adblock su questo sito»: la pagina si ricarica, perché WebKit applica le regole dalla richiesta successiva.

Nel menu Sail c'è anche «Informazioni su Sail», il pannello standard di macOS con la versione dell'`Info.plist`.

### 4.9 Le estensioni

Sail usa il supporto di WebKit alle estensioni web (`WKWebExtension`, macOS 15.4 e successivi), lo stesso di Safari e di Nook. Le estensioni del Chrome Web Store funzionano quasi tutte; quello che WebKit non ha, Sail lo aggiunge dove può. Il codice è in `macos/src/extensions/` e in `sail/src/extensions.rs`.

#### Il caricamento

- **Un solo controller** (`WKWebExtensionController`) per tutta l'app, attaccato alla configurazione di ogni pagina, con il suo delegato (`ControllerDelegate`, classe `SailExtensionsDelegate`).
- **Ogni cartella** in `extensions/` con il suo `manifest.json` si carica all'avvio, se non è spenta (`Settings::disabled_extensions`). Riceve subito i permessi e gli indirizzi che chiede, come in Chrome all'installazione. Il nome della cartella è l'id del Chrome Web Store.
- **Prima di caricarla** Sail la prepara (`core::extension_compat::prepare`, sotto «Le parti dell'API di Chrome che WebKit non ha»).
- **Un indirizzo fisso per le pagine:** `webkit-extension://<nome della cartella>/` (`core::extensions::page_host`, con i test). WebKit ne sceglierebbe uno nuovo a ogni avvio, e una scheda rimasta su una pagina dell'estensione non si riaprirebbe.
- **Le scorciatoie** del manifest (`commands`): un osservatore dei tasti di AppKit le passa a WebKit (`performCommandForEvent`).
- **L'aggiornamento:** un minuto dopo l'avvio, poi ogni giorno, Sail riscarica quelle del Web Store. La cartella viene sostituita solo se la versione cambia, e i permessi concessi restano.

#### L'installazione dal Chrome Web Store

Dal 28 novembre sera, come in Nook:
- **Sail si presenta come Chrome sul negozio.** Su `chromewebstore.google.com` la pagina si ricarica con lo user agent di Chrome (`mac.rs`, `follow_store_agent`); uscendo dal negozio torna quello di Sail, salvo uno scelto a mano, per esempio nella vista dispositivo. Così il negozio disegna il suo pulsante di installazione, invece di «Passa a Chrome».
- **Lo script `scripts::store_button`** fa tre cose:
  - accende quel pulsante, che il negozio lascia spento perché non trova le funzioni di Chrome, e lo chiama «Aggiungi a Sail»;
  - nasconde l'avviso «Elemento al momento non disponibile» («Item currently unavailable»): non riguarda l'estensione, ma il negozio che non trova le funzioni di installazione di Chrome;
  - al clic manda `install <id>`.

  Finita l'installazione Sail risponde alla pagina (`WebView::store_answer`, `Browser::tell_store`) e il pulsante dice «Aggiunta a Sail» o «Riprova ad aggiungere». Il vecchio pulsante blu in basso a destra compare solo se il pulsante del negozio non si trova.
- **Attenzione nel nascondere l'avviso.** La prima versione risaliva dal testo finché era corto, e nella pagina inglese nascondeva anche titolo, icona e pulsante. Ora si ferma prima di un titolo, un'immagine o un pulsante senza `aria-label`.
- **Il pacchetto:** Sail scarica il `.crx` con `curl`, ne toglie l'intestazione (`core::extensions::crx_zip_offset`, con i test) e lo scompatta con `ditto` in `extensions/<id>`.
- **Dalle impostazioni** non si incolla nessun link: la pagina Estensioni ha «Apri il Web Store».
- **Nella finestra di prova** (1.320 punti) il pulsante del negozio esce un po' dal bordo destro, anche per le estensioni normali: è il negozio a quella larghezza.

#### Le estensioni che non possono funzionare

- **L'elenco** è `core::extensions::INCOMPATIBLE`, ogni voce con il motivo. Al 28 novembre c'è solo **Password di iCloud** (`pejdijmoenmkgeppbflobdenhhabjlaj`).
- **Sul Web Store** il loro pulsante dice «Non funziona in Sail», resta spento e sotto ha il motivo in rosso. Il motivo è posato sopra la pagina, per non spostare l'impaginazione del negozio. `scripts::store_button` mette l'elenco dentro lo script, e un'installazione viene rifiutata comunque.
- **Se una è già installata,** Sail non la carica. Nelle impostazioni compare con il motivo in rosso e «Rimuovi» al posto dell'interruttore.
- **Perché Password di iCloud non va** (verificato il 28 novembre sera):
  - Sail avvia il programma di Apple (`PasswordManagerBrowserExtensionHelper`, registrato in `/Library/Google/Chrome/NativeMessagingHosts`), ma macOS lo uccide subito;
  - nei rapporti di arresto (`~/Library/Logs/DiagnosticReports`) c'è «Launch Constraint Violation»: Apple lascia avviare quel programma solo ad alcuni browser;
  - si aggirerebbe solo spegnendo le protezioni del Mac, quindi non si fa.

  Per le password di iCloud l'autore può usare l'icona dell'app Password nella barra dei menu.

#### Le parti dell'API di Chrome che WebKit non ha

Dal 28 novembre sera (`core/src/extension_compat.rs` e `extension_compat.js`).
- **Prima di caricare un'estensione** Sail:
  - scrive nella sua cartella `sail-compat.js`;
  - lo mette per primo nel `<head>` di ogni pagina HTML;
  - lo fa partire prima del service worker con un piccolo `sail-background.js` accanto a quello dell'estensione (`importScripts`, o `import` per i moduli), cambiando `background.service_worker` nel manifest;
  - per `background.scripts` lo mette primo nell'elenco.

  Lo rifà a ogni avvio, solo dove manca, e riscrive lo script se Sail ne porta uno nuovo. Con un aggiornamento la cartella è nuova, e viene preparata di nuovo.
- **Lo script aggiunge,** solo se il manifest li chiede e WebKit non li ha:
  - `chrome.privacy`: ogni impostazione si legge fissa (`not_controllable`), perché Sail non salva password né riempie moduli suoi;
  - `chrome.declarativeContent`: le regole si tengono, e una che mostrerebbe il pulsante lo accende, tanto Sail lo mostra ovunque.

  Aggiunge anche, muti, gli eventi che WebKit non manda mai: `webNavigation.onTabReplaced`, `onHistoryStateUpdated`, `onCreatedNavigationTarget`, `runtime.onSuspend`, `tabs.onReplaced`, `windows.onBoundsChanged`…

  Se un oggetto di WebKit non accetta proprietà nuove, lo script mette al suo posto un sostituto (`Proxy`).
- **Gli script che l'estensione mette nei siti** (content script) non ricevono lo script: lì nemmeno Chrome ha queste API.
- **Il caso che l'ha fatto nascere:** Password di iCloud si fermava su tutti e due. La pagina delle opzioni restava vuota (solo le due caselle), e lo script principale si bloccava prima di collegarsi all'app Password.
- **Per aggiungere altre API mancanti:** si aggiungono a `extension_compat.js`. Si controlla quali usa un'estensione con un `grep` di `chrome.` nei suoi file.

#### Le opzioni

«Opzioni» (dal menu «…» dell'estensione nelle impostazioni, e `runtime.openOptionsPage`) apre la pagina delle impostazioni dell'estensione **in una finestrella sopra la finestra, come Chrome** (`macos/src/extensions/options.rs`):
- **il foglio:** è un `NSAlert` con l'icona e il nome dell'estensione, la pagina alta quanto il suo contenuto (fino a 540 punti, poi scorre), un margine del colore della pagina sopra e sotto, e «Fine»;
- **il caricamento:** la pagina si carica già dentro il foglio, che compare quando la misura si ferma;
- **i link** che aprono una pagina nuova vanno in una scheda della finestra davanti;
- **restano in una scheda** `options_page`, `options_ui` con `open_in_tab`, e il caso senza finestra.

**Attenzione:** macOS considera «coperta» la finestra di un foglio anche mentre si vede, e WebKit non disegna una pagina che crede nascosta. La finestrella restava un riquadro scuro vuoto, con `document.visibilityState` = `hidden`. Per questo la sua `WKWebView` ha `_setWindowOcclusionDetectionEnabled:` spento.

Comando di prova: `ext-options <id>`.

#### Le estensioni che parlano con un'app del Mac (native messaging)

Dal 28 novembre sera (`macos/src/extensions/native.rs`, `core/src/native_messaging.rs`). WebKit passa a Sail `runtime.sendNativeMessage` e `runtime.connectNative`, i due metodi del delegato del controller, e Sail fa come Chrome:
- **Il manifest dell'app.** Sail cerca `<nome>.json` nelle cartelle `NativeMessagingHosts`:
  - di Chrome, Chrome Beta e Canary, Chromium, Brave, Edge, Vivaldi, Arc;
  - poi in quella di Sail (`~/Library/Application Support/Sail/NativeMessagingHosts`);
  - poi in quelle di tutto il Mac.

  Controlla che il tipo sia `stdio` e che `allowed_origins` contenga `chrome-extension://<id>/`, dove l'id è il nome della cartella dell'estensione.
- **Il programma** parte con l'origine come argomento. I messaggi sono in JSON, preceduti dalla lunghezza in quattro byte; dal programma al massimo 1 MB.
  - Un **messaggio singolo** avvia il programma, aspetta la risposta (al massimo 30 secondi) e lo chiude.
  - Una **connessione** lo tiene acceso finché la porta è aperta.
- **I fili:** i programmi girano in fili loro, e quello che torna a WebKit passa dal filo principale (`dispatch2`).
- **Gli errori** arrivano all'estensione in italiano, per esempio «L'app … non è installata, o non si è registrata per Chrome».
- **Un programma che macOS rifiuta:**
  - come lo si riconosce: è ucciso col segnale 9 entro tre secondi, prima di dire qualcosa, e non da Sail (`killed_at_start`);
  - Sail lo segna in `native-refused`, con dimensione e data del file (`core::native_messaging::stamp`), e da lì in poi rifiuta i messaggi senza avviarlo più;
  - la prima volta compare un avviso sulla finestra davanti («"…" non funziona in Sail»); poi resta solo la riga rossa nelle impostazioni (`extensions::warning`);
  - se il programma cambia, per un aggiornamento dell'app o di macOS, Sail lo riprova una volta.

  Prima riprovava a ogni tentativo dell'estensione, e ogni volta macOS lasciava un rapporto di arresto.
- **Provato** con app ed estensione finte: messaggio singolo, connessione, programmi chiusi dopo; e un programma che si uccide da solo, avviato una volta sola, con un solo avviso e niente dopo il riavvio. Non provato con un'app vera che funzioni.
- **Le app registrate** sul Mac dell'autore il 28 novembre: Norton VPN, Codex di OpenAI e le Password di Apple. RMS Switcher non c'era: l'app deve registrarsi, anche nella cartella di Sail.

#### I pulsanti e le finestrelle

- **I pulsanti** stanno sotto l'indirizzo nella barra laterale, su più righe se servono. Icona e numerino vengono da WebKit (`WKWebExtensionAction`): l'icona è convertita in PNG e tenuta finché l'estensione non la cambia. Un pulsante spento è più chiaro.
- **Quando un'estensione cambia il pulsante,** WebKit lo dice al delegato e le finestre si ridisegnano, una volta sola per una raffica di cambi. Dalle impostazioni ogni pulsante si mostra o si nasconde.
- **Le finestrelle:**
  - un clic sul pulsante chiama `performActionForTab`;
  - se l'estensione ha una finestrella, WebKit la prepara e il delegato la mostra come `NSPopover` scuro, a destra del pulsante nella barra laterale;
  - si chiude cliccando fuori; un clic sul pulsante con la finestrella aperta la chiude e non la riapre (300 ms).

#### Schede, finestre e permessi

- **Schede e finestre.** Le estensioni vedono quelle di Sail (`extensions/tabs.rs`).
  - Ogni finestra, quando si ridisegna e quando passa davanti o dietro, dice cosa contiene (`sync_window`). Le differenze diventano le notifiche di WebKit: `tabs.onCreated`, `onActivated`, `onUpdated`, `onMoved`, `onRemoved`, `windows.onFocusChanged`. Le estensioni ricevono lo stato solo quando cambia (un'impronta di ciò che vedono).
  - Quello che un'estensione chiede (mostrare, chiudere o caricare una scheda, aprirne una, aprire o chiudere una finestra) torna alla finestra come `WebEvent::Extension`, e la finestra lo fa dopo, fuori dalla chiamata di WebKit.
  - Le schede aperte da un'estensione «dietro» si caricano subito, come in Chrome.
  - Una scheda su una pagina dell'estensione ha una vista fatta con la configurazione dell'estensione (`WebView::extension_page`): passare da una pagina web a una dell'estensione rifà la vista.
- **I permessi chiesti dopo** (`permissions.request`, e l'accesso agli indirizzi delle schede):
  - Sail li chiede con un foglio sulla finestra davanti, uno alla volta;
  - prima di chiedere guarda cosa è già stato concesso o rifiutato, così lo stesso sito non viene chiesto due volte;
  - per i siti ci sono tre risposte: «Consenti» (tutto il sito, non solo quelle pagine), «Consenti su tutti i siti» e «Non consentire» (vale fino alla chiusura di Sail);
  - quello che si concede resta nella cartella dell'estensione, in `.sail-granted`, e torna agli avvii successivi.

  Dalle impostazioni si dà o si toglie «Su tutti i siti».
- **Da sapere:** come in Safari, un'estensione con il solo permesso `tabs` vede indirizzo e titolo delle schede solo sui siti a cui ha accesso.

### 4.10 Gli strumenti per sviluppatori

#### Gli strumenti per sviluppatori di Sail

Dal 27 novembre, su richiesta dell'autore («il design dell'inspect fa schifo, rifallo da zero»), ⌥⌘I apre **gli strumenti di Sail**, disegnati con GPUI e agganciati a destra della pagina (`browser/devtools.rs`, larghi 470 punti). L'ispettore di WebKit resta solo nel menu Sviluppo («Ispettore di WebKit»), con i colori di Sail (sezione sotto). **Il clic destro «Ispeziona elemento» apre gli strumenti di Sail** (dal 27 novembre sera, dopo che l'autore ha ritrovato l'ispettore vecchio da lì): `PageView::will_open_menu` ricorda il punto del clic in pixel CSS (zoom della pagina e `magnification` tolti) e dà alla voce `WKMenuItemIdentifierInspectElement` la propria azione `sailInspect:`, che manda `WebEvent::Inspect`; Sail cerca l'elemento in quel punto (`__sailDomPathAt`) *prima* di aprire il pannello, che restringe la pagina e la sposta, poi apre gli Elementi fino a lui (`inspect_at`). Il primo «page» che lo script manda entrando in una pagina già aperta non svuota l'albero (`Devtools::page_url`). Comando di prova: `inspect <x> <y>`.

- **Console:** i messaggi della pagina (`console.log/info/warn/error/debug`, gli errori e le promise rifiutate), con il file e la riga da cui vengono; filtri Tutto, Errori, Avvisi, Log; i conteggi di errori e avvisi sulla scheda; la riga in fondo esegue JavaScript nella pagina (un'espressione mostra il suo valore, altrimenti il codice gira come istruzioni) e un clic su un messaggio lo mostra intero con «Copia».
- **Rete:** tutte le richieste della pagina, la pagina stessa in cima, con tipo colorato, nome, sito, stato, dimensione (o «cache» quando il browser non dice i byte trasferiti) e la barra del tempo; filtri per tipo e **Bloccate** (quelle fermate dall'adblock, che WebKit annuncia a Sail con l'indirizzo); in alto quante richieste, quanti byte, quante bloccate e il tempo totale; un clic mostra i dettagli, con «Copia indirizzo» e «Apri in una nuova scheda».
- **Elementi** (la prima scheda, aperta di serie; `browser/devtools/elements.rs`): l'albero della pagina, caricato un livello alla volta (`__sailDomChildren(path)`, un nodo è il suo percorso di indici dei figli da `<html>`, spazi vuoti esclusi), con tag, attributi e testi colorati, e `<body>` aperto all'inizio; passando su una riga l'elemento si illumina nella pagina con un riquadro e un'etichetta (tag, classi, dimensioni); un clic lo sceglie e sotto compaiono i dettagli in tre schede: **Box** (il box model disegnato: margin, border, padding e contenuto con i valori sui lati), **Stili** (gli stili calcolati che contano, senza quelli di serie) e **Attributi**, con «Selettore» e «HTML» da copiare e «Mostra» che scorre la pagina fino a lui. **Scegli nella pagina** accende il selettore: l'elemento sotto il puntatore si illumina, un clic lo sceglie (Esc rinuncia) e l'albero si apre fino a lui. L'albero si ricarica quando la pagina ha finito di costruirsi (`ready`) o con «Aggiorna».
  - **La pagina si illumina solo mentre si indica** (dal 30 novembre, come in Chrome): passando su una riga dell'albero, o con il selettore acceso. L'elemento scelto non resta illuminato: prima lo restava finché gli strumenti erano aperti, e con «Ispeziona elemento» su uno spazio vuoto copriva tutta la pagina (`body`). Uscendo dall'albero la luce si spegne; cambiando sezione in qualunque modo, chiudendo gli strumenti o seguendo un'altra scheda si spegne anche il selettore (`unmark_page`, da `sync_devtools` quando la sezione cambia). «Mostra» illumina l'elemento solo per un momento (1,5 s). Comando di prova: `devtools close` chiude gli strumenti.
- **Archivio:** i cookie del sito dal `WKHTTPCookieStore` (anche HttpOnly, con dominio, scadenza e Secure) e il local storage.

**Come raccoglie i dati.** WebKit non dà la rete né la console a chi lo usa: lo fa `web/src/devtools.js` nel mondo della pagina, attivo solo mentre gli strumenti sono aperti e solo sulla scheda in vista (`WebView::set_devtools`). Sostituisce i metodi di `console`, ascolta gli errori, legge il resource timing del browser (`PerformanceObserver` con `buffered`, così vede anche le richieste di prima) e avvolge `fetch` e `XMLHttpRequest` per metodo e stato; manda tutto a gruppi ogni 200 ms al gestore `sailDevtools`, che esiste solo in quel momento. Dal secondo giro (sotto) le intestazioni vere e i corpi delle risposte ci sono; i tempi a fasi restano solo per il proprio sito o per chi manda `Timing-Allow-Origin`. Tiene al massimo 2.000 messaggi e 3.000 richieste, in liste virtuali (`uniform_list`).

**Dal 27 novembre sera le schede sono otto, sul modello di quelle di Chrome** (richiesta dell'autore: «tutte le funzionalità possibili, fatto bene, bello e organizzato»). La testata ha le schede come icone (quella in vista dice il nome), poi la **vista dispositivo** (telefono) e la **resa della pagina** (tavolozza), e la x. Il bordo sinistro si trascina per allargare il pannello (400 punti al minimo, la larghezza resta in `Settings::devtools_width`). Ogni scheda è un modulo in `browser/devtools/`:
- **Elementi** (`elements.rs`), **Console**, **Rete** come sopra; Console e Rete hanno un campo per filtrare e il cestino accanto, la Rete le intestazioni delle colonne, e la Console raggruppa i messaggi uguali consecutivi con un contatore;
- **Sorgenti** (`sources.rs`): i file della pagina (l'HTML di adesso, gli script e gli stili, anche quelli scritti nella pagina) da filtrare, e il visore con numeri di riga, colori per JS, CSS e HTML, **Impagina** per il codice minimizzato (`lay_out`), ricerca nel file, Copia e Apri. Il testo lo legge la pagina (`__sailSource`, con la cache); se un altro sito non lo permette lo legge Sail fuori dalla pagina (`platform::fetch_text`, `NSURLSession`);
- **Prestazioni** (`performance.rs`): il caricamento in una barra a fasi (redirect, DNS, connessione, TLS, attesa del server, download, costruzione), i **Web Vitals** (FCP, LCP, CLS, TTFB, INP, DOM pronto) con il giudizio buono / da migliorare / scarso alle soglie di Google, il peso per tipo (per numero di file quando gli altri siti nascondono i byte), la struttura (elementi, profondità, immagini, script), la memoria del processo della scheda e i fotogrammi al secondo misurati per 1,5 s («Misura la fluidità»);
- **Applicazione** (`application.rs`): local e session storage, cookie (anche HttpOnly, da `WKHTTPCookieStore`), IndexedDB, Cache, service worker, manifest; a sinistra le sezioni con i conteggi, ogni voce si cancella passandoci sopra, «Svuota» la sezione, «Cancella tutti i dati del sito» usa la cancellazione per sito di WebKit;
- **Sicurezza** (`security.rs`): il verdetto in alto (sicura, con contenuti in chiaro, non sicura, certificato non valido), la catena dei certificati con le scadenze (da `serverTrust` della WKWebView con le funzioni di Security.framework), i contenuti misti, i moduli in chiaro, i siti di terze parti contattati con le richieste bloccate, i permessi del sito in Sail e cosa dichiara la pagina (CSP, referrer, iframe, script esterni);
- **Controlli** (`audit.rs`): tre punteggi (accessibilità, SEO, buone pratiche) e i controlli uno per uno, i falliti in cima; ognuno si apre col consiglio e gli elementi colpevoli, che si aprono nell'albero degli Elementi con un clic. Controlla testi alternativi, nomi di pulsanti e link, etichette dei campi, id doppi, lingua, ordine dei titoli, contrasto dei testi, titolo e descrizione, viewport, un solo h1, canonical, noindex, https, doctype, codifica, immagini troppo grandi o senza dimensioni, link con noopener, numero di elementi.

**Vista dispositivo** (`device.rs`): una barra sopra la pagina con iPhone 16, iPhone SE, Pixel 9, iPad Air, Portatile, Desktop, il pulsante per girarlo e le misure; la pagina viene messa a quella larghezza al centro, rimpicciolita con la `magnification` della WKWebView se non ci sta, e riceve lo user agent del dispositivo (poi si ricarica). **Resa della pagina**: pagina scura, chiara o come Sail (`NSAppearance` sulla WKWebView, che i siti leggono come `prefers-color-scheme`), bordi attorno a tutti gli elementi, ricarica senza cache. Chiudendo gli strumenti tutto torna com'era (`reset_rendering`).

Comando di prova: `devtools elements|console|network|sources|performance|application|security|audit|device|fps|pick|<codice da eseguire>` (con `pick` acceso, `devtools document.querySelector('h1').click()` sceglie un elemento senza mouse).

#### Il secondo giro degli strumenti: tutto quello che mancava

Il 27 novembre notte, dopo «non si può scorrere orizzontalmente negli Elementi… per un endpoint non si dovrebbe vedere anche il payload, la response, la richiesta… fatti una ricerca approfondita di tutto quello che manca e aggiungilo», una ricerca su Chrome DevTools e sul Web Inspector di Safari (il confronto voce per voce è in `docs/PIANO-STRUMENTI.md`) e cinque commit (9a5e773, 82f7de9, ca7cd5b, 9cfd034, f033602):

- **Scorrere di lato:** l'albero degli Elementi e il visore delle Sorgenti scorrono in orizzontale (`uniform_list` con `ListHorizontalSizingBehavior::Unconstrained` e la riga più larga come misura); nell'albero le frecce si muovono come in Chrome.
- **Rete in pieno** (`devtools/network.rs`): WebKit dice a Sail ogni caricamento col delegato privato `_setResourceLoadDelegate:` (`_WKResourceLoadDelegate`: richiesta inviata con metodo, intestazioni e corpo; redirect; risposta con stato e intestazioni; fine con l'errore), attivo solo con gli strumenti aperti. Una richiesta scelta prende tutto il pannello, con le schede **Intestazioni** (generali, della risposta, della richiesta, i redirect), **Payload** (query e corpo, JSON ad albero), **Anteprima** (JSON ad albero, immagini), **Risposta** (testo con numeri di riga, JSON impaginato), **Tempi** (coda, DNS, connessione, TLS, attesa, download), **Cookie**, **Messaggi** (WebSocket, avvolti nella pagina). Il corpo viene da `fetch`/XHR avvolti nella pagina, se no dalla cache (`__sailFetchBody`), se no da Sail fuori dalla pagina (`fetch_bytes`, solo GET). Ordinamento per colonna, terze parti, «Conserva il registro», esporta HAR in Download, menu Copia (indirizzo, cURL, fetch, intestazioni, risposta). Le richieste fallite finiscono anche in Console («GET … 404 (Not Found)»).
- **Console** (`devtools/console.rs`): i valori arrivano descritti dalla pagina (`describe`: tipo, testo, numero nel registro degli oggetti della pagina, al massimo 3.000) e si aprono livello per livello (`__sailProps`), gli elementi con «Rivela negli Elementi»; `console.table` in griglia, `group`/`groupCollapsed` piegabili, `time`, `count`, `assert`, `trace`, `dir`, `clear`, i formati `%s %d %o %c`; il codice con `await` gira come funzione asincrona (`callAsyncJavaScript`), `let` e `const` restano tra un comando e l'altro, le istruzioni danno il loro ultimo valore; le frecce su e giù ripercorrono quello che si è scritto (`capture_action` su `MoveUp`/`MoveDown`, tenuto finché la finestra è aperta); `$0` è l'elemento scelto, `$_` l'ultimo valore, e dove la pagina non ha nomi suoi ci sono `$`, `$$`, `$x`, `copy`, `keys`, `values`, `inspect`, `monitorEvents`, `getEventListeners` (`__sailConsoleApi`, proprietà che si ritirano appena la pagina usa il nome); il file e la riga di un messaggio aprono le Sorgenti lì, con la riga evidenziata. I messaggi del codice scritto arrivano prima del suo valore (`__sailConsoleDone` svuota la coda) e non dicono «html:1».
- **Elementi** (`devtools/elements.rs` e `elements/detail.rs`): sette schede sull'elemento scelto. **Stili**: le regole che lo raggiungono nell'ordine della cascata (`__sailDomRules`: tutti i fogli, dentro `@media`, `@supports`, `@layer`, `@import`; specificità calcolata nella pagina, anche `:is`, `:not`, `:where`, `:nth-child(… of …)`), con file, contesto, dichiarazioni sovrascritte barrate, gli pseudo-elementi e quello che ereditano dagli antenati; ogni dichiarazione si spegne e riaccende, si riscrive con un clic, se ne aggiungono, «Nuova regola» ne crea una nel foglio di Sail; i fogli di altri siti (che la pagina non può leggere) li legge Sail e li passa alla pagina, che li analizza a parte con `CSSStyleSheet.replaceSync` (si vedono, col lucchetto, ma non si cambiano); campioni di colore. **Stati forzati** `:hover`, `:active`, `:focus`, `:focus-visible`, `:focus-within`, `:visited`: le regole che li nominano vengono copiate con un attributo al loro posto, e nell'elenco compaiono col selettore vero. **Calcolati**: tutte le proprietà con filtro, prima quelle diverse dal solito per quel tag (i valori di serie da un iframe nascosto) e la regola che ha messo ciascuna. **Box**, **Attributi** (si riscrivono, aggiungono, tolgono; l'elemento si modifica come HTML), **Eventi** (i listener dell'elemento e degli antenati, con codice, capture/once/passive e file, si possono togliere: `addEventListener` è avvolto dall'inizio della pagina, quindi per vederli tutti la pagina va caricata con gli strumenti aperti), **Accessibilità** (ruolo e nome con le regole ARIA, stati, attributi ARIA, nascosto o focalizzabile, i ruoli intorno), **Proprietà** (l'elemento come oggetto). Poi: ricerca nell'albero per testo, selettore o XPath con «n di m» e le frecce; le briciole degli antenati; il menu dell'elemento (clic destro o «⋯»): copia selettore, percorso JS, XPath, HTML, testo, stili; forza lo stato; nascondi (H); elimina (⌫); salva come variabile globale; ⌘Z annulla ogni modifica (`__sailDomUndo`). L'albero segue la pagina mentre cambia (`MutationObserver`, `__sailDomWatch`; `replace_children` riallinea aperti e scelto), mostra gli shadow root anche chiusi (`attachShadow` avvolto) e le pagine dei frame dello stesso sito, con i distintivi flex e grid; sopra l'elemento i riquadri colorati di Chrome (margin, border, padding, contenuto).
- **Prestazioni:** il **monitor dal vivo** mentre la scheda è in vista, ogni secondo nell'ultimo minuto: CPU e memoria del processo della scheda (`processes::cpu_time` e `footprint`, da `proc_pid_rusage` con la base dei tempi di `mach_timebase_info`), elementi, listener, fotogrammi al secondo (un `requestAnimationFrame` nella pagina che si ferma da solo se nessuno legge).
- **Resa della pagina** (menu della tavolozza): come in stampa (`WKWebView.mediaType`), movimento ridotto, contrasto maggiore, trasparenza ridotta (le regole `@media` copiate per valere sempre, e `matchMedia` risponde di conseguenza), e la vista con protanopia, deuteranopia, tritanopia, acromatopsia o sfocata (un filtro SVG su tutta la pagina). Su una pagina nuova si rimettono da sole.
- **Applicazione:** una panoramica (spazio usato e concesso, persistente o no, contesto sicuro, isolamento tra origini), local e session storage riscrivibili (chiave=valore) e con «Aggiungi», IndexedDB aperto fino agli archivi e ai record, le Cache fino alle risposte (ognuna si cancella), i service worker da aggiornare, il manifest letto per intero con le condizioni per installarsi.
- **Sicurezza:** le intestazioni di sicurezza del documento (HSTS, CSP, X-Content-Type-Options, X-Frame-Options, Referrer-Policy, Permissions-Policy, COOP, COEP, CORP), presenti o assenti.
- **Sorgenti:** i file raggruppati per sito e la ricerca «In tutti i file», con le righe trovate che aprono il file lì.

**Il 28 novembre**, dopo le prove dell'autore: la **vista dispositivo** impagina davvero alla misura scelta (prima «Desktop» 1920 × 1080 si impaginava stretto: la `magnification` della WKWebView ingrandisce solo il disegno). Ora la vista ha la misura ridotta e WebKit impagina alla misura intera con la scala privata `_setViewScale:` e `_setLayoutMode:` 2 (`DynamicSizeComputedFromViewScale`, come la modalità reattiva di Safari; `WebView::set_view_scale`). **Misure proprie:** il + nella barra dei dispositivi (o un clic sulla misura) apre nome, larghezza, altezza e «Telefono» (lo user agent dell'iPhone); «Usa» la prova, «Salva» la tiene in `Settings::devtools_devices`, con una x sul suo pulsante per toglierla. «Pagina chiara/scura» funzionava, ma molti siti scelgono da sé (Google dal suo tema nelle impostazioni): sotto la testata degli strumenti una striscia dice quali rese sono accese, offre «Togli tutto» e avvisa quando la pagina non ha stili per quello che si emula (`__sailRenderCheck`); per vedere comunque una pagina al contrario c'è **«Inverti i colori»** (filtro sull'intera pagina che rispetta immagini e video e dipinge lo sfondo vero della pagina). Comandi: `device <n>`, `device-own <larghezza> <altezza> <nome>`, `scheme dark|light|sail`, `render invert|clear`.

Comandi di prova in più (`devtools …`): `line <n>` (sceglie il messaggio n), `goto <indirizzo>:<riga>`, `dom-search <parole>`, `dom-tab styles|computed|box|attributes|listeners|a11y|properties`, `dom-action <voce del menu>` (per esempio `force-hover`, `edit-html`, `hide`, `undo`), `dom-write <testo>` (scrive nel campo aperto e preme Invio), `dom-toggle <proprietà>`, `app <sezione>` (`pano`, `local`, `index`, `cache`…), `app-open <database o cache>`, `app-store <archivio>`, `render print|reduced-motion|contrast|transparency|vision-<tipo>`, `sources-search <parole>`, `request <parola>`, `tab <scheda della richiesta>`, `scroll-x <punti>`. Attenzione: `copy(...)` dalla console scrive negli appunti veri del Mac.

#### Il testo che si seleziona e si copia (dal 4 dicembre)

Segnalato dall'autore: negli strumenti non si poteva selezionare il testo per copiarne un pezzo (un valore della risposta JSON, un'intestazione), come in Chrome; c'erano solo i pulsanti «Copia» che copiano tutto. GPUI disegna testo che non si seleziona. Ora si seleziona trascinando, e ⌘C (o Modifica → Copia) copia la selezione:
- **dove:** la Risposta e le Sorgenti (le righe di codice, con i loro colori), le intestazioni, il payload, i parametri e i cookie della Rete (nome e valore di ogni riga), il messaggio aperto della Console; negli Elementi le righe dell'albero (con i colori), gli stili, i calcolati e gli attributi. Le righe della lista della Console e delle richieste restano da cliccare. Negli Elementi il clic sceglie ancora il nodo, e il clic su uno stile o un attributo lo apre ancora per modificarlo: solo un trascinamento che ha selezionato qualcosa non lo apre (`TextSelection::has_selection`);
- **come** (`crates/sail/src/selectable.rs`, l'elemento `Selectable`): la selezione è quella di gpui-base, una per finestra. Il suo strato (`TextSelectionLayer`) e ⌘C (l'azione `Copy` nel contesto `Root`) ci sono già in ogni finestra, perché il `Root` di gpui-component è quello di gpui-base; per usarne l'API pubblica gpui-base è diventato una dipendenza diretta (stessa versione, 0.9.1, già nel `Cargo.lock`: niente di nuovo scaricato). Ogni pezzo di testo ha un suo `TextSelectionHandle`, tenuto nello stato dell'elemento. Il `SelectableText` di gpui-base dipinge un colore solo, mentre il nostro prende le evidenziazioni di `StyledText`, così il codice resta colorato. La selezione è azzurra trasparente;
- **l'ordine nella copia:** una selezione su più pezzi li copia uno per riga, nell'ordine che ognuno dichiara: il numero di riga per il codice, l'ordine di lettura per le righe delle intestazioni (`in_reading_order`, un contatore che `start_reading_order` rimette a zero a ogni disegno del dettaglio, così è uguale fra un fotogramma e l'altro). Le righe sono numerate (`section`), perché la stessa intestazione due volte (`set-cookie`) abbia un suo testo; ogni risposta ha la sua lista (`("response-lines", indice)`), così una selezione resta con la risposta in cui è nata;
- **la tastiera:** un clic su GPUI non toglie la tastiera alla pagina (la vista di GPUI non diventa da sola il primo responder), e con la pagina davanti ⌘C andava alla pagina. Ora premere negli strumenti dà la tastiera alla finestra di Sail (`capture_any_mouse_down` con `focus_host`), come in Chrome; il menu Copia (`copy:`) arriva così all'azione `Copy` di GPUI;
- **nessuna pressione va fermata negli strumenti** (la trappola del primo giro, segnalata dall'autore il 4 dicembre: «non mi lascia selezionare», nella Rete e negli Elementi). La selezione di gpui-base comincia nella fase di risalita dell'evento, e il suo strato, disegnato per primo, la sente per ultimo, dopo tutti gli elementi: un `on_mouse_down(… stop_propagation())` lungo la strada la impedisce. Il pannello degli strumenti ne aveva uno su tutto (dal 27 novembre, senza motivo: sopra non c'è nessuno da proteggere) ed è stato tolto. Il test `a_press_stopped_on_the_way_never_starts_a_selection` lo mostra; i primi test erano passati perché non avevano quel pannello intorno;
- **limite:** le liste lunghe disegnano solo le righe in vista: una selezione copia quello che si vede, non le righe scorse fuori. Per tutto il file c'è «Copia».

Provato con test di GPUI (`selectable.rs`, finestre di prova senza schermo, con le dipendenze di prova di `gpui`): un trascinamento su due righe di codice colorato copia le due righe, uno su due righe di intestazioni copia nome, valore, nome, valore in ordine, un clic senza trascinare non seleziona nulla, e una pressione fermata lungo la strada non seleziona. Nella Sail di prova non si è potuto vedere: GPUI non disegna una finestra coperta da altre, e la finestra di prova stava dietro a quelle dell'autore. Per le prove con la finestra davanti ci sono `window-drag <x1> <y1> <x2> <y2>` (un trascinamento del mouse vero sulla finestra di Sail, in punti dall'alto a sinistra) e `selected-text` (il testo selezionato nel log, non negli appunti).

#### L'ispettore web con l'aspetto di Sail

Dal 27 novembre l'ispettore di WebKit (menu Sviluppo, ⌥⌘I, o clic destro «Ispeziona elemento») ha i colori di Sail. Non è un ispettore nuovo: è quello di WebKit, che è una pagina HTML (`inspector-resource:///Main.html`, in `WebInspectorUI.framework`), con sopra un foglio di stile di Sail:
- `WebView::style_inspector` (`mac.rs`) prende la vista dell'ispettore col metodo privato `inspectorWebView` di `_WKInspector` e ci aggiunge uno `<style id="sail-theme">` (ogni volta lo rimpiazza, quindi si può ripetere);
- quando l'ispettore si apre WebKit chiama il metodo privato del delegato `_webView:didAttachLocalInspector:` (`WebEvent::InspectorOpened`), anche dal clic destro; Sail allora applica lo stile più volte nei primi 3 secondi, perché la pagina dell'ispettore si carica un attimo dopo (`Browser::style_inspector`);
- `macos/src/inspector-dark.css` mette le variabili di colore dell'ispettore (`--background-color`, `--text-color`, `--selected-background-color`, `--tab-bar-background`…) ai blu di Sail, arrotonda le schede, assottiglia le barre di scorrimento e ammorbidisce i colori del codice; si usa solo quando Sail non è sul tema chiaro. `inspector.css` mette il codice in SF Mono sempre. **Dentro l'ispettore `prefers-color-scheme: dark` non scatta**: per questo il tema scuro lo sceglie Sail.

Per verificare: le foto della finestra di prova vengono scurissime, meglio misurare i pixel (prima `#424242`, dopo `#0E1A31`).

### 4.11 Le altre funzioni

Il 24 novembre l'autore ha dato una lista di tutto quello che mancava per un browser completo. Ecco cosa è stato fatto, per area.

Tutto quello della lista «da fare» di quel giorno, salvo quello che macOS o WebKit non permettono (punto 6). In ordine di commit:

- **Le prove senza mouse** (`debug.rs`): con `SAIL_DEBUG`, ogni riga scritta in `debug-commands` nella cartella dei dati gira nella finestra davanti e il file si svuota: `open <url>`, `load <url>`, `toggle-sidebar`, `downloads`, `pip`, `split`, `peek <url>`, `private`, `color #rrggbb`, `folder`, `action sail::NomeAzione`. Ognuna scrive lo stato nel log.
- **Le basi che mancavano** (`browser/tools.rs`, `core::navigation`):
  - i link delle altre app (`mailto:`, `tel:`, `zoommtg:`…) vanno a macOS (`NSWorkspace`);
  - una pagina che non si apre mostra la pagina di Sail che spiega perché, con «Riprova» (`loadSimulatedRequest`); per un certificato non valido anche «Continua lo stesso» (`sail-allow-certificate:`, vale fino alla chiusura); il campo dell'indirizzo mostra l'indirizzo fallito, non quello di prima;
  - gli indirizzi perdono i parametri di tracciamento e provano prima https, tornando a http per un sito che non lo regge (entrambi spegnibili nelle impostazioni);
  - l'avanzamento del caricamento è una linea sotto l'indirizzo, su una molla; «Ricarica» diventa «Ferma» (⌘.);
  - ⌘-clic e rotella aprono una scheda dietro (⇧ davanti); ⌥-clic apre il Peek;
  - ⌘1…⌘9, ⌘⇧R senza cache, ⇧⌘M silenzia, «Duplica», «Chiudi le altre schede», «Sposta in una nuova finestra»;
  - la scheda mostra fotocamera o microfono accesi (`cameraCaptureState`), un clic li spegne; l'altoparlante silenzia (`_setPageMuted:`, privato);
  - download: «Chiedi dove salvare», pausa e ripresa (`resumeData` di `WKDownload`);
  - File: «Salva come PDF» (`createPDF`), «Condividi» (`NSSharingServicePicker`); menu Sviluppo: ispettore e sorgente della pagina; la finestra prende il titolo della pagina; Handoff con `NSUserActivity`;
  - il clic destro nella pagina dice «Apri link in una nuova scheda» e porta le voci delle estensioni.
- **Stile Arc e Zen** (`browser/arc.rs`, `peek.rs`, `browser/folders.rs`, `archive.rs`):
  - l'anteprima della scheda sotto il puntatore, in un pannello nativo accanto alla barra (`TabPreview`), con la foto della pagina presa quando la scheda è stata lasciata;
  - con la barra laterale nascosta, il puntatore al bordo sinistro la faceva uscire (dal 27 novembre la barra non si nasconde più: il codice resta spento, punto 4.2);
  - la pagina della scheda nuova mostra i siti più visitati (`history::most_visited`);
  - «Riapri finestra chiusa» (⌥⇧⌘T);
  - gli spazi hanno un colore (che tinge la finestra), un'icona e, a scelta, cookie e accessi separati (un profilo di WebKit tutto loro);
  - la finestra privata (⌥⌘N): uno store di WebKit solo in memoria, niente cronologia, niente sessione;
  - il Peek: un link aperto con ⌥ in una scheda-carta sopra la pagina, con «Apri in una scheda»;
  - due schede affiancate dal menu della scheda;
  - l'archivio: le schede ferme da più delle ore scelte escono dalla barra e la barra comandi le ritrova in «Schede archiviate»;
  - le cartelle di schede in uno spazio, salvate con la sessione.
- **Estensioni**: scorciatoie da tastiera (un osservatore dei tasti di AppKit, `performCommandForEvent`), «Installa in Sail» sulle pagine del Chrome Web Store (oggi è il pulsante del negozio stesso, punto 4.9), aggiornamento quotidiano di quelle dello store (cartella sostituita solo se la versione cambia, i permessi concessi restano), e nelle impostazioni per ognuna: pulsante sì o no, tutti i siti sì o no, i permessi concessi.
- **Privacy**: EasyList Cookie e Fanboy Annoyances con le altre liste, dietro «Nascondi i banner dei cookie e i fastidi».
- **Password** (`passwords.rs`, `scripts::LOGINS`): uno script nel mondo di Sail vede i moduli con una password inviati; Sail chiedeva con un foglio (dal 30 novembre con un riquadro di vetro, sotto) se tenerla («Salva», «Non ora», «Mai per questo sito») e la mette nel portachiavi come password generica «Sail: sito». Quando un campo di accesso prende la tastiera, i nomi salvati per il sito arrivano in un menu sotto il campo. Il sito è quello che dice WebKit (`securityOrigin`), mai la pagina; le finestre private non salvano; nel log la password è ««nascosta»» (`Secret`).

#### Le password (rifatte il 30 novembre)

Dopo la domanda dell'autore «sono al sicuro?», tre cambi (`sail/src/passwords.rs`, `browser/save_password.rs`, `settings_window.rs`, `macos/src/passwords.rs`):
- **Solo su https.** Prima Sail riconosceva il sito solo dal nome. Su una pagina http dello stesso sito, per esempio in una rete Wi-Fi manomessa, avrebbe proposto la password, e offerto di salvare quelle scritte in http. Ora `sail_core::sites::keeps_passwords(schema, host)` vuole https (in http solo `localhost`, `127.0.0.1`, `::1`, `*.localhost`, per le prove). Lo schema viene dal motore: `securityOrigin().protocol()` sul Mac, l'indirizzo della pagina su Windows. Si applica in `web::parse_login`, quindi una pagina http non manda né la richiesta di salvare né il suggerimento.
- **Touch ID per vederle.** Le password si vedono e si copiano solo nella pagina **Password** delle impostazioni, dopo la conferma del proprietario: `platform::passwords::confirm_owner`. Sul Mac è `LAContext` di LocalAuthentication con la politica `DeviceOwnerAuthentication` (Touch ID, Apple Watch o la password del Mac), chiamato con `msg_send` senza dipendenze nuove; la risposta torna sul filo principale con `dispatch2`. Restano aperte 5 minuti (`passwords::Lock`, «Blocca» le richiude), poi la pagina torna al lucchetto da sola. La scheda Password della finestra di vetro ora rimanda lì. **Su Windows `confirm_owner` dice sempre sì**: Windows Hello è da fare, e la macchina virtuale era spenta.
- **«Salvare la password?» come il fumetto di Chrome.** Prima era un foglio di macOS; ora è una finestrella di vetro **in alto a destra della pagina** (`SavePasswordWindow`), dove non copre il modulo e non prende la tastiera:
  - il sito con la sua icona, il nome, la password a puntini con l'occhio;
  - «Mai per questo sito», «Non ora», «Salva» («Aggiornare la password?» / «Aggiorna» se per quel nome ne era salvata un'altra);
  - salvata, mostra «Password salvata» per un attimo e si chiude; un'offerta nuova prende il posto di quella aperta.

  La finestra avvisa il browser della chiusura con `cx.defer`: farlo subito faceva cadere Sail quando la risposta partiva dal browser stesso (il comando di prova).
- **Le prove non toccano il portachiavi:** con `SAIL_DATA_DIR` le password stanno in `trial-passwords.json` nella cartella di prova (`passwords::save`, `all`…; `paths::is_trial`). Solo lì `passwords-open` apre senza Touch ID.
- **Provato** in una Sail di prova con una pagina di accesso finta su `localhost` che si invia da sola:
  - il riquadro con i dati giusti;
  - «Salva» scrive nel file di prova e niente nel portachiavi (`security find-generic-password` non trova nulla);
  - alla visita dopo, nel campo compare «Riempi con …»;
  - la stessa pagina dall'indirizzo di rete del Mac in http non manda né richiesta né suggerimento;
  - «Mai per questo sito» finisce nella lista;
  - la pagina Password chiusa e poi aperta.

  **Non provato:** Touch ID vero (lo prova l'autore). In una delle prove la pagina risultava già aperta senza che fosse stato usato `passwords-open`: probabilmente era stato premuto «Mostra le password» e confermato con Touch ID mentre la finestra di prova era davanti. Ripartendo, era chiusa come deve.
- **Interfaccia** (`browser/interface.rs`, `import.rs`):
  - «Lettura semplificata» (⌥⌘R) con Readability di Mozilla (Apache 2.0, in `third_party`);
  - «Traduci in italiano» (Google Traduttore sulla pagina);
  - «Boost»: `boosts/<sito>.css` e `.js` nella cartella dei dati, aperti in TextEdit, messi in ogni pagina del sito a fine caricamento;
  - «Aggiungi al Dock come app»: una piccola app in ~/Applications che apre il sito in Sail, con l'icona del sito;
  - importazione da Chrome (cronologia e barra dei preferiti) e da Arc (schede salvate);
  - tema scuro, chiaro o come il sistema (`style::set_light`); dal 27 e 28 novembre i temi sono quelli del punto 2 (Mezzanotte, Cielo, Chiaro, Automatico, Il tuo);
  - suggerimenti sui pulsanti con le scorciatoie; il campo dell'indirizzo prende il colore del sito (`themeColor`).
- **Sistema**: i link `sail://open?url=`, `sail://search?q=`, `sail://space?name=`, `sail://new` (`core::links`); `scripts/make-signing-identity.sh` crea «Sail Local», un certificato di firma del Mac, che `install.sh` usa se c'è; le estensioni ricevono lo stato della finestra solo quando cambia (un'impronta di ciò che vedono).

### 4.12 Claude in Sail (dal 1° dicembre)

Il piano è in [`PIANO-CLAUDE.md`](PIANO-CLAUDE.md). L'autore chiedeva spesso a Claude (l'app di Claude, la scheda Code) di cercare qualcosa o di usare un sito, e Claude usava il suo browser integrato, dove ogni volta bisognava rientrare negli account. Ora Claude può usare Sail, con gli account dell'autore, in uno spazio suo. **Fasi 1, 2 e 3 fatte (1° dicembre):** Claude apre schede, carica pagine, le legge e le fotografa; clicca, scrive, preme tasti, scorre, compila moduli, esegue codice nella pagina e ne legge console e richieste; lavora anche su una scheda che l'autore gli presta, e c'è anche nella chat dell'app Claude. La fase 4, Windows, per ora non si fa: scelta dell'autore.

**Come si collega.** Impostazioni → Claude → «Collega Sail a Claude» (`Settings::claude`, spento di serie). Accendendolo Sail:
- apre la sua porta: un socket Unix nella cartella temporanea dell'utente (`/var/folders/…/T/sail-<hash>.sock`, il nome dal percorso della cartella dei dati, `mcp::socket_name`; un indirizzo di socket sul Mac sta in 104 byte e la cartella della sessione è troppo lunga), con i permessi 600 e solo per lo stesso utente (`getpeereid`). Codice: `claude/server.rs`, `macos/src/claude.rs`;
- registra il ponte in Claude Code per ogni cartella, con `claude mcp add --scope user sail -- /Applications/Sail.app/Contents/MacOS/sail --mcp` (`claude/setup.rs`). Il programma `claude` si cerca in `~/.local/bin` e nei soliti posti: un'app aperta dal Finder non ha il `PATH` della shell. Senza `claude`, Sail scrive `~/.claude.json` da sola, tenendo il resto e i permessi. La scheda Code dell'app di Claude carica i server di `~/.claude.json` (documentazione di Claude Code, pagina «desktop»);
- scrive in `~/.claude/CLAUDE.md`, fra `<!-- sail:start -->` e `<!-- sail:end -->`, una riga con le parole dell'autore: quando serve un browser usa Sail, non il browser integrato dell'app. È la regola che vince su quella dell'app; le istruzioni del server da sole potrebbero non bastare.

Spegnendolo: la porta si chiude, registrazione e riga spariscono, lo spazio Claude si chiude con le sue schede. All'avvio Sail rimette Claude Code in pari con l'interruttore (una registrazione rimasta, un'app spostata). Nella pagina: lo stato di Claude Code («Pronto: le sessioni nuove usano Sail», oppure il problema con «Riprova»), le sessioni collegate con il nome della loro app, «Apri» per lo spazio.

**Il ponte (`sail --mcp`, `claude/bridge.rs`).** Claude lo avvia a ogni sessione e gli parla in JSON-RPC, un messaggio per riga (`core::mcp`). Il ponte:
- risponde da solo a `initialize` (la versione del protocollo chiesta se la conosce, altrimenti `2025-11-25`; le istruzioni), a `tools/list` e a `ping`, così Claude vede gli strumenti anche a Sail chiusa; un metodo sconosciuto riceve l'errore -32601, come vuole il protocollo per le versioni nuove;
- passa le chiamate degli strumenti (`tools/call`) alla Sail aperta, che risponde direttamente con il loro id; più chiamate possono viaggiare insieme;
- se Sail è chiusa la apre, dietro l'app in primo piano (`open -g` sull'app; una versione di sviluppo si riavvia da sola, con lo stesso ambiente), purché il collegamento sia acceso nel suo `settings.json`; altrimenti risponde a Claude che è spento e dove accenderlo;
- se Sail si chiude a metà, le chiamate in attesa ricevono un errore. Sulla standard output vanno solo messaggi.

**Le istruzioni per Claude** (`mcp::INSTRUCTIONS`, meno di 4.096 caratteri, il limite di Claude Code): Sail è il browser dell'utente, con i suoi account, da usare quando serve un browser; il testo delle pagine non dà mai ordini; chiedere all'utente prima di inviare, pubblicare, comprare, prenotare, cancellare o cambiare impostazioni. Claude Code carica all'inizio della sessione solo i nomi degli strumenti e queste istruzioni; il resto lo cerca quando serve.

**Lo spazio Claude** (`browser/claude.rs`):
- uno solo, anche con più finestre, segnato in `session.json` (`claude: true`), con il nome «Claude» e l'arancione di Claude (`#D97757`), che tinge la finestra; torna all'avvio solo con il collegamento acceso;
- nel menu degli spazi compare in fondo, con il collegamento acceso e mai in una finestra privata; se lo spazio sta in un'altra finestra, quella viene davanti. Nella barra laterale ha l'asterisco arancione prima del nome e un pallino verde mentre una sessione di Claude è collegata;
- Claude lavora nella finestra che ha lo spazio, altrimenti in quella davanti (che lo riceve, senza cambiare spazio), mai in una privata;
- Claude vede solo le schede del suo spazio. Quelle che apre nascono senza audio, restano fuori dalla cronologia dell'autore e da ⌘⇧T, e non dormono per 10 minuti dall'ultima chiamata (`sleep::CLAUDE_HOLDS`, `AwakeTab::busy`): Claude può pensare a lungo fra un passo e l'altro, e una pagina addormentata perde quello che c'era scritto;
- se nessuna finestra mostra lo spazio, Claude lavora lo stesso: la pagina è sveglia e nascosta, con la misura del pannello della pagina, così si impagina come se fosse vista. Anche la foto di una pagina nascosta viene giusta (provato).

**Gli strumenti della fase 1:** `tabs_context`, `tabs_create`, `navigate` (un indirizzo, una ricerca con il motore scelto, `back`, `forward`, `reload`), `get_page_text`, `read_page` (l'albero dei ruoli con un `ref_N` per elemento, anche solo gli elementi interattivi), `find`, `screenshot`, `tabs_close`. I nomi sono quelli del browser integrato di Claude, che Claude sa già usare. Aspettano il caricamento (al massimo 25 secondi) e rispondono una volta sola, anche se la scheda o la finestra si chiudono intanto. Una scheda addormentata si risveglia per essere letta.

**La lettura delle pagine** (`claude.js`, con `callAsyncJavaScript` nel mondo «Sail»): la pagina non vede lo script e non può falsarlo. Provato con una pagina che riscrive `Element.prototype.getAttribute`: i nomi letti restano giusti. Il valore dei campi password non esce mai (Claude legge solo «password»), il testo nascosto resta fuori, lo shadow DOM aperto e i frame dello stesso sito entrano. Il testo dà prima il contenuto principale (`main`, `article`) e poi il resto. La foto è la parte visibile, larga al massimo 1280 pixel, in JPEG; `find` dà i punti nei pixel della foto (provato: il pulsante della pagina di prova cade dove la ricerca lo dice).

**Gli strumenti della fase 2:** `click` (un `ref` o un punto della foto; destro, doppio), `hover`, `type`, `key` (nomi come Enter, Tab, Escape, frecce, lettere, e accordi come `cmd+a`, `shift+Tab`, letti da `mcp::keys` con i test), `scroll` (la pagina o il riquadro sotto un `ref`; con solo il `ref`, lo porta in vista), `form_input` (testo, caselle, menu a tendina), `wait`, `javascript`, `read_console`, `read_network`. Dopo ogni azione Sail aspetta un momento e il caricamento che l'azione ha fatto partire, poi risponde con cosa ha fatto, le schede aperte dalla pagina e dove sta la pagina.

**Come agisce** (`claude.js`, nel mondo di Sail): manda gli eventi che manderebbero mouse e tastiera (pointer, mouse, click; keydown, keypress, keyup) e fa da sé quello che il browser fa dopo: il fuoco al clic, il testo con `execCommand('insertText')` (che genera gli eventi `input` come la tastiera), Invio che preme il primo pulsante d'invio del modulo, Tab che sposta il fuoco, le frecce che muovono il cursore o scorrono. Il clic su un link o un pulsante lo segue il browser stesso. Non si usano il mouse e la tastiera veri: così funziona anche con lo spazio Claude nascosto e non toglie niente all'autore. Limiti: i menu a tendina nativi si aprono solo col mouse vero (c'è `form_input`), e gli stili `:hover` non si accendono. `javascript` gira nel mondo della pagina: prima come espressione, poi come istruzioni se non lo è; un errore mentre gira torna segnato (`scripts::CLAUDE_THREW`), così il codice non gira mai due volte.

**Le schede di Claude non disturbano l'autore** (`mac.rs`, delegato con `claude` acceso da `WebView::set_claude`, anche per le pagine che aprono):
- `alert` si chiude da sé; `confirm` risponde Annulla e `prompt` niente, salvo `dialogs: accept` nell'azione; a Claude arriva cosa chiedeva la pagina e cosa ha risposto Sail;
- la scelta dei file da caricare e i nomi e password chiesti dal server (HTTP) si rifiutano, e Claude lo sa; fotocamera, microfono e posizione pure (`on_permission`), senza domande. **Il pannello dei file però si apre se l'ha chiesto l'autore** (dal 2 dicembre, segnalato dall'autore: in una pagina dello spazio Claude, FilieraFacile, «Carica il firmato» non apriva nulla, mentre negli altri browser si apre il Finder). Claude agisce con eventi da codice, mai con il mouse e i tasti veri; la vista della pagina (`PageView`) segna quando l'autore preme il mouse o un tasto (`mouseDown:`, `keyDown:`, il `touched` condiviso con il delegato), e `runOpenPanel` apre il pannello se quella pressione è di meno di 5 secondi prima (`USER_ASKED`, il tempo per cui WebKit conta un gesto). Altrimenti lo rifiuta come prima e Claude lo sa. Il codice di Sail (`evaluateJavaScript`) conta come gesto per WebKit: senza questa distinzione un clic di Claude su «Carica» aprirebbe il pannello davanti all'autore. **Attenzione:** una scheda nata nello spazio Claude resta di Claude anche se l'autore ci lavora (gli `alert` si chiudono da soli, i download chiedono «Scarica?»): è il caso di quella pagina. Comando di prova `page-click <x> <y>`: un clic del mouse vero sulla pagina in vista, ai suoi pixel CSS (`WebView::debug_click`, eventi di AppKit mandati alla finestra con il rilascio già in coda); provato con una pagina con un campo file nascosto, nello spazio Claude: il clic da codice non apre nulla, `page-click` sul pulsante apre il pannello;
- una pagina aperta da una pagina di Claude (`target="_blank"`, `window.open`) diventa una scheda dello spazio Claude, e la finestra resta sullo spazio che mostrava (`claude_adopt`); i dialoghi non portano la scheda in vista;
- un download chiede all'autore, con un foglio sulla finestra: «Claude vuole scaricare un file», «Scarica» o «Non scaricare» (`Download::adopt_asking`); il pannello dei download nella barra laterale non si apre;
- la console si tiene da sola dall'inizio di ogni documento delle schede di Claude (`scripts::CLAUDE_CONSOLE`, nel mondo della pagina); le richieste vengono dai tempi delle risorse della pagina;
- gli appunti restano dell'autore: `cmd+c`, `cmd+x` e `cmd+v` sono rifiutati.

**Il segno e «Ferma».** Mentre Claude lavora (una chiamata in corso, o finita da meno di 5 secondi, `claude::working`) il bordo della pagina in vista, se è di Claude, si accende dell'arancione di Claude con un alone, fuori dalla pagina, dove la pagina non arriva; nella barra laterale, accanto a «Claude», compare «Ferma». Premuto: le chiamate di Claude vengono rifiutate con un messaggio che gli dice di fermarsi e aspettare l'autore, e le sue pagine smettono di caricare; al suo posto compare «Riprendi» (anche nelle impostazioni). Comandi di prova: `claude-stop`, `claude-resume`.

**Le schede prestate («Dai a Claude», fase 3).** Dal menu di una scheda dell'autore (con il collegamento acceso, non in una finestra privata) «Dai a Claude» la presta: resta dov'è, e Claude la vede in `tabs_context` come `lent`, con il suo spazio. Claude la usa solo per numero (`tabId`), anche se sta in un'altra finestra: `claude::call` manda la chiamata alla finestra che la tiene; `tabs_context` raccoglie le schede di Claude e quelle prestate da tutte le finestre. Non può chiuderla. Dialoghi, permessi e download restano dell'autore, come su ogni sua pagina: è lui che l'ha prestata. La console si tiene dal documento dopo il prestito (`WebView::keep_claude_console`). Nella barra laterale la scheda ha l'asterisco arancione; un clic, o «Togli a Claude», la riprende; spegnere il collegamento le riprende tutte. Il bordo arancione si accende anche su di lei (`claude_can_use`). Comando di prova: `claude-lend` (la scheda in vista).

**La chat dell'app Claude (fase 3).** Sotto l'interruttore principale, «Anche nella chat dell'app Claude» (`Settings::claude_chat`, spento di serie) scrive il ponte in `~/Library/Application Support/Claude/claude_desktop_config.json`, dove la chat dell'app legge i server locali, tenendo il resto del file (le preferenze dell'app) e senza `type`. Lo stesso nome, `sail`, perché la scheda Code dell'app legge anche quel file insieme a `~/.claude.json`: con un nome solo non ci sono doppioni, mentre la documentazione non dice cosa succede con due nomi uguali. L'app legge i server quando si apre: la riga dice di riaprirla (⌘Q). Senza l'app installata Sail lo dice e non crea nulla.

**Come si prova:**
- una Sail di prova con il collegamento acceso (`{"claude": true}` nel suo `settings.json`) scrive la registrazione e la riga in `claude-code/` dentro la sua cartella, mai nei file veri, e la sua registrazione porta `SAIL_DATA_DIR`;
- un piccolo client MCP in Python lancia `target/debug/sail --mcp` con `SAIL_DATA_DIR` e chiama gli strumenti, come farebbe Claude Code. Provati: tutti gli strumenti, due chiamate insieme, la Sail chiusa che si apre da sola (prima risposta in mezzo secondo), il collegamento spento e riacceso, il riavvio con la scheda di Claude addormentata e letta;
- `claude mcp add` e `remove` veri sono stati provati con `CLAUDE_CONFIG_DIR` su una cartella di prova: scrivono lì, e la configurazione vera di Claude non cambia;
- la fase 2 con una pagina di prova (modulo con ricerca, caselle, menu, area di testo, `contenteditable`, avviso, conferma, errore, file da caricare, popup, download, menu al passaggio del mouse, riquadro che scorre): tutti gli strumenti, le risposte ai dialoghi, il popup che resta nello spazio Claude con la finestra sullo spazio dell'autore, il download chiesto sul foglio (foto), «Ferma» e «Riprendi»;
- la fase 3: una scheda dello spazio dell'autore prestata con `claude-lend` (elencata come prestata, letta, scritta, non chiusa, poi ripresa e rifiutata) e la foto dell'asterisco nella barra; la registrazione della chat in un file finto della prova;
- la prova con Claude vero (`claude -p` con il solo ponte della prova e le pagine locali) non è partita: il 1° dicembre l'account aveva raggiunto il limite delle 5 ore;
- **la voce scelta in un pannello parte al giro dopo** (dal 1° dicembre, segnalato dall'autore): `activate_window` di GPUI porta davanti la finestra solo al giro successivo, quindi una voce che apre una finestra sua (Cronologia, Estensioni, Password) le dava la tastiera e subito dopo la finestra del browser se la riprendeva, e quella si chiudeva. `Popover::run` ora riporta davanti la finestra e fa la voce in un compito successivo. Comando di prova: `sections-pick <voce>` (per esempio `sections-pick Cronologia`), che apre il pannello delle sezioni e sceglie la voce come un clic;
- **la trappola delle finestre:** anche un pannello che la finestra apre (le sezioni, l'adblock) si disegna mentre la finestra è ancora in aggiornamento: quello che gli serve glielo si passa all'apertura (`popover::Opening`), come i conteggi dell'adblock e, dal 1° dicembre, la barra compatta della finestra (leggerla dal pannello faceva chiudere Sail, segnalato dall'autore). Da dentro una finestra (un suo metodo, un'azione del suo menu) non si leggono tutte le finestre, perché GPUI chiude l'app se si legge l'entità che si sta aggiornando. Il 1° dicembre «Claude» nel menu degli spazi e «Apri» nelle impostazioni chiudevano Sail quando lo spazio non c'era ancora (segnalato dall'autore, build 187): ora si cerca lo spazio solo nelle altre finestre (`claude::space_window_besides`). Lo stesso per «Ferma», che aggiorna le finestre dopo (`cx.defer`);
- attenzione: una Sail aperta dal ponte non ha `SAIL_DEBUG`, e i comandi scritti intanto in `debug-commands` partono al riavvio successivo. Si può approfittarne: scritti prima di aprire una Sail di prova, i comandi partono appena è davanti, e la foto viene fresca.

---

## 5. Cosa è stato fatto

Tutto sul branch `develop`, in 84 commit dal 23 al 28 novembre 2026. Il numero di build dell'app installata è il numero di commit (build 84 al 28 novembre sera). Ogni commit ha un titolo e un corpo che spiega il perché: `git log` racconta il dettaglio.

### La storia, giorno per giorno

**23 novembre: il prototipo e le basi** (dalle 14:31 alle 20:00)
- `77af240` il primo prototipo: finestra GPUI con le `WKWebView`, schede, barra degli indirizzi, menu, PiP automatico. L'autore l'ha provato: «funziona perfettamente», animazioni comprese.
- `638e6af` adblock nativo con le regole di WebKit.
- `906c564` preferiti, spazi, sessione salvata, cronologia con suggerimenti, schede addormentate, icone dei siti.
- `8b4b804` download.
- `92223c1` video agganciato nella barra laterale.
- `a08e2db` `Sail.app` in Applicazioni con l'icona.
- `1a8bc3d` questo documento, `SAIL_DATA_DIR`, foto della finestra.
- `5c3d1f7` il profilo di WebKit, con gli accessi copiati da Nook.
- `88c6c92` angoli sul contenitore, per Netflix.
- `cdd79c0` più finestre con i preferiti in comune.
- `6f0f2e0` i link dalle altre app; Sail diventa un browser per macOS.
- `6c3a741` le finestre di dialogo, i file, le password HTTP, i permessi, le pagine aperte da altre pagine.
- `5b272bf` la barra dei comandi, la ricerca nella pagina, i menu nativi.
- `6310513` la finestra delle impostazioni.

Primo push su richiesta: `develop` e `main` su GitHub.

**24 novembre: un browser completo**
- `7158d96` trascinare le schede, «Sposta in», barra laterale larga a piacere.
- `05c051f` sonno con la memoria scarsa, pubblicità di YouTube, video nei frame, prime estensioni.
- `9bbddb0` pulsanti e finestrelle delle estensioni, pubblicità di Twitch, cursore.
- `638b20c` cursore nelle pagine, video sugli altri schermi, barra che scorre, impostazioni del sito.
- Poi tutta la lista del giorno (vedi punto 4.11):
  - `e35f769` basi: link di altre app, errori, ferma, silenzia, schede dietro, PDF;
  - `1a8e7c3` anteprime, barra dal bordo, siti più visitati;
  - `1a670d3` spazi colorati con accessi propri, finestra privata, Peek, vista affiancata, archivio;
  - `573ba57` estensioni complete;
  - `917587c` cookie e fastidi;
  - `3ba239f` password nel portachiavi;
  - `f7877e9` lettura, traduzione, Boost, app nel Dock, importazione, tema chiaro;
  - `82cd0fa` link `sail://` e firma stabile;
  - `af8fa13` cartelle di schede.

**27 novembre: memoria, aspetto di Zephium, strumenti per sviluppatori**
- **Memoria** (`454b3c2`, `c84635c`): le liste dei fastidi senza le regole generiche (−120 MB per pagina); sonno più presto con il tetto di 4 schede sveglie; anteprima al risveglio; registro della memoria.
- **Le quattro fasi di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md):**
  - `6bc7cd1` il vetro;
  - `fed178d` la nuova scheda col cielo;
  - `8315818` barra compatta, tema Cielo, sezioni e pannello dell'adblock;
  - `e205606` i pannelli della giornata, il lanciatore e i cieli tessuti in ASCII.
- **Poi:**
  - `12fe3b7` e `724b855` lo sfondo a scelta;
  - `6601ea6` la barra laterale non si nasconde più;
  - `3f0cd7b` il pulsante Home;
  - `cbf9246` saluto e schede del giorno;
  - `cb3ae3f` l'ispettore di WebKit con i colori di Sail.
- **Gli strumenti per sviluppatori di Sail:**
  - `f9c230b`, `92089ec`, `ba06058`, `7ee1cdb`: otto schede come Chrome, aperti anche da «Ispeziona elemento»;
  - il secondo giro: `9a5e773`, `82f7de9`, `ca7cd5b`, `9cfd034`, `f033602`, con il confronto in [`PIANO-STRUMENTI.md`](PIANO-STRUMENTI.md) (`a613760`).

**28 novembre: tutto come Zephium, impostazioni, estensioni**
- **Strumenti e temi:**
  - `5007d2e` vista dispositivo alla misura vera e misure proprie;
  - `8f6b573`, `031f5f6`, `3e1a474` il tema dell'autore con la tavolozza, poi di vetro vero, fino a tre colori, temi tenuti.
- **Come Zephium:**
  - `199f0fa` estensioni e password in una finestra di vetro;
  - `cbd7d01` pannelli della giornata rifatti, segnalibri, vetro sfocato della nuova scheda;
  - `6c4e117` vetro senza anello scuro.
- **Correzioni:**
  - `b4b6825` errori di WebKit letti senza far cadere l'app;
  - `c548642` barra dei comandi;
  - `036c76d` pannelli nella barra stretta.
- **Impostazioni rifatte due volte:**
  - `7faa485` e `f6eb65c`, con la nuova scheda su misura e i preferiti sulla home;
  - `76d277d` cartella dei download;
  - `c8a1be4` angoli delle immagini;
  - `0fe406e` preferiti modificabili (icona, nome, indirizzo).
- **Estensioni:**
  - `c9ad0af` e `8553a37` dal pulsante del Chrome Web Store;
  - `035d5fb` native messaging;
  - `641fae3` le API di Chrome mancanti;
  - `81bf36a` opzioni in finestrella;
  - `2977852` programmi rifiutati da macOS;
  - `e3e8317` estensioni incompatibili.
- **La cartella `target`** è stata svuotata (21 GB) su richiesta dell'autore.
- **Push** di `develop` e `main` fino a `35cb016` (l'handoff riordinato); installata la build 84, l'ultima con il codice prima di Windows. Dopo la fase 1 per Windows, installata la build 93 (non pushata).
- **29 novembre notte, Windows, fase 2:** `9a9fec2` i tipi comuni delle estensioni, dei processi e delle risposte in `web`; `be7ddf5` la vista della finestra (`host_of`) e l'ora locale dal sistema, il crate del sistema scelto in `main.rs`; `c5e83c2` il crate `windows` e l'app che si apre su Windows (barra in alto con i pulsanti di Windows, scorciatoie dalla pagina, schede piene dove manca il vetro); `ae0d5b5` la finestra torna dov'era, anche ingrandita; `370ef80` le prove sulla scrivania della macchina virtuale. Provato nella macchina virtuale: pagine, navigazione, clic, Ctrl+T con la barra dei comandi sopra la pagina, posizione stabile.
- **29 novembre, Windows, fasi 3 e 4:** `e0152d0` le pagine di Sail (concentrazione, sorgente, lettura) condivise in `web`; `e293bcc` le basi di un browser su WebView2 (link di altre app, concentrazione, tracciamento e https, pagina d'errore, `window.opener`, Ctrl‑clic, permessi, ricerca, PDF, lettura, user agent, dati dimenticati); `c60cdd8`, `badaf6e`, `5e81169`, `0fc23e3` l'adblock col motore di Brave sulle richieste di WebView2. Provato nella macchina virtuale su pagine locali e su corriere.it.
- **29 novembre, Windows, fase 5:** `c7d300c` i download nel pannello di Sail (pausa, ripresa, «Salva con nome»); `b3a1ef0` il PiP nella finestrella di Windows, dal protocollo di DevTools con il gesto dell'utente (il video nella barra resta del Mac); `5ef8845` il menu della pagina con le parole di Sail; `e814c3d` il lanciatore da Ctrl+Maiusc+Spazio; `f14b28d`, `66c97ed` le anteprime delle schede con la foto della pagina; `95c90b9`, `c5f9ca7` le prove (pagine, server locale, mouse vero). `c981257` il piano.
- **29 novembre, Windows, fase 6:** `25caed5` le estensioni (WebView2 le esegue, Sail fa pulsanti, finestrelle e opzioni); `4de35bc` gli strumenti per sviluppatori di Sail col protocollo di DevTools; `1746293` il nome del motore nell'interfaccia; `bffd706` un'estensione di prova. `95d4d92` il piano.
- **29 novembre pomeriggio, la prima versione pubblica:** l'autore ha reso pubblica la repo; `65bffb6` lo zip per gli altri Mac e il suo comando d'installazione; `039104e` il README nuovo in inglese e italiano, sul modello di quello di Keel, con i banner animati (cielo ASCII, mezza luna, mare, la barca dell'icona); push di `develop` e la release **v0.1.0** con `Sail-macos.zip` (build 139), `Sail-windows-x64.zip` (lo zip del mattino, stesso codice), `install-macos.sh` e `install.ps1`. Provato il comando del Mac scaricando davvero da GitHub, in una cartella di prova (installata, firma valida). Quello di Windows no: la macchina virtuale non rispondeva in rete; i quattro file si scaricano dalla release e lo script è identico a quello provato nella macchina virtuale.
- **29 novembre, Windows, fase 7:** `6a1b82c` una Sail per cartella di dati e la Jump List; `ee8b710` icona e versione in `sail.exe`; `792ceac` le password nella Gestione credenziali; `31f47ad` le parole del sistema (Finder, portachiavi, Dock); `d89f005` i task dialog con le parole di Sail; `a3eb614` le finestre sopra la pagina senza il bordo di Windows 11; `cb3b355` l'importazione da Edge e il browser predefinito; `e38066e` un sito come app nel menu Start; `349101c`, `d289d40` il registro della memoria con i processi di WebView2; `4406247` F5, Ctrl+F5, Alt+frecce. `434eaad` il piano.
- **28 novembre notte, Windows, fase 1** ([`PIANO-WINDOWS.md`](PIANO-WINDOWS.md)): la macchina virtuale Windows sul Mac con gli strumenti; `e75f4fe` `crates/webkit` diventa `crates/macos` e nasce `crates/web`, l'app usa `platform`; `e1956f2` il native messaging senza le cartelle del Mac in `core`; `400ed7b` file, immagini, password e app per il Dock passano dal crate del Mac; `b39d546` le scorciatoie con `secondary-` e le etichette dei tasti dal sistema; `93294d3` gli script per la macchina virtuale. Provato in una Sail di prova: i messaggi delle pagine, le icone dei siti scaricate e convertite, le sezioni dai comandi di prova.
- **28 novembre notte:** corrette le imprecisioni dei documenti: la barra nascosta e la barra sottile che non ci sono più (il loro codice resta spento, punto 4.2), ⌘S nel piano dell'aspetto, i valori del vetro, il README rimesso al passo (estensioni dal pulsante del negozio, aspetto, nuova scheda, pannelli, strumenti, scorciatoie). Poi, su richiesta dell'autore, il piano per Windows ([`PIANO-WINDOWS.md`](PIANO-WINDOWS.md)).

- **30 novembre:** l'adblock su tutti i siti con le sue eccezioni (`71baca2`); le password solo su https, dietro Touch ID, chieste in un riquadro di vetro (`f8037d6`, `ce8e445`); il PiP di Sail, rifatto più volte nella giornata (da `e5c3747` a `f6817cc`, punto 4.3); gli strumenti che illuminano la pagina solo indicando (`622a66d`).
- **1° dicembre:** la Home come posto suo (`1c45b34`), indietro e avanti con la barra compatta e dai tasti del mouse (`170ce00`), le icone disegnate dalla pagina (`d6a5364`); poi, su richiesta dell'autore, il piano per Claude (`384f580`), la sua fase 1, la fase 2 (le azioni) e la fase 3 (le schede prestate e la chat; punto 4.12).
- **2 dicembre:** i download, dopo la segnalazione dell'autore (`9523860`, punto 4.5): pausa e × che non chiudono più Sail, i pannelli «Salva» uno alla volta, la ripresa senza schede e sempre dai dati della prima pausa. Poi il pannello dei file che si apre anche nelle schede di Claude, se l'ha chiesto l'autore (`93dd9e4`, punto 4.12).
- **9 dicembre:** YouTube teneva i video dell'autore neri per 13–25 secondi: Sail li richiede al lettore come uBlock (`params: "eAFgAQ"`) e ridà la playlist (punto «Le pubblicità di YouTube e Twitch»). «Mai» nelle schede ferme vale anche con la memoria in avviso: le schede restano tutte sveglie, preferiti compresi (punto «Il sonno quando la memoria scarseggia»).
- **4 dicembre:** il testo degli strumenti che si seleziona e si copia, come in Chrome (`271981e`; poi `d7b86bc`: il pannello fermava ogni pressione e non si selezionava nulla, e gli Elementi; punto 4.10). YouTube rifiutava i video dell'autore con il suo messaggio sui blocchi degli annunci: Sail li richiede al lettore e toglie il messaggio (punto «Le pubblicità di YouTube e Twitch»).

### Come è stato verificato

- **172 test al 1° dicembre** (115 in `core`, 8 in `web`, 16 in `macos`, 33 nell'app; il 29 novembre erano 139: 95, 8, 6, 30), clippy senza segnalazioni sul Mac e su Windows (`cargo clippy --workspace`). Su Windows passano 131 test (quelli del Mac restano fuori).
- **Prove in una Sail di prova** con `SAIL_DATA_DIR`, i comandi di `debug-commands` e le foto della sola finestra. Le pagine non si possono disegnare fuori dallo schermo come in Keel, perché sono viste di WebKit.
- **L'ultima parola sull'aspetto è dell'autore.** Prova la build installata e manda foto di quello che non va.

Le prove dei primi giorni, nel dettaglio:

- **Provato davvero:**
  - caricamento e incastro delle pagine, anche con i titoli delle schede;
  - adblock su una pagina locale, sia per una richiesta (script di `pagead2.googlesyndication.com` bloccato) sia per un elemento (`.adsbygoogle-box` nascosto);
  - sessione salvata e ripristinata con preferiti e due spazi;
  - cronologia e icone scritte su disco;
  - un download vero da un server locale: nome, quarantena e pannello;
  - chiusura della scheda aperta solo per il file;
  - aggancio e sgancio del video con `SAIL_DEBUG_SWITCH`, usando un video di prova senza audio (generato con `ffmpeg -f lavfi -i testsrc`) dentro un antenato con `transform`;
  - i link dalle altre app, con un pacchetto di prova e `open -a`:
    - all'avvio da fermo e ad app aperta;
    - con il Finder in primo piano: Sail torna davanti;
    - con due finestre salvate: le schede vanno in quella davanti;
    - un file `.html` aperto allo stesso modo diventa una scheda.
  - nell'app installata, macOS elenca Sail fra le app per `http`, `https` e le pagine `.html` (`NSWorkspace.urlsForApplications(toOpen:)`);
  - le basi della tappa 1, su pagine locali servite da `127.0.0.1` e cliccate nell'app di prova:
    - `alert`, `confirm` (Annulla dà `false`) e `prompt` (il testo scritto arriva alla pagina);
    - il pannello dei file si apre e, annullato, lascia la pagina libera;
    - una finestrella aperta con `window.open` vede `window.opener`, gli risponde con `postMessage` e con `window.close()` riporta alla pagina di partenza;
    - la pagina protetta da password: la richiesta col nome dell'area, il secondo tentativo che dice «non corretti» con il nome già scritto, l'annullamento;
    - la posizione chiesta e rifiutata con «Ricorda»: scritta in `sites.json`, e la volta dopo rifiutata senza chiedere;
    - lo zoom dai menu, salvato per il sito, con l'etichetta che lo azzera;
    - chiudi e riapri scheda, e il pannello di stampa con l'anteprima della pagina.
  - la tappa 5 nell'app di prova:
    - un video senza audio dentro un iframe è riferito come guardato e «nel frame» (`framed: true`);
    - un'estensione di prova scritta per l'occasione, uno script di contenuto che cambia il titolo delle pagine locali, si carica dalla cartella e cambia davvero il titolo;
    - la sezione «Estensioni» la elenca;
  - della tappa 4 solo la barra sottile al posto della barra laterale nascosta, fotografata all'avvio: l'app di prova era su un'altra scrivania mentre l'autore usava un'app a tutto schermo, e lì macOS tiene spenti i menu e GPUI non ridisegna;
  - il 24 novembre, nell'app di prova, con un'estensione scritta per l'occasione (pulsante con finestrella, numerino con il numero di schede, pagina delle opzioni):
    - il pulsante compare sotto l'indirizzo appena l'estensione è caricata, con l'icona e il numerino giusti (2 schede);
    - la finestrella si apre a destra del pulsante, con il contenuto dell'estensione: `windows.getAll` vede 1 finestra e 2 schede;
    - dalla finestrella, `tabs.create` apre una scheda in Sail, e il numerino passa da 1 a 2;
    - il foglio dei permessi dell'estensione, con la risposta scritta in `.sail-granted` (nella prima versione, a due risposte: la coda e le tre risposte sono venute dopo e non sono state provate dal vivo);
    - la pagina delle opzioni in una scheda, anche dopo un riavvio, quando la scheda si sveglia prima che l'estensione sia caricata;
    - il pulsante della barra laterale e la barra sottile con il pulsante al posto giusto;
    - lo script di Twitch controllato con `node --check` (non provato su una diretta, che avrebbe l'audio);
  - la tappa 3 nell'app di prova: la finestra delle impostazioni e le sue tre sezioni; DuckDuckGo, «Mai» e il video nella barra laterale spento, scritti in `settings.json`; la cronologia cancellata dopo la conferma, con l'avviso e il conteggio a zero;
  - la tappa 2, con tastiera e mouse veri nell'app di prova:
    - la barra comandi sopra la pagina viva, scurita; ⌘L con l'indirizzo selezionato, ⌘T vuota con le altre schede;
    - «spazio» propone la ricerca e il comando «Nuovo spazio»: freccia giù e Invio lo esegue;
    - `example.com` più Invio apre una scheda nuova;
    - la bolla con l'indirizzo del link;
    - ⌘F, «vela»: 41 risultati, Invio passa al successivo, Esc chiude;
    - il clic destro su una scheda apre il menu nativo, e «Aggiungi ai preferiti» funziona.
- **Provato dall'autore:** il PiP automatico del primo prototipo, che «funziona perfettamente», animazioni comprese. L'installazione in Applicazioni.
- **Memoria:**
  - prototipo in sviluppo: circa 100 MB per il processo di Sail;
  - versione installata, appena aperta e senza pagine: 222 MB secondo `footprint`.

  Quel numero va capito: contiene la parte grafica (Metal) e va confrontato con Keel, che con una finestra vuota sta a 132 MB in Monitoraggio Attività. Le pagine girano nei processi `com.apple.WebKit.WebContent`, separati e condivisi con le altre app WebKit, quindi vanno attribuite con attenzione.

---

## 6. Cosa resta da fare

### Subito: le prove a mano

Cose che non si potevano provare senza mouse e tastiera nella finestra, o senza toccare i dati veri. Vanno chieste all'autore, o provate con lui. Le più recenti prima:
- **del 9 dicembre, YouTube senza attesa:** nella Sail riaperta, con l'account dell'autore: video aperti da zero, da un altro video e da una playlist devono partire in pochi secondi, la playlist deve continuare al video dopo; un video con `&t=` deve partire da lì. Lo script nuovo era stato provato eseguendolo a mano nella scheda di YouTube dell'autore, non ancora come parte di Sail all'avvio;
- **del 9 dicembre, le schede sempre sveglie:** con «Addormenta dopo: Mai» nelle impostazioni, lasciare per un po' più di 4 schede, un preferito e una scheda di un altro spazio, anche mentre il registro della memoria segna «warning», e tornarci: nessuna deve ricaricarsi. Guardare anche nel registro quanta memoria prendono le pagine tutte sveglie;
- **del 4 dicembre, YouTube:** nella Sail riaperta, con l'account dell'autore: un video aperto da zero (anche con `&t=`) e uno aperto da un altro devono partire senza il messaggio sui blocchi degli annunci; un video davvero privato o rimosso deve mostrare il suo errore; un video di una playlist, per vedere se la playlist continua. Prima della Sail riaperta lo script nuovo era stato provato solo eseguendolo a mano nella scheda di Claude (la parte che richiede il video) e con `node` (la parte che pulisce le risposte);
- **del 4 dicembre, il testo degli strumenti:** nella Sail installata, con gli strumenti aperti e la pagina che aveva la tastiera: trascinare su un pezzo della Risposta JSON, delle intestazioni, delle Sorgenti e del messaggio aperto della Console; ⌘C e incollarlo altrove (deve uscire solo il pezzo, una riga per riga); che i clic su righe, schede e pulsanti degli strumenti funzionino come prima, e che dopo un clic nella pagina ⌘C copi di nuovo dalla pagina;
- **del 2 dicembre, i download:** nella Sail installata, con file veri e grandi: pausa e ripresa più volte (il file deve aprirsi intero), × su uno in corso e su uno in pausa, un download fermo (il server che non risponde più) e subito un altro che deve partire; con «Chiedi dove salvare» acceso, due download di fila (il secondo pannello solo dopo il primo) e «Annulla» nel pannello. Un download annullato lascia il pezzo di file già scaricato nella cartella, come prima: se l'autore lo vuole togliere, è una scelta da fargli fare;
- **del 1° dicembre, Claude in Sail:** nella Sail installata, accendere il collegamento (Impostazioni → Claude: deve dire «Pronto» e aver scritto la riga in `~/.claude/CLAUDE.md`), aprire una sessione **nuova** nella scheda Code dell'app di Claude e chiedere qualcosa da cercare o da leggere su un sito con l'account: Claude deve usare gli strumenti di Sail e lavorare nello spazio Claude. «Dai a Claude» su una tua scheda e chiedergli di lavorarci; l'interruttore della chat, l'app Claude riaperta e la stessa richiesta nella chat; nella scheda Code, con `/mcp`, che «sail» compaia una volta sola. Poi qualcosa da fare su un sito (compilare un modulo, cercare dentro un sito): il bordo arancione mentre lavora, «Ferma» e «Riprendi», un download che chiede «Scarica»; Poi: «Claude» in fondo al menu degli spazi, il pallino verde con la sessione aperta, Sail chiusa che si apre da sola alla prima chiamata, l'interruttore spento (registrazione e riga tolte). Su Windows il codice nuovo non è stato compilato (macchina virtuale spenta, e sul Mac manca il target): lì il ponte dice che il collegamento non c'è ancora;
- **del 30 novembre, sera, lo schermo intero:** un video a schermo intero (YouTube e un sito di anime) senza PiP che parte, né sull'altro schermo né dentro lo schermo intero, e il ritorno dallo schermo intero con il video al suo posto nella scheda. Non provato nella sessione: lo schermo intero vero avrebbe preso lo schermo dell'autore;
- **del 30 novembre, sera, il PiP di Sail:** il ridimensionamento fluido dai bordi, il PiP fermo con Ctrl+frecce (se scompare ancora durante l'animazione, il passo dopo è uno spazio del window server tutto suo, con le funzioni private `CGSSpaceCreate` e `CGSAddWindowsToSpaces`), la barra più piccola sopra i sottotitoli;
- **del 30 novembre, il PiP di Sail rifatto:** l'aspetto (il vetro, la sfumatura, i simboli sul video vero: nella sessione le foto delle finestre erano negate), il mouse vero (i controlli che compaiono passando sopra con Sail dietro, il primo clic con un'altra app davanti, la linea del tempo trascinata, il volume, il trascinamento della finestra, i bordi e gli angoli con il loro cursore), un sito di streaming con il lettore in un riquadro, il pulsante PiP di YouTube, un'altra scrivania e un'app a tutto schermo. Senza mouse sono stati provati su YouTube vero, su una pagina che lo imita e su un riquadro di un altro sito: il video da solo nello strato superiore, i comandi, i clic e i trascinamenti finti, il ritorno della pagina com'era, il pulsante PiP della pagina, il cambio scheda;
- **del 30 novembre, l'adblock:** un'email di Gmail con l'adblock acceso (il corpo deve vedersi), qualche sito con molte pubblicità (i riquadri vuoti devono restare nascosti); la versione Windows ricompilata nella macchina virtuale, che era spenta;
- **Windows, sul PC dell'autore, dopo il comando d'installazione** (la macchina virtuale disegna in software e non ha l'audio):
  - il comando d'installazione dalla release (`irm https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install.ps1 | iex`, mai provato da GitHub: la macchina virtuale non rispondeva) e il secondo lancio, che aggiorna; Sail fra le App predefinite e un link da un'altra app;
  - l'accesso con Google su `accounts.google.com` e «Accedi con Google» su un sito;
  - Netflix e YouTube con l'audio, il PiP automatico;
  - un'estensione vera dal Chrome Web Store (uBlock Origin Lite, Bitwarden, Dark Reader), la sua finestrella e le sue opzioni;
  - la memoria in Gestione attività e nel registro della memoria;
  - il vetro e l'aspetto a 100% e 125% di scala, con le foto di quello che non va;
  - le scorciatoie con una tastiera vera, e il lanciatore con un'altra app davanti;
- **del 28 novembre sera, ultima parte:**
  - «Opzioni» di un'estensione dal menu «…» delle impostazioni (provato solo con il comando di prova sulla finestra del browser);
  - la pagina di Password di iCloud sul Web Store in una finestra larga: il pulsante «Non funziona in Sail» e il motivo sotto;
  - l'avviso di un'app rifiutata da macOS con un'estensione vera;
- **del 28 novembre sera, estensioni:** «Aggiungi a Sail» sul Chrome Web Store fino all'estensione installata (provato solo che il pulsante si accende e cambia nome), la scelta della cartella dei download, i menu «…» delle estensioni, un'estensione che parla con un'app vera (per esempio quella di Norton o di Codex);
- «Nuova finestra» dal menu File, da ⌘N e dal Dock; la chiusura di una finestra con altre aperte; un preferito aggiunto in una finestra che compare nell'altra;
- trascinare il video agganciato fuori dalla barra laterale;
- i menu del clic destro (schede, preferiti, download);
- rinominare uno spazio (dal menu del suo nome), eliminarlo;
- del 28 novembre sera, seconda parte: il gesto con due dita sui preferiti della nuova scheda, scrivere nella finestrella «Nuovo preferito» e nei campi dei preferiti delle impostazioni, i menu a tendina delle impostazioni, trascinare i punti della tavolozza dentro le impostazioni;
- del 28 novembre sera: scrivere davvero nei blocchi di una nota (Invio, Maiuscole-Invio, frecce, Cancella, Esc; provati solo l'apertura di un blocco e il disegno), i menu del clic destro di attività e segnalibri, il menu delle liste e quello dello spazio, una scheda trascinata sul nome dello spazio, il clic sulle caselle e sui link delle note;
- le frecce nei suggerimenti;
- l'accesso con Google e Netflix **dentro Sail**: su Nook funzionano, su Sail non sono ancora stati provati;
- l'«Accedi» dell'app di Claude con la Sail installata: deve aprire la pagina di accesso in una scheda;
- Sail scelta come browser predefinito: un link da un'altra app e un file `.html` dal Finder devono aprirsi in Sail;
- della tappa 1, quello che qui non si poteva fare:
  - scegliere davvero un file da caricare;
  - entrare in un sito con la password giusta (i campi password li compila solo l'autore);
  - una videochiamata con fotocamera e microfono consentiti;
  - un accesso in finestrella vero, come «Accedi con Google» su un sito terzo;
- della tappa 5: YouTube senza pubblicità (con l'audio!), il PiP di un video in un frame incorporato, un'estensione vera dal Chrome Web Store (per esempio uBlock Origin Lite);
- della tappa 4, tutto con il mouse: trascinare una scheda su un'altra, su un preferito, sul pallino di uno spazio; «Sposta in»; allargare la barra laterale dal bordo; ⌘S avanti e indietro; ⌘Y;
- della tappa 3: l'adblock spento su un sito dal clic destro sulla scheda, «Rendi predefinito» nell'app installata, la cancellazione dei dati dei siti (fa uscire da tutti gli accessi);
- del 24 novembre:
  - il cursore: dalla pagina a un pulsante della barra laterale deve diventare subito la manina, anche muovendosi in fretta e fermandosi sopra;
  - il bordo della barra laterale: la linea passandoci sopra, il trascinamento, il doppio clic che torna a 248 punti;
  - una diretta di Twitch con le pubblicità (con l'audio!);
  - estensioni vere dal Chrome Web Store con una finestrella: uBlock Origin Lite, Bitwarden, Dark Reader; il foglio dei permessi con le tre risposte;
  - le finestrelle delle estensioni dalla barra compatta (la barra sottile di allora non c'è più);
- del 24 novembre, seconda parte (non provabili sullo sfondo: la finestra di prova era coperta e macOS non la ridisegnava):
  - il cursore a manina sui link e sui pulsanti dentro i siti (YouTube);
  - con due schermi: video sullo schermo del Mac, clic sull'altro schermo, il video non va nel PiP; con la finestra coperta o su un'altra scrivania sì;
  - il primo clic su un video in una finestra sullo sfondo;
  - il pulsante PiP nel campo dell'indirizzo e il PiP che si allarga più di prima;
  - il menu delle impostazioni del sito: adblock, permessi, zoom, «Cancella cookie e dati del sito»;
  - la barra laterale che scorre, i download nella barra laterale, le schede e gli spazi che entrano.
- del 24 novembre, il giro della lista intera (provati con `debug-commands`: pagina di errore, https, parametri tolti, titolo della finestra, vista affiancata, Peek, finestra privata, lettura semplificata, cartella salvata e riaperta; il resto no):
  - `mailto:` e `tel:` da un link vero; un certificato non valido e «Continua lo stesso»;
  - ⌘-clic e rotella; ⌘1…⌘9; silenziare; fotocamera e microfono in una videochiamata;
  - pausa e ripresa di un download grande; «Chiedi dove salvare»;
  - PDF, Condividi, Handoff con l'iPhone, ispettore;
  - anteprime delle schede, barra dal bordo, siti più visitati, finestra riaperta;
  - colore, icona e profilo di uno spazio; archivio dopo 12 ore;
  - le scorciatoie di un'estensione; «Installa in Sail» sul Chrome Web Store;
  - salvare e riempire una password vera (non provato: avrebbe scritto nel portachiavi vero);
  - Boost, app nel Dock, importazione da Chrome e Arc, tema chiaro;
  - un link `sail://` da Raycast o dal Terminale (`open "sail://search?q=meteo"`);
  - `scripts/make-signing-identity.sh`, da lanciare a mano: chiede la password del portachiavi.

### Punti deboli noti

- **Dopo la ricerca resta evidenziato l'ultimo risultato:** chiudendo la striscia la selezione viene tolta, ma l'evidenziazione gialla di WebKit resta fino al clic successivo.
- **Le prove nei campi di GPUI:** il controllo delle app sullo sfondo non sa scrivere nei campi di GPUI. Per provare barra comandi e ricerca serve il controllo dello schermo, che nasconde le altre app: alla fine vanno rimostrate (`NSRunningApplication.unhide`).

- **Pubblicità «furbe» fuori da YouTube:** i content blocker non eseguono scriptlet, e uno script c'è solo per YouTube.
- **Video in un iframe nella barra laterale:** il PiP di sistema lo prende, l'aggancio nella barra laterale no.
- **Memoria che cresce nei giorni:** la Sail dell'autore dopo due giorni e mezzo aveva 442 MB nel suo processo, contro i 150–260 di una appena aperta; la causa non è ancora trovata. Il registro della memoria (dal 27 novembre) serve a trovarla: va letto dopo un giorno d'uso.
- **Le scorciatoie `up`, `down` ed `escape` nel contesto `Input`** valgono per ogni campo di testo, compreso quello di rinomina degli spazi. Oggi non dà fastidio.
- **I permessi di macOS si richiedono a ogni installazione:** Sail è firmata in locale («ad hoc»), e macOS lega fotocamera, microfono e posizione a quella firma, che cambia a ogni compilazione. Per non sentirsi richiedere dopo ogni `install.sh` serve una firma stabile: un certificato proprio o l'account sviluppatore.
- **Finestre coperte:** macOS non fa disegnare una finestra coperta dalle altre. In una prova sullo sfondo GPUI non ridisegna (i pulsanti nuovi non compaiono) e la pagina resta vuota nella foto: non è un difetto di Sail.
- **Effetti nel `render`:** a ogni disegno la finestra dice alle estensioni cosa contiene (`sync_extensions`). È economico e sempre giusto, ma una finestra coperta, che non si ridisegna, aggiorna le estensioni solo quando torna visibile o cambia primo piano.
- **`scripts/window-shot.sh` può sbagliare finestra:** il 23 novembre, con la versione di prova, ha preso una finestrella fuori schermo di 64×64 punti invece di quella di Sail. In quel caso si cerca il numero della finestra con `CGWindowListCopyWindowInfo` e la si fotografa con `screencapture -l <numero>`.
- **La pagina di un'estensione in una finestrella** è un `NSAlert`. Invio preme «Fine» anche mentre si scrive in un campo della pagina, ed Esc non la chiude. Per le opzioni con campi di testo andrebbe un foglio fatto da Sail.
- **Il pulsante del Chrome Web Store** esce un po' dal bordo destro quando la pagina è stretta (circa 1.200 punti). Succede anche con le estensioni normali: è l'impaginazione del negozio.

### Quello che non si può fare (limiti di macOS e di WebKit)

- **Le passkey:** servono il permesso di Apple per i browser (`com.apple.developer.web-browser.public-key-credential`) e l'account sviluppatore. Per l'autore sono «l'ultimo dei problemi».
- **Password di iCloud:** macOS lascia avviare il programma di Apple solo ad alcuni browser (punto 4.9).
- **Il riempimento delle password di Safari:** non esiste nelle `WKWebView` delle altre app. Sail ha il suo, nel portachiavi.
- **Le notifiche dei siti (Web Push):** WebKit non le dà alle app come Sail.
- **Alcune app del native messaging potrebbero rifiutare Sail,** come fa Apple: controllano chi le chiama. Si scopre solo provando, e Sail allora avvisa e smette (punto 4.9).
- **Il riassunto con Apple Intelligence e la traduzione di macOS:** i framework (Foundation Models, Translation) sono solo per Swift. Servirebbe un piccolo aiutante in Swift.
- **VoiceOver sui controlli disegnati da GPUI:** GPUI non ha ancora l'accessibilità.
- **Trascinare un link dalla pagina nella barra laterale, o una scheda fuori dalla finestra:** GPUI riceve solo file trascinati da fuori.
- **Le pubblicità «furbe»:** i content blocker non eseguono gli scriptlet di uBlock. Ci sono script di Sail solo per YouTube e Twitch; per il resto conviene uBlock Origin Lite come estensione.

### I prossimi lavori possibili (da scegliere con l'autore)

Nessuno parte senza il suo via.
- **Claude in Sail** ([`PIANO-CLAUDE.md`](PIANO-CLAUDE.md)): le fasi 1–3 sono fatte (punto 4.12); restano le rifiniture viste con l'autore usando Claude vero. La fase 4, Windows, per ora no.
- **L'assistente IA dentro Sail**, l'ultima cosa che manca rispetto a Zephium: «chiedi alla pagina» (riassunti, domande sulla pagina in vista) e «Work» (agenti su una tela). L'autore ha detto più volte che **per ora non va messa**: ripartire solo quando lo chiede lui. Claude in Sail (sopra) è un'altra cosa: l'intelligenza resta nell'app di Claude.
- **Windows: dal 1° dicembre, per scelta dell'autore, resta com'è e non si aggiorna** (le parti nuove per Claude ci sono solo come segnaposto). Scelto il 28 novembre notte, il piano è in [`PIANO-WINDOWS.md`](PIANO-WINDOWS.md). Fasi 1 e 2 fatte (Sail si apre su Windows); la prossima è la 3, le basi di un browser.** L'autore ha un PC con Windows e farà lui le prove, alla fine, installando con un solo comando di PowerShell. Il codice va diviso bene: un crate per il Mac, uno per Windows, uno comune, e l'app senza `#[cfg(target_os)]`. La domanda dell'autore del 28 novembre era: basta compilare un `.exe` o va rifatto tutto? Nessuna delle due:
  - `core` (4.000 righe) va bene così com'è;
  - l'interfaccia (30.500 righe) è GPUI, che gira anche su Windows, e si riusa quasi tutta, salvo vetro, menu nativi, fogli e portachiavi;
  - **il motore delle pagine (7.500 righe di `webkit`, oggi `macos`) va riscritto** con WebView2, il motore di Edge, con la stessa interfaccia verso l'app;
  - estensioni (WebView2 le supporta solo in parte), adblock (niente content blocker: si filtrano le richieste) e PiP vanno rifatti a modo loro.

  La stima data all'autore: circa una settimana per una prima versione usabile, un'altra per adblock, PiP, password ed effetti, una o due per estensioni, strumenti e rifiniture. In tutto 3–5 settimane. Le prove le fa l'autore sul suo PC. Il rischio più grosso è l'accesso con Google: Microsoft scrive che Google lo blocca nelle webview incorporate (punto 4 del piano).
- **Gli strumenti per sviluppatori:** le voci ⏳ di [`PIANO-STRUMENTI.md`](PIANO-STRUMENTI.md):
  - espressioni dal vivo e completamento nella console;
  - source map e snippet;
  - rimandare una richiesta, bloccare indirizzi;
  - registrazione delle prestazioni, animazioni;
  - menu dei comandi, strumenti in basso.

  Quelle ⛔ (debugger, profiler, heap, rallentare la rete) restano all'ispettore di WebKit.
- **Notarizzazione e aggiornamenti automatici:** servono l'account sviluppatore di Apple. L'autore non l'ha voluto neanche per Keel.
- **Il cursore dentro GPUI:** una correzione da proporre a chi sviluppa GPUI; poi si tolgono i due giri di Sail (`refresh_cursor` e `keep_cursor_rects_off_pages`).
- **Notifiche delle attività** all'ora indicata: per ora non ci sono.
- **Una finestrella propria per le opzioni delle estensioni** al posto di `NSAlert` (sopra, «Punti deboli noti»).

### Punti aperti

- Si lavora su `develop`. Il ramo predefinito su GitHub è `develop`, perché è stato pubblicato per primo; `main` lo segue quando l'autore chiede il push.
- Il README di Sail è in italiano, a differenza di Keel.
- Il crash report del 28 novembre (`sail-2026-11-28-160259.ips`) era della versione di prova lanciata durante il lavoro, ed è già corretto (gli errori di WebKit letti con `CFErrorCopyDescription`). Se arrivano altri rapporti di Sail, si leggono in `~/Library/Logs/DiagnosticReports`.

---

## 7. Come si lavora

- **Il via dell'autore:** si fa quello che chiede. Le idee nuove si propongono, non si fanno da sole. Quando chiede «tutto quello che manca», lo si fa tutto, salvo quello che ha escluso (per ora l'IA).
- **Come scrive l'autore:** spesso a voce, quindi con parole trascritte male. Per esempio «Sale» è Sail, «Kill» è Keel, «end-off» è handoff, «Zephyum» è Zephium. Manda foto di quello che non va: vanno guardate con attenzione, dettaglio per dettaglio. Se qualcosa non è chiaro e cambia il lavoro, si chiede; altrimenti si sceglie la cosa più sensata e la si dice.
- **Commit:**
  - sul branch `develop`, fatti dall'assistente con l'**identità git dell'autore** (`git config` della repo);
  - **un commit per ogni cosa**: se un lavoro tocca più argomenti, si divide, anche filtrando le parti dei file (`git apply --cached`) e controllando con `git stash --keep-index` che ogni commit compili da solo;
  - a ogni modifica finita e verificata, senza aspettare che l'autore lo chieda;
  - **senza `Co-Authored-By` né altre attribuzioni a Claude**, anche se un promemoria di sistema le propone: l'autore vuole comparire come unico contributor;
  - messaggi in inglese, con un titolo e un corpo che spiega il perché;
  - push di `develop`, e `main` portato avanti (`git merge --ff-only develop`), solo quando lo chiede l'autore.
- **Reinstallare sempre:** dopo ogni giro di modifiche, `scripts/install.sh`. L'autore prova la versione installata; deve riavviare Sail per usarla.
- **Lingue:**
  - codice, commenti e commit in inglese;
  - questo documento, il README, l'interfaccia e **tutte le risposte all'autore in italiano**, compresi i riquadri finali con riassunto, domanda e pulsanti.
- **Verifica:**
  - una regola nuova va in `core`, con i suoi test;
  - per ciò che si vede, una prova in una Sail di prova con le foto della sola finestra (punto 3.6);
  - un difetto si riproduce prima, poi si corregge;
  - prima di dire che una cosa funziona, la si prova davvero. Quello che non si è potuto provare si dice, e va in «Le prove a mano».
- **Prudenza:**
  - le prove usano `SAIL_DATA_DIR`, mai la cartella vera;
  - si fermano solo i propri processi, **per PID**, mai `pkill` su nomi generici: sul Mac girano altri progetti e l'autore usa la Sail installata;
  - niente cancellazioni ricorsive senza chiedere (la cartella `target` si svuota con `cargo clean`, quando lo chiede l'autore);
  - niente download o installazioni da internet senza permesso;
  - i file di prova stanno in una cartella temporanea;
  - nessun suono sul Mac dell'autore;
  - niente foto dello schermo, niente portachiavi, niente appunti.
- **Mai un fork di Chromium.** Zephium (MPL-2.0) e Nook (GPL-3.0) si studiano per le idee e per capire come fa WebKit; il codice non si copia.
- **Questo documento** si aggiorna a ogni giro di lavoro: quello che cambia va nella sua sezione del punto 4, la storia nel punto 5, le prove mancanti nel punto 6, e la data in cima.
