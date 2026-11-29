# Sail

Browser personale e leggero per macOS e Windows, scritto in Rust.

- **Interfaccia:** GPUI, il motore grafico di Zed, con gpui-component, come Keel.
- **Pagine:** il motore del sistema, una vista per scheda: la `WKWebView` (WebKit) sul Mac, pilotata con `objc2`; WebView2 (il motore di Edge, parte di Windows) su Windows, con `webview2-com`. Niente Chromium da compilare.

Chi riprende il lavoro legge prima [`docs/HANDOFF.md`](docs/HANDOFF.md): idea, scelte, com'è fatto, cosa è stato fatto e cosa resta.

**Windows:** le otto fasi del piano sono fatte e aspettano le prove sul PC; cosa c'è, cosa è diverso e cosa WebView2 non permette è in [`docs/PIANO-WINDOWS.md`](docs/PIANO-WINDOWS.md).

## Cosa fa

- **Barra laterale:** in alto i **preferiti** (riquadri con l’icona del sito, uguali in tutti gli spazi), poi lo **spazio** corrente con le sue schede. Il nome dello spazio è un menu (gli altri spazi, nuovo spazio, nome, colore, icona, cookie separati, elimina); accanto i pallini degli altri spazi e il `+` per una nuova scheda. In basso le sezioni, Attività, Note, Tempo, Segnalibri e Download.
- **Barra comandi:** ⌘T (per una scheda nuova), ⌘L o un clic sull'indirizzo nella barra laterale (per la scheda in vista) aprono sopra la pagina una barra in cui scrivere un indirizzo o una ricerca Google. Propone le schede aperte, le pagine della cronologia e i comandi di Sail («nuovo spazio», «stampa»…); frecce ↑ ↓ per scegliere, Invio per aprire.
- **Cerca nella pagina:** ⌘F apre una barra in cima alla pagina con il numero dei risultati; Invio e ⇧Invio, o ⌘G e ⌘⇧G, passano da uno all'altro.
- **L'indirizzo dei link:** passando sopra un link, il suo indirizzo compare in basso a sinistra della pagina.
- **Sessione salvata:** preferiti, spazi e schede tornano come li hai lasciati, con la cronologia avanti/indietro di ogni scheda. All’avvio le schede restano addormentate finché non le apri.
- **Schede addormentate:** una scheda ferma da 15 minuti, senza nulla che suona, chiude la sua pagina e libera la memoria; quando la riapri torna dov’era. Nella barra laterale si riconosce perché è più chiara.
- **Adblock nativo:** EasyList, EasyPrivacy ed EasyList Italia convertite in regole di WebKit, che blocca dentro il suo processo di rete senza costo per le pagine. Le liste si aggiornano da sole ogni 4 giorni.
- **Le pubblicità di YouTube e di Twitch** sono saltate da script mirati, perché i content blocker non bastano. Su Twitch, mentre passa una pubblicità, il video arriva per qualche secondo da un flusso di riserva senza pubblicità (lo script «vaft» di TwitchAdSolutions).
- **Estensioni:** si installano dal Chrome Web Store con il pulsante del negozio, che in Sail dice «Aggiungi a Sail»; anche una cartella con un `manifest.json` in `extensions/` si carica. Il loro pulsante, con il numerino, sta sotto l'indirizzo: un clic apre la loro finestrella. Vedono le schede e le finestre di Sail, parlano con le app del Mac (native messaging) e ricevono le parti dell'API di Chrome che WebKit non ha; quando chiedono altri permessi Sail lo chiede a te e ricorda la risposta. Dalle impostazioni si accendono e spengono, e «Opzioni» apre la loro pagina delle impostazioni in una finestrella sopra la finestra. Quelle che non possono funzionare (per ora Password di iCloud) sono segnate sul negozio e non si caricano.
- **Memoria:** quando il Mac ne ha poca, le schede ferme si addormentano prima.
- **Impostazioni (⌘,):** il motore di ricerca (Google, DuckDuckGo, Bing, Ecosia, Kagi, Startpage), dopo quanto addormentare le schede, l'adblock acceso o spento anche per singolo sito, i permessi e lo zoom ricordati, la cancellazione di cronologia e dati dei siti, e il pulsante per fare di Sail il browser predefinito.
- **Download:** finiscono in ~/Downloads, o nella cartella scelta nelle impostazioni (con il nome libero successivo, se c’è già) e sono marcati come scaricati da internet, come fa Safari. La freccia in basso mostra l’avanzamento e apre l’elenco: clic per aprire il file, cartella per vederlo nel Finder.
- **Picture in picture automatico:** se stai guardando un video con l’audio e cambi scheda, il video si **aggancia in basso nella barra laterale** con i suoi controlli. Trascinalo fuori dalla barra laterale e diventa il PiP di sistema, che puoi mettere dove vuoi. Se la finestra non si vede più (coperta, su un'altra scrivania, ridotta a icona) il video va nel PiP di sistema e torna quando la rivedi; un clic su un'altra app o sull'altro schermo non basta. Dal menu Vista si sceglie se usare la barra laterale o sempre il PiP di sistema. Non parte per video muti, in loop o verticali (feed e reel).
- **Schede da trascinare:** una scheda trascinata su un'altra ne prende il posto; sul pallino di uno spazio ci va; fra i preferiti diventa un preferito. Dal clic destro, «Sposta in» la manda in un altro spazio.
- **Barra laterale a piacere:** si allarga trascinando il bordo destro (un doppio clic lo riporta alla larghezza di partenza). Il pulsante accanto ai pallini della finestra, o ⌘S, la compatta a sole icone; lo stesso pulsante la riallarga. Schede, spazi, download e barra comandi entrano con animazioni morbide.
- **Impostazioni del sito:** il pulsante a destra nel campo dell'indirizzo apre adblock, fotocamera, microfono, posizione e zoom del sito, e cancella i suoi cookie e dati. Accanto, quando c'è un video, il pulsante del picture in picture.
- **Download nella barra laterale:** la freccia in basso mostra i download al posto delle schede, come in Zen e Arc.
- **Come Arc e Zen:** anteprima delle schede sotto il puntatore; spazi con colore, icona e accessi separati; cartelle di schede; due schede affiancate; Peek con ⌥-clic; archivio delle schede ferme; pagina della scheda nuova con i siti più visitati; finestra privata (⌥⌘N).
- **Le basi di ogni browser:** pagine di errore chiare, link `mailto:` e `tel:` alle app giuste, ⌘-clic in una scheda dietro, ⌘1…⌘9, Ferma (⌘.), Ricarica senza cache (⇧⌘R), silenziare una scheda (⇧⌘M), fotocamera e microfono in uso, Duplica, Chiudi le altre, Salva come PDF, Condividi, Handoff, ispettore e sorgente (⌥⌘I, ⌥⌘U), download in pausa e ripresa.
- **Privacy:** via i parametri di tracciamento dai link, prima https, banner dei cookie nascosti.
- **Password:** Sail offre di salvarle nel portachiavi del Mac e le riempie dal campo di accesso.
- **Lettura e siti:** lettura semplificata (⌥⌘R), traduzione, Boost (stile e script tuoi per un sito), un sito nel Dock come app.
- **Importa** da Chrome e Arc; **link `sail://`** per Raycast e Alfred.
- **Aspetto:** la finestra di vetro; i temi Mezzanotte, Cielo, Chiaro, Automatico e il tuo, fatto con la tavolozza (fino a tre colori) e tenuto fra i tuoi temi.
- **Nuova scheda:** il cielo dell'ora tessuto in caratteri ASCII (o il quadro dipinto, nessuno sfondo, una tua immagine), il saluto, l'ora, la ricerca, i siti più visitati o i preferiti, e quattro schede del giorno: Bloccati, Oggi, Tempo, Note. «Personalizza» porta alle impostazioni.
- **I pannelli della giornata:** attività scritte a parole («domani alle 10 chiamare Marco», con `#lista` e `!` per la priorità), note in Markdown scritte formattate accanto alla pagina, il tempo sui siti con la concentrazione che mette in pausa i siti che distraggono, i segnalibri.
- **Il lanciatore:** ⌘⇧Spazio da qualsiasi app porta davanti Sail con schede, attività, note, download e cronologia.
- **Strumenti per sviluppatori (⌥⌘I):** disegnati da Sail, con otto schede come in Chrome: Elementi, Console, Rete, Sorgenti, Prestazioni, Applicazione, Sicurezza, Controlli; più la vista dispositivo e la resa della pagina.
- **Registro della memoria:** ogni 15 minuti Sail scrive quanta memoria usano lei e le pagine (menu Sviluppo).
- **Cronologia (⌘Y):** le ultime pagine visitate, da cercare, nella barra comandi.
- **Più finestre:** ⌘N, il menu File o il clic destro sull’icona nel Dock aprono una nuova finestra. Ogni finestra ha i suoi spazi e le sue schede; i preferiti sono in comune. Alla riapertura ogni finestra torna dov’era, anche su un altro schermo.
- **Link dalle altre app:** un indirizzo che un'altra app apre in Sail, per esempio una pagina di accesso, diventa una scheda della finestra in primo piano, e Sail passa davanti. Lo stesso vale per una pagina `.html` aperta dal Finder.
- I link con `target="_blank"`, `window.open` e ⌘‑clic aprono una nuova scheda. Le finestrelle di accesso (per esempio «Accedi con Google») restano legate alla pagina che le ha aperte e, quando si chiudono, Sail torna lì. Il clic destro su una scheda, un preferito, il nome di uno spazio o un download apre il menu dei suoi comandi.
- **Le richieste delle pagine** usano le finestre di macOS: avvisi e conferme, i file da caricare, nome e password chiesti dal server. Per fotocamera, microfono e posizione Sail chiede sito per sito, e può ricordare la risposta.
- **Zoom per sito:** ⌘+ e ⌘− cambiano lo zoom e Sail lo ricorda per quel sito. La percentuale compare nel campo dell'indirizzo; un clic la riporta al 100%.

## Installazione

```bash
scripts/install.sh
```

Compila Sail ottimizzato e lo mette in `/Applications/Sail.app`, con l’icona (`assets/brand`). Dopo ogni modifica basta rilanciarlo: aggiorna l’app senza cancellare nulla. L’icona si ridisegna da `assets/brand/sail-icon.svg` con `scripts/render-icon.swift` e `iconutil`.

Sail si dichiara browser per `http`, `https` e le pagine HTML. Per usarlo come browser predefinito: Impostazioni di Sistema → Scrivania e Dock → Browser web predefinito → Sail.

**Su Windows** si installa e si aggiorna con un comando da incollare in PowerShell, `irm <indirizzo di scripts/windows/install.ps1> | iex`: scarica `Sail-windows-x64.zip` (fatto da `scripts/windows/release.ps1`), la mette in `%LOCALAPPDATA%\Programs\Sail`, crea il collegamento nel menu Start, la registra fra i browser e la avvia. Il browser predefinito si sceglie in Impostazioni → App → App predefinite → Sail.

## Avvio per lo sviluppo

```bash
cargo run -p sail
```

Si possono passare indirizzi o ricerche, uno per scheda:

```bash
cargo run -p sail -- netflix.com "meteo trento"
```

Aiuti per le prove: con `SAIL_DEBUG=1` Sail scrive nel terminale gli eventi delle pagine; con `SAIL_DEBUG_SWITCH=4` passa da solo alla scheda successiva dopo 4 secondi e poi ancora dopo altri 4.

I dati stanno in `~/Library/Application Support/Sail`: `session.json`, `history.sqlite`, `downloads.json`, `settings.json`, le liste dell’adblock e le icone dei siti. Per le prove si usa una cartella a parte con `SAIL_DATA_DIR=/tmp/prova`, così la sessione vera resta intatta.

`scripts/window-shot.sh foto.png` fotografa solo la finestra di Sail, senza il resto dello schermo.

## Scorciatoie

| Tasti | Azione |
|---|---|
| ⌘, | Impostazioni |
| ⌘N | Nuova finestra (anche dal Dock) |
| ⌘⇧W | Chiudi finestra |
| ⌘T | Barra comandi per una nuova scheda |
| ⌘W | Chiudi scheda (un preferito si addormenta soltanto) |
| ⌘⇧T | Riapri l'ultima scheda chiusa |
| ⌘+ / ⌘− / ⌘0 | Ingrandisci / riduci / dimensioni reali |
| ⌘P | Stampa |
| ⌘L | Barra comandi con l'indirizzo della pagina |
| ⌘F / ⌘G / ⌘⇧G | Cerca nella pagina / successivo / precedente |
| ⌘R | Ricarica |
| ⌘[ / ⌘] | Indietro / avanti |
| ⌃⇥ / ⌃⇧⇥ | Scheda successiva / precedente |
| ⌘D | Aggiungi o togli dai preferiti |
| ⌘⇧D | Aggiungi o togli dai segnalibri |
| ⌘S | Compatta o riallarga la barra laterale |
| ⌘⇧H | Nuova scheda (Home) |
| ⌘Y | Cronologia |
| ⌘⇧J | Download |
| ⌘⇧K / ⌘⇧E / ⌘⇧U / ⌘⇧B | Attività / Note / Tempo / Segnalibri |
| ⌘⇧Spazio | Lanciatore, da qualsiasi app |
| ⌘⇧N | Nuovo spazio |
| ⌘⌥N | Finestra privata |
| ⌘⌥⇧T | Riapri l'ultima finestra chiusa |
| ⌘⌥→ / ⌘⌥← | Spazio successivo / precedente |
| ⌘1…⌘9 | Scheda numero 1…9 |
| ⌘. / ⌘⇧R | Ferma / ricarica senza cache |
| ⌘⇧M | Silenzia la scheda |
| ⌘⌥R | Lettura semplificata |
| ⌘⌥I / ⌘⌥U | Strumenti per sviluppatori / sorgente della pagina |
| ⌘⇧P | Picture in picture |

## Com’è fatto

| Percorso | Contenuto |
|---|---|
| `crates/core` | modello senza interfaccia, con i test: barra degli indirizzi, regole del PiP e delle schede addormentate, sessione, cronologia (SQLite), conversione delle liste dell’adblock, nomi dei download, attività e note, estensioni e native messaging |
| `crates/web` | ciò che è uguale su ogni sistema: gli eventi delle pagine e il JavaScript di Sail |
| `crates/macos` | il Mac: le `WKWebView` (creazione, posizione nella finestra, eventi, regole di blocco, estensioni, finestre native sopra la pagina), file, immagini, portachiavi |
| `crates/windows` | Windows, con gli stessi nomi: le WebView2 (pagine, download, estensioni, strumenti col protocollo di DevTools, adblock col motore di Brave), le finestre e le domande di Windows, la Gestione credenziali, una Sail per cartella di dati |
| `crates/sail` | l’app, che non sa su quale sistema gira: finestra, barra laterale, nuova scheda, pannelli della giornata, impostazioni, strumenti per sviluppatori, menu e scorciatoie |

La mappa completa, file per file, è nel punto 3.3 di [`docs/HANDOFF.md`](docs/HANDOFF.md).

Gli script di Sail girano in un *content world* tutto suo: la pagina condivide il DOM ma non può vederli né fingersi Sail.

## Prove

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```
