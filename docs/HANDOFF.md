# Sail — passaggio di consegne

*Scritto il 23 novembre 2026, all'ultimo commit di `develop`.*

Questo documento serve a chi riprende il lavoro su Sail, persona o assistente, senza aver seguito la storia. Spiega:
- che cos'è il progetto e perché esiste;
- perché è fatto così, con le ricerche e le prove che hanno portato alle scelte;
- com'è fatto, fin nei dettagli tecnici che non si capiscono leggendo il codice;
- cosa è stato fatto e come è stato verificato;
- cosa resta da fare;
- come si lavora su questo progetto.

---

## 1. Cos'è Sail e perché esiste

Sail è il **browser personale dell'autore per macOS, scritto in Rust**. I suoi pilastri, nelle parole dell'autore:
- **poca RAM e alte prestazioni:** i browser commerciali occupano quantità folli di memoria anche con poche schede; Sail sospende in modo aggressivo le schede ferme;
- **personalizzazione totale:** uno strumento cucito sul suo modo di lavorare, in cui integrare nel tempo flussi, scorciatoie e automazioni;
- **interfaccia pulita, moderna e curata:** minimale, fluida, senza distrazioni;
- **adblock nativo:** dentro il browser, non come estensione, per caricare più in fretta e consumare meno.

L'autore ha già un IDE personale in Rust, **Keel** (`~/Desktop/MiniPCProgram/Keel`), costruito con le stesse librerie grafiche: Sail ne riprende la tecnica e lo stile.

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

## 2. Com'è fatto

### Le tecnologie

- **Rust 1.100.0** (`rust-toolchain.toml`), edition 2024.
- **GPUI** (`gpui-pre` 0.3.12): il motore grafico di Zed, che disegna con Metal. Con **gpui-component** 0.9.1 per il campo di testo e i menu contestuali, e **gpui-kit-assets** 0.9.1 per le icone Lucide (`AllAssets`, il catalogo completo).
- **objc2** 0.6.5 con `objc2-foundation`, `objc2-app-kit` e `objc2-web-kit` 0.3.2: le chiamate a WebKit e AppKit scritte in Rust, senza Swift né `wry`.
- **adblock** 0.13.6 (il motore di Brave) con la funzione `content-blocking`.
- **rusqlite** 0.43 (con SQLite incluso) per la cronologia.
- `serde`/`serde_json`, `base64`, `url`, `futures`, `raw-window-handle`.
- Strumenti di macOS chiamati come processi: `curl` (liste dell'adblock e icone), `sips` (conversione delle icone in PNG), `xattr` (quarantena dei download), `open`.

Le versioni si aggiornano solo di proposito, e con i test.

### Il repository

| Percorso | Contenuto |
|---|---|
| `crates/core` | il modello senza interfaccia e senza WebKit, tutto con test: `address.rs` (indirizzo o ricerca), `pip.rs` (quando un video va in PiP da solo), `lib.rs` (quando una scheda dorme), `session.rs`, `history.rs` (SQLite), `adblock.rs` (conversione delle liste), `downloads.rs` (nomi liberi e misure in italiano); `examples/convert.rs` misura la conversione di una lista vera |
| `crates/webkit` | tutto ciò che tocca WebKit: `mac.rs` (la `WKWebView` di ogni scheda e il suo delegato), `scripts.rs` (il JavaScript che Sail mette nelle pagine), `rules.rs` (regole di blocco), `downloads.rs` (`WKDownload`), `extensions/` (le estensioni: `mod.rs` controller, pulsanti, finestrelle e permessi; `tabs.rs` le schede e le finestre come le vedono le estensioni), `third_party/` (lo script di Twitch, con la sua licenza), `lib.rs` (gli eventi `WebEvent` e la lettura dei messaggi delle pagine) |
| `crates/sail` | l'app: `main.rs`, `library.rs` (preferiti in comune e sessione di tutte le finestre), `browser/mod.rs` (stato e logica di una finestra), `browser/view.rs` (disegno della barra laterale e del pannello), `adblock.rs`, `services.rs` (cronologia e icone condivise), `downloads.rs`, `settings.rs`, `menus.rs` (menu e scorciatoie), `paths.rs`, `style.rs` (colori e misure) |
| `assets/` | `Info.plist` dell'app, `brand/sail-icon.svg` (l'icona) e `brand/Sail.icns` |
| `scripts/` | `install.sh` (crea `/Applications/Sail.app`), `render-icon.swift` (disegna l'icona dall'SVG), `window-shot.sh` (foto della sola finestra di Sail), `update-twitch.sh` (prende l'ultima versione dello script di Twitch) |

### Come sta una pagina dentro la finestra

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

### Le sovrimpressioni

Sopra la pagina viva stanno quattro cose, ognuna nel modo che ha funzionato:
- **La barra comandi** (⌘T, ⌘L, un clic sull'indirizzo nella barra laterale): una **finestra GPUI figlia** di quella di Sail (`overlay.rs`, `webkit/src/overlays.rs`).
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

### Cosa sente Sail dalle pagine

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
- `media <guardato> <pip> <audio> <in riproduzione>`, solo quando cambia. «Guardato» vuol dire un video in riproduzione, con audio, più largo che alto e non in loop: i feed muti, i reel e gli sfondi animati non contano;
- `icon <url>`: l'icona più grande dichiarata dalla pagina (escluse le SVG), altrimenti `/favicon.ico`;
- `focus` a ogni clic.

### Le pagine aperte da altre pagine

`target="_blank"` e `window.open` ricevono una **vista vera**, creata dentro la chiamata di WebKit con la configurazione che WebKit passa (`WebView::build`). Così la pagina nuova e quella che l'ha aperta si conoscono (`window.opener`). È quello che serve agli accessi in finestrella, come «Accedi con Google» in modalità popup e i pagamenti PayPal: rispondono alla pagina di partenza con `postMessage` e poi si chiudono. Prima Sail apriva una scheda slegata e quei flussi si rompevano.

Le cose da sapere:
- **Identificativi:** la vista nasce prima che la finestra ne sappia qualcosa, quindi l'identificativo delle schede viene da un contatore comune (`sail_core::new_tab_id`). Gli spazi tengono il contatore della finestra.
- **Controller dei contenuti:** la configurazione passata da WebKit porta il controller della pagina di partenza, dove il gestore «sail» è già registrato. Registrarne un secondo con lo stesso nome farebbe chiudere l'app, quindi ogni pagina riceve un `WKUserContentController` suo.
- **La scheda:** finisce in cima allo spazio della pagina di partenza (`Tab::opener`). Quando si chiude, con `window.close()` o a mano, Sail torna alla pagina di partenza.

### Le finestre di dialogo delle pagine

Tutte usano finestre native di macOS agganciate alla finestra (`webkit/src/dialogs.rs`), che stanno sopra la pagina. Hanno l'aspetto scuro anche con il sistema chiaro. Prima di mostrarne una, la pagina manda `Attention` e la sua scheda torna in vista.
- **`alert`, `confirm`, `prompt`:** intitolate «Messaggio da <sito>». Senza queste risposte WebKit annullava: un `confirm` riceveva sempre «no».
- **`<input type="file">`:** il pannello di sistema per scegliere i file (`runOpenPanel`), con selezione multipla e cartelle come chiede la pagina.
- **Nome e password chiesti dal server** (autenticazione HTTP Basic, Digest o NTLM): una finestra con i due campi. Dopo un tentativo sbagliato dice «Nome utente o password non corretti» e ripropone il nome. Le credenziali valgono per la sessione. Senza questa risposta WebKit rifiutava e quei siti non si aprivano.
- **Attenzione:** l'oggetto della richiesta è un `WKNSURLAuthenticationChallenge`, cioè un `NSProxy` che inoltra i messaggi. Nella versione di sviluppo `objc2` cerca i metodi sulla classe del proxy, non li trova e chiude l'app. Sail chiede l'oggetto vero con `forwardingTargetForSelector:` (`real_challenge`).
- **Fotocamera, microfono, posizione:** WebKit manda `Permission` con una risposta che, se nessuno risponde, rifiuta da sola (`PermissionRequest`).
  - Sail guarda se c'è una scelta ricordata in `sites.json`; se no chiede «<sito> vuole usare …», con la casella «Ricorda la scelta per questo sito».
  - La posizione passa da metodi privati di WebKit (`_webView:requestGeolocationPermissionForOrigin:…` e la variante più vecchia `…ForFrame:…`); senza di loro WebKit rifiuta ogni pagina.
  - Per fotocamera e microfono **macOS chiede prima il suo permesso all'app**, e solo dopo WebKit interpella Sail. Le descrizioni d'uso sono nell'`Info.plist`: senza, macOS chiude l'app quando una pagina accende la fotocamera.

### Zoom, stampa e schede chiuse

- **Zoom per sito:** ⌘+ (o ⌘=), ⌘− e ⌘0 seguono i livelli di Safari (`sites::ZOOM_LEVELS`), dal 50 al 300%.
  - Il livello vale per il sito senza `www.` e sta in `sites.json`; il 100% non viene scritto.
  - Ogni finestra osserva il registro (`SiteStore`), così tutte le pagine dello stesso sito cambiano insieme.
  - Quando non è al 100%, la riga in alto mostra la percentuale; un clic la riporta al 100%.
  - Lo zoom di WebKit è il prodotto di due fattori: quello del sito e quello del video agganciato (`set_site_zoom`, `set_dock_scale`).
- **Stampa (⌘P):** `printOperationWithPrintInfo`, come finestra agganciata. La vista di stampa di WebKit nasce senza dimensioni e stamperebbe pagine bianche: Sail le dà quelle della pagina.
- **Riapri scheda chiusa (⌘⇧T):** ogni finestra ricorda le ultime 25 schede chiuse, con la loro cronologia, e le riapre nel loro spazio.
- **Ripristino di macOS spento:** le finestre di Sail non sono «restorable» (`opt_out_of_restoration`). Sail riapre già da sola la sua sessione; dopo una chiusura improvvisa macOS chiedeva anche lui di riaprire le finestre.

### Schede e barra laterale

- **Trascinare le schede** (`on_drag` / `on_drop` di GPUI, `DraggedTab`):
  - lasciata su un'altra scheda ne prende il posto, e quella scende;
  - su un preferito diventa preferito in quel punto, e i preferiti si riordinano per tutte le finestre (`library::move_favorite`);
  - sul pallino di uno spazio, o sulla riga «Nuova scheda», va in cima a quello spazio;
  - nel gruppo dei preferiti, o nella zona «Lascia qui per i preferiti» che compare durante il trascinamento quando non ce ne sono, diventa preferito;
  - un preferito lasciato fra le schede torna una scheda dello spazio.

  Dove atterra lo decide `core::order::landing`, che ha i test. Se si sposta la scheda in vista, la barra laterale la segue nel suo spazio.
- **«Sposta in»** nel menu del clic destro della scheda, con gli altri spazi.
- **La larghezza della barra laterale** si trascina dal bordo destro, fra 220 e 420 punti.
  - Il bordo da prendere è largo 8 punti, dentro la barra laterale: passandoci sopra compare una linea sottile, durante il trascinamento la linea diventa del colore d'accento e il cursore resta quello del ridimensionamento anche sopra la pagina (`set_window_cursor_style` in un `canvas`).
  - Un doppio clic sul bordo torna alla larghezza di partenza, 248 punti (`reset_sidebar_width`).
  - Durante il trascinamento la larghezza vive solo nel browser (`resizing`) e si scrive in `settings.json` al rilascio: le finestre osservano le impostazioni, e riscriverle a ogni movimento sarebbe inutile.
- **Il pulsante della barra laterale** sta dopo i pallini della finestra, a 86 punti dal bordo, nello stesso punto con la barra aperta e con la barra nascosta (`render_sidebar_toggle`): 30 punti, icona da 18. Chiude la barra (`panel-left-close`) o la riapre (`panel-left-open`). Le frecce e «Ricarica» stanno a destra nella riga in alto.
- **⌘S, o quel pulsante, nasconde la barra laterale.** Al suo posto una barra sottile in alto: i pallini, il pulsante per riaprirla, le frecce, l'indirizzo al centro e i pulsanti delle estensioni a destra. Un video agganciato va nel PiP di sistema, e con la barra nascosta i video non si agganciano.
- **Lo scorrimento della barra laterale** segue una molla (`motion::Motion`, con `SpringConfig::step` di GPUI): una sola disposizione per ogni momento, con la «fase» da 0 (barra fuori) a 1 (via). La barra laterale si stringe e scivola a sinistra mentre la barra sottile scende dall'alto; il pannello della pagina sposta i suoi margini con lei. Una molla cambiata a metà riparte da dove si trova, senza scatti. Durante lo scorrimento la pagina si ridimensiona a ogni fotogramma.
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

### Memoria, YouTube, frame incorporati, estensioni

- **Le schede dormono prima quando la memoria scarseggia:** a ogni controllo, ogni 30 secondi, Sail legge la pressione sulla memoria che macOS dà alle app (`kern.memorystatus_vm_pressure_level`, `system::memory_pressure`).
  - Con «avviso» una scheda ferma dorme dopo al massimo un minuto, anche con «Mai».
  - Con «critica» dorme subito, sempre che non sia in vista e non suoni (`core::sleep_wait`, con i test).
- **Le pubblicità di YouTube:** i content blocker non le fermano, perché arrivano con i dati del video. Uno script nel mondo della pagina, solo su youtube.com e all'inizio di ogni documento (`scripts::YOUTUBE_ADS`), fa come gli scriptlet di uBlock:
  - toglie gli annunci (`adPlacements`, `playerAds`…) dal JSON che il lettore legge e scarica;
  - un annuncio che parte lo stesso viene silenziato, portato alla fine e saltato, e poi l'audio torna;
  - nasconde gli spazi pubblicitari.

  Segue l'adblock del sito (`WebView::set_blocking`), dal documento successivo. YouTube cambia spesso: va riguardato quando smette di funzionare.
- **Le pubblicità di Twitch:** sono cucite dentro il flusso video, quindi le liste non le fermano. Sail mette nelle pagine di twitch.tv, nel mondo della pagina e in ogni frame (anche il lettore incorporato in altri siti), lo script «vaft» di TwitchAdSolutions, con licenza MIT (`webkit/src/third_party/`, `scripts::TWITCH_ADS`). Mentre passa una pubblicità, prende il video da un flusso di riserva senza pubblicità, per qualche secondo a qualità più bassa. Segue l'adblock del sito come quello di YouTube. Twitch cambia spesso: `scripts/update-twitch.sh` prende l'ultima versione, poi si rilegge la differenza e si aggiorna il `README.md` di `third_party`.
- **I video nei frame incorporati:** lo script di Sail ora gira in ogni frame, e ognuno riferisce i suoi video con un suo identificativo (`media <frame> …`). Il delegato li somma (`MediaState::combine`) e ricorda il frame che riproduce il video guardato.
  - Il PiP prova prima nella pagina, poi in quel frame.
  - Un video in un frame non si aggancia nella barra laterale (`MediaState::framed`), perché l'isolamento del video lavora sulla pagina: va nel PiP di sistema.
  - Le icone vengono solo dalla pagina.
- **Le estensioni** (WebKit, macOS 15.4 e successivi, `webkit/src/extensions/`):
  - un solo `WKWebExtensionController` per l'app, attaccato alla configurazione di ogni pagina, con il suo delegato (`ControllerDelegate`);
  - ogni cartella in `extensions/`, con il suo `manifest.json`, si carica all'avvio e riceve i permessi e gli indirizzi che chiede, come in Chrome all'installazione;
  - le pagine di un'estensione hanno un indirizzo fisso, `webkit-extension://<nome della cartella>/` (`core::extensions::page_host`, con i test): WebKit ne sceglierebbe uno nuovo a ogni avvio, e una scheda rimasta sulle opzioni non si riaprirebbe.
  - Si installano **dal Chrome Web Store stesso**, come in Nook (dal 28 novembre sera): su `chromewebstore.google.com` Sail si presenta come Chrome (`mac.rs`, `follow_store_agent`: la pagina si ricarica con lo user agent di Chrome, e uscendo dal negozio torna quello di Sail, salvo un altro scelto per esempio nella vista dispositivo), così il negozio disegna il suo pulsante di installazione invece di «Passa a Chrome». Lo script `scripts::STORE_BUTTON` lo accende (il negozio lo lascia spento perché non trova le funzioni di Chrome), lo chiama «Aggiungi a Sail», nasconde l'avviso «Elemento al momento non disponibile» e al clic manda `install <id>`; finita l'installazione Sail risponde alla pagina (`WebView::store_answer`, `Browser::tell_store`) e il pulsante dice «Aggiunta a Sail» o «Riprova ad aggiungere». Il vecchio pulsante blu in basso a destra resta solo se il pulsante del negozio non si trova. Attenzione nel nascondere l'avviso: la prima versione risaliva dal testo finché era corto e nella pagina inglese nascondeva anche titolo, icona e pulsante; ora si ferma prima di un titolo, un'immagine o un pulsante senza `aria-label`. «Item currently unavailable» non riguarda l'estensione: è il negozio che non trova le funzioni di installazione di Chrome; Sail scarica il pacchetto da sé. **Le estensioni che parlano con un'app del Mac** (*native messaging*, dal 28 novembre sera; `webkit/src/extensions/native.rs`, `core/src/native_messaging.rs`): WebKit passa a Sail `runtime.sendNativeMessage` e `runtime.connectNative` (i due metodi del delegato del controllore), e Sail fa come Chrome. Cerca il manifest che l'app ha registrato (`<nome>.json`) nelle cartelle `NativeMessagingHosts` di Chrome, Chrome Beta e Canary, Chromium, Brave, Edge, Vivaldi, Arc, poi in quella di Sail (`~/Library/Application Support/Sail/NativeMessagingHosts`) e in quelle di tutto il Mac; controlla che sia `stdio` e che `allowed_origins` contenga `chrome-extension://<id>/`, dove l'id è il nome della cartella dell'estensione (quello del Chrome Web Store). Avvia il programma dell'app con l'origine come argomento e i messaggi in JSON preceduti dalla lunghezza in quattro byte; un messaggio singolo avvia il programma, aspetta la risposta (al massimo 30 secondi) e lo chiude; una connessione lo tiene acceso finché la porta è aperta. I programmi girano in fili loro, e quello che torna a WebKit passa dal filo principale (`dispatch2`). Gli errori arrivano all'estensione in italiano («L'app … non è installata, o non si è registrata per Chrome»). Provato con un'estensione e un'app finte (messaggio singolo e connessione, i programmi chiusi dopo); non con un'app vera: sul Mac dell'autore il 28 novembre erano registrati Norton VPN, Codex di OpenAI e le Password di Apple, non RMS Switcher. Dalle impostazioni non si incolla più nessun link: la pagina Estensioni ha «Apri il Web Store». Sail scarica il `.crx` con `curl`, ne toglie l'intestazione (`core::extensions::crx_zip_offset`, con i test) e lo scompatta con `ditto` in `extensions/<id>`. «Opzioni» apre la pagina delle impostazioni dell'estensione **in una finestrella sopra la finestra, come Chrome** (dal 28 novembre sera, `webkit/src/extensions/options.rs`): icona e nome dell'estensione, la pagina alta quanto il suo contenuto (fino a 540 punti, poi scorre), un margine del colore della pagina sopra e sotto, «Fine». La pagina si carica già dentro il foglio, che compare quando la misura si ferma. **Attenzione:** macOS dice «coperta» la finestra di un foglio anche mentre si vede, e WebKit non disegna una pagina che crede nascosta (la finestrella restava un riquadro scuro vuoto, con `document.visibilityState` = `hidden`): per questo la WKWebView della finestrella ha `_setWindowOcclusionDetectionEnabled:` spento. I link che aprono una pagina nuova vanno in una scheda della finestra davanti. Restano in una scheda `options_page`, `options_ui` con `open_in_tab` e il caso senza finestra; anche `runtime.openOptionsPage` passa da qui. Comando di prova: `ext-options <id>`. «Rimuovi» la toglie dalle pagine e manda la cartella nel Cestino. **Le parti dell'API di Chrome che WebKit non ha** (dal 28 novembre sera, `core/src/extension_compat.rs` e `extension_compat.js`): prima di caricare un'estensione Sail scrive nella sua cartella `sail-compat.js`, lo mette per primo nel `<head>` di ogni pagina HTML e lo fa partire prima del service worker con un piccolo `sail-background.js` accanto a quello dell'estensione (`importScripts`, o `import` per i moduli), cambiando `background.service_worker` nel manifest; per `background.scripts` lo mette primo nell'elenco. Lo rifà a ogni avvio, solo dove manca (e riscrive lo script se Sail ne porta uno nuovo). Lo script aggiunge, solo se il manifest li chiede e WebKit non li ha, `chrome.privacy` (ogni impostazione si legge fissa, `not_controllable`: Sail non salva password né riempie moduli suoi) e `chrome.declarativeContent` (le regole si tengono; una che mostrerebbe il pulsante lo accende, tanto Sail lo mostra ovunque), più gli eventi che WebKit non manda mai (`webNavigation.onTabReplaced`, `onHistoryStateUpdated`, `runtime.onSuspend`, `tabs.onReplaced`…), muti. Password di iCloud si fermava su tutti e due: la pagina delle opzioni restava vuota (solo le due caselle) e lo script principale si bloccava prima di collegarsi all'app Password. Provato con una copia di iCloud dal nome diverso: la finestrella mostra le due opzioni in italiano e lo sfondo arriva a `connectNative`, rifiutato solo perché il manifest di Apple accetta l'id vero. Gli script che l'estensione mette nei siti (content script) non ricevono lo script: lì Chrome non ha queste API. **Password di iCloud non può funzionare in Sail** (verificato il 28 novembre sera): Sail avvia il programma di Apple (`PasswordManagerBrowserExtensionHelper`, registrato in `/Library/Google/Chrome/NativeMessagingHosts`), ma macOS lo uccide subito, con «Launch Constraint Violation» nei rapporti di arresto. Apple lo lascia avviare solo ad alcuni browser, e si aggirerebbe solo spegnendo le protezioni del Mac. Per questo **le estensioni che si sa non funzionare** stanno in `core::extensions::INCOMPATIBLE`, con il motivo. Sul Web Store il loro pulsante dice «Non funziona in Sail», resta spento e ha sotto il motivo in rosso (posato sopra la pagina, per non spostare l'impaginazione del negozio; `scripts::store_button` mette l'elenco nello script). Se una è già installata, Sail non la carica e nelle impostazioni mostra il motivo e «Rimuovi» al posto dell'interruttore. **Un programma che macOS rifiuta** (ucciso col segnale 9 entro tre secondi, prima di dire qualcosa, e non da Sail; `native.rs`, `killed_at_start`) Sail lo segna in `native-refused` nella cartella dei dati, con dimensione e data del file (`core::native_messaging::stamp`), e da lì in poi rifiuta i messaggi senza avviarlo più. Prima riprovava a ogni tentativo dell'estensione, e ogni volta macOS lasciava un rapporto di arresto. Se il programma cambia (aggiornamento dell'app o di macOS) lo riprova una volta. La prima volta compare un avviso sulla finestra davanti; poi resta solo la riga rossa nelle impostazioni (`extensions::warning`). Provato con un programma finto che si uccide da solo: un solo avvio, avviso una volta, niente avvii né avvisi dopo il riavvio di Sail. Nella finestra di prova (1320 punti) il pulsante del negozio è tagliato a destra anche per le estensioni normali: è il negozio a quella larghezza.
  - **I pulsanti:** sotto l'indirizzo nella barra laterale (su più righe se servono), a destra nella barra sottile. Icona e numerino vengono da WebKit (`WKWebExtensionAction`, icona convertita in PNG e tenuta finché l'estensione non la cambia); un pulsante spento è più chiaro. Quando un'estensione cambia il pulsante, WebKit lo dice al delegato e le finestre si ridisegnano, una volta per una raffica di cambi.
  - **Le finestrelle:** un clic sul pulsante chiama `performActionForTab`; se l'estensione ha una finestrella, WebKit la prepara e la passa al delegato, che la mostra come `NSPopover` scuro: a destra del pulsante nella barra laterale, sotto nella barra sottile. Si chiude cliccando fuori; un clic sul pulsante con la finestrella aperta la chiude, e non la riapre (300 ms).
  - **Schede e finestre:** le estensioni vedono quelle di Sail (`extensions/tabs.rs`). Ogni finestra, quando si ridisegna e quando passa davanti o dietro, dice cosa contiene (`sync_window`): le differenze diventano le notifiche di WebKit (`tabs.onCreated`, `onActivated`, `onUpdated`, `onMoved`, `onRemoved`, `windows.onFocusChanged`). Quello che un'estensione chiede (mostrare, chiudere o caricare una scheda, aprirne una, aprire o chiudere una finestra) torna alla finestra come `WebEvent::Extension` e la finestra lo fa dopo, fuori dalla chiamata di WebKit. Le schede aperte da un'estensione «dietro» si caricano subito, come in Chrome. Una scheda su una pagina dell'estensione ha una vista fatta con la configurazione dell'estensione (`WebView::extension_page`): passare da una pagina web a una dell'estensione rifà la vista.
  - **I permessi chiesti dopo** (`permissions.request`, e l'accesso agli indirizzi delle schede): Sail li chiede all'utente con un foglio sulla finestra davanti, uno alla volta, e prima di chiedere guarda cosa è già stato concesso o rifiutato, così lo stesso sito non viene chiesto due volte. Per i siti ci sono tre risposte: «Consenti» (tutto il sito, non solo quelle pagine), «Consenti su tutti i siti» e «Non consentire» (vale fino alla chiusura di Sail). Quello che si concede resta nella cartella dell'estensione, in `.sail-granted`, e torna agli avvii successivi.
  - **Da sapere:** come in Safari, un'estensione con il solo permesso `tabs` vede indirizzo e titolo delle schede solo sui siti a cui ha accesso.

### Il giro del 24 novembre: la lista intera

Tutto quello della lista «da fare» di quel giorno, salvo quello che macOS o WebKit non permettono (vedi «Prossimi lavori possibili»). In ordine di commit:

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
  - con la barra laterale nascosta, il puntatore al bordo sinistro la fa uscire;
  - la pagina della scheda nuova mostra i siti più visitati (`history::most_visited`);
  - «Riapri finestra chiusa» (⌥⇧⌘T);
  - gli spazi hanno un colore (che tinge la finestra), un'icona e, a scelta, cookie e accessi separati (un profilo di WebKit tutto loro);
  - la finestra privata (⌥⌘N): uno store di WebKit solo in memoria, niente cronologia, niente sessione;
  - il Peek: un link aperto con ⌥ in una scheda-carta sopra la pagina, con «Apri in una scheda»;
  - due schede affiancate dal menu della scheda;
  - l'archivio: le schede ferme da più delle ore scelte escono dalla barra e la barra comandi le ritrova in «Schede archiviate»;
  - le cartelle di schede in uno spazio, salvate con la sessione.
- **Estensioni**: scorciatoie da tastiera (un osservatore dei tasti di AppKit, `performCommandForEvent`), «Installa in Sail» sulle pagine del Chrome Web Store, aggiornamento quotidiano di quelle dello store (cartella sostituita solo se la versione cambia, i permessi concessi restano), e nelle impostazioni per ognuna: pulsante sì o no, tutti i siti sì o no, i permessi concessi.
- **Privacy**: EasyList Cookie e Fanboy Annoyances con le altre liste, dietro «Nascondi i banner dei cookie e i fastidi».
- **Password** (`passwords.rs`, `scripts::LOGINS`): uno script nel mondo di Sail vede i moduli con una password inviati; Sail chiede con un foglio se tenerla («Salva», «Non ora», «Mai per questo sito») e la mette nel portachiavi come password generica «Sail: sito». Quando un campo di accesso prende la tastiera, i nomi salvati per il sito arrivano in un menu sotto il campo. Il sito è quello che dice WebKit (`securityOrigin`), mai la pagina; le finestre private non salvano; nel log la password è ««nascosta»» (`Secret`).
- **Interfaccia** (`browser/interface.rs`, `import.rs`):
  - «Lettura semplificata» (⌥⌘R) con Readability di Mozilla (Apache 2.0, in `third_party`);
  - «Traduci in italiano» (Google Traduttore sulla pagina);
  - «Boost»: `boosts/<sito>.css` e `.js` nella cartella dei dati, aperti in TextEdit, messi in ogni pagina del sito a fine caricamento;
  - «Aggiungi al Dock come app»: una piccola app in ~/Applications che apre il sito in Sail, con l'icona del sito;
  - importazione da Chrome (cronologia e barra dei preferiti) e da Arc (schede salvate);
  - tema scuro, chiaro o come il sistema (`style::set_light`);
  - suggerimenti sui pulsanti con le scorciatoie; il campo dell'indirizzo prende il colore del sito (`themeColor`).
- **Sistema**: i link `sail://open?url=`, `sail://search?q=`, `sail://space?name=`, `sail://new` (`core::links`); `scripts/make-signing-identity.sh` crea «Sail Local», un certificato di firma del Mac, che `install.sh` usa se c'è; le estensioni ricevono lo stato della finestra solo quando cambia (un'impronta di ciò che vedono).

### Le impostazioni di Sail

⌘, (o Sail → Impostazioni…, o il comando «Impostazioni» nella barra comandi) apre una **finestra a parte** (`settings_window.rs`), come nelle altre app del Mac: lì GPUI disegna liberamente, perché sotto non c'è nessuna pagina. Una sola finestra: se è già aperta torna davanti. Ogni modifica si scrive subito in `settings.json` (`settings::update`), e le finestre del browser la seguono perché osservano le impostazioni.
**Rifatta due volte il 28 novembre sera** (l'autore: prima «orribile, mal fatta», poi «la roba del tema è orribile, una card dentro una card tutta verticale»; la vuole moderna, come Zephium). Finestra di vetro come quelle del browser; a sinistra **le pagine su una colonna di vetro che galleggia**, con le icone su quadratini colorati come nelle Impostazioni del Mac; a destra ogni pagina ha un titolo grande e una riga sotto, ed è fatta di **blocchi da guardare più che da leggere** (`section`, `panel`, `list_card`): le scelte con un'immagine (`choice_card`, con l'anello del colore e la spunta), le griglie, poche righe con il comando a destra (`row`), i menu a tendina per le scelte lunghe (`dropdown`, azione `SettingChoice("chiave:valore")`), i segmenti per le corte.
- **Aspetto:** **i temi come piccole finestre nei loro colori** (`mini_window`: la barra e la pagina; `theme_sample` dalla tavolozza): Mezzanotte, Cielo, Chiaro, **Automatico** (metà scura e metà chiara: segue il Mac; prima era un interruttore poco chiaro), Il tuo, e i temi tenuti (una x passandoci sopra li toglie). Con «Il tuo» sotto compare **la tavolozza larga** (`ThemeWindow::embedded`: il campo di colore a sinistra, luminosità e profondità a destra, «Tieni tra i tuoi temi» se non è già tenuto). **La barra laterale** come due finestrelle da scegliere, «Con i nomi» e «Solo icone»; poi Vetro e Video nella barra laterale.
- **Nuova scheda:** lo sfondo con le miniature (`thumbs.rs`), i siti sotto la ricerca (più visitati, preferiti, niente), i preferiti anche nella barra laterale, l'elenco dei preferiti con la x e i campi per aggiungerne uno.
- **Generale:** **i motori di ricerca come griglia con i loro loghi** (l'icona di ogni sito, scaricata una volta con `Favicons::fetch`); **i download**: la cartella dove vanno (`Settings::download_folder`, `sail_webkit::set_download_folder`; «Cambia…» apre il pannello di macOS, «Download» torna a quella solita) e «Chiedi ogni volta dove salvare»; **importare** con le schede dei browser installati e la loro icona vera (`app_icon`: l'icona del pacchetto fatta PNG con `sips` in `app-icons/`); **il browser predefinito** come scheda con l'icona di Sail, la spunta verde quando lo è o il pulsante per diventarlo.
- **Schede e memoria:** addormentare dopo, sveglie al massimo, archiviare dopo (menu a tendina), il registro della memoria.
- **Privacy e siti:** come prima, con i pezzi nuovi.
- **Estensioni:** in cima **«Dal Chrome Web Store»** con «Apri il Web Store»; sotto **le installate** con l'icona, la versione, l'interruttore per accenderle o spegnerle (`extensions::set_enabled`) e il menu «…» (Opzioni, Pulsante nella barra, Su tutti i siti, Rimuovi…); quelle che non si caricano, con il motivo.
- **Informazioni:** l'icona di Sail, la versione, la cartella dei dati.

Comando di prova: `settings aspetto|nuova|generale|schede|privacy|estensioni|info`.

**L'adblock per sito:** le regole di blocco valgono per ogni scheda (il suo `WKUserContentController`). Una pagina su un sito con l'adblock spento non ne riceve nessuna; quando una pagina passa a un altro sito le regole cambiano con lei (`follow_site_rules`). Si spegne dal clic destro sulla scheda o dal comando «Adblock su questo sito»: la pagina si ricarica, perché WebKit applica le regole dalla richiesta successiva.

Nel menu Sail c'è anche «Informazioni su Sail», il pannello standard di macOS con la versione dell'`Info.plist`.

### Le impostazioni di WebKit

In `configure` (`mac.rs`):
- **PiP e ispettore** sono interruttori privati su macOS: `allowsPictureInPictureMediaPlayback` e `developerExtrasEnabled`, impostati con il key-value coding **solo dopo aver controllato** che esista il metodo `_set…:`. Un nome che WebKit avesse tolto farebbe chiudere l'app.
- **Fullscreen degli elementi:** `setElementFullscreenEnabled:` dove esiste.
- **User agent:** a quello di WebKit si aggiunge `Version/<versione di Safari> Safari/605.1.15`. La versione è letta da `/Applications/Safari.app/Contents/Info.plist`, con ripiego 26.0. Così i siti trattano Sail come Safari (è ciò che fa anche Nook).
- `setInspectable(true)`: le pagine si ispezionano con il Web Inspector di Safari.

### Il PiP automatico

Le regole stanno in `core/src/pip.rs` (`AutoPip`) e sono testate:
- un video va in PiP da solo quando la sua scheda **esce dalla vista** mentre qualcuno lo guarda: cambio scheda, oppure finestra che non si vede più (coperta da altre, altra scrivania, ridotta a icona). Passare a un'altra app o cliccare sull'altro schermo non basta: se la finestra si vede ancora, il video resta nella pagina (richiesta dell'autore del 24 novembre, con due schermi);
- torna nella pagina quando la scheda torna in vista, **solo se ce l'ha mandato Sail**; un PiP aperto a mano (⌘⇧P) è dell'utente;
- un solo video alla volta.

La finestra sa di essere «in vista» con `observe_window_visibility` di GPUI, che segue `windowDidChangeOcclusionState` di AppKit: basta che una parte della finestra si veda. Il primo piano conta solo per nascondere la bolla del link.

Quando il PiP si apre, Sail cerca le finestre del PiP nel suo processo (classi con «PIP» nel nome) e alza la loro misura massima al 90% dello schermo (`system::enlarge_pip_windows`): macOS le fermava piccole. Da verificare a mano se macOS rispetta il nuovo limite trascinando l'angolo.

Il meccanismo: lo script `picture_in_picture` chiama `webkitSetPresentationMode('picture-in-picture')` sul video in riproduzione più grande. Va lanciato con `evaluateJavaScript`, che per WebKit vale come gesto dell'utente. **La pagina deve essere ancora visibile** quando WebKit avvia il PiP. Per questo, cambiando scheda, la pagina vecchia diventa trasparente (`fade_out`), non nascosta, e viene nascosta solo 700 ms dopo (`PIP_SETTLE`), lasciando a WebKit l'animazione. Il pulsante del PiP che riporta il video nella pagina chiama il metodo privato del delegato `_webViewFullscreenMayReturnToInline:`: Sail riapre quella scheda e porta avanti l'app.

### Il video agganciato nella barra laterale

È il comportamento predefinito al **cambio scheda**, e si spegne dal menu Vista → «Picture in picture nella barra laterale» (salvato in `settings.json`). Quando si lascia la scheda di un video guardato:
- **la stessa `WKWebView` della scheda** viene messa nello spazio in basso nella barra laterale (16:9, largo quanto la barra meno i margini);
- lo script `isolate_video(true)` fa riempire la pagina al video: lo mette `position: fixed` a tutta pagina e toglie `transform`, `filter` e `contain` agli antenati, che altrimenti lo intrappolerebbero. Ogni stile toccato viene salvato e rimesso com'era con `isolate_video(false)`;
- la pagina viene **rimpicciolita con lo zoom di WebKit**: `set_dock_scale` = larghezza dello spazio / larghezza del pannello, moltiplicato per lo zoom del sito. Così mantiene la larghezza in pixel CSS e non si reimpagina;
- la vista lascia passare i clic (`set_passthrough`): li riceve GPUI. Un clic senza trascinare torna alla scheda. Un trascinamento oltre il bordo della barra laterale (`SIDEBAR_WIDTH + 8`) manda il video nel **PiP di sistema**, con le animazioni di Apple, e dopo 700 ms la pagina viene rimessa a posto e nascosta;
- sotto il video ci sono titolo, pausa/riproduzione, stacca (PiP di sistema), torna alla scheda e chiudi (mette in pausa e sgancia);
- se si passa a un'altra app con un video agganciato, il video va nel PiP di sistema e rientra nell'aggancio al ritorno. Se è in vista anche il video della scheda attiva, il PiP di sistema va a quello: ce n'è uno solo.

### Finestre

Sail può avere più finestre: File → Nuova finestra (⌘N), oppure il clic destro sull'icona nel Dock. Ogni finestra ha **i suoi spazi e le sue schede**; **i preferiti sono in comune**, scelta dell'autore del 23 novembre.

- **Il registro comune** (`library.rs`, globale `Library`) tiene l'elenco dei preferiti, ognuno con un suo `FavoriteId`, e le finestre aperte.
- **Le copie dei preferiti:** ogni finestra tiene una sua copia addormentata della pagina di ogni preferito (`Tab::favorite`). Quando un preferito viene aggiunto o tolto in una finestra, l'elenco comune cambia e tutte le finestre lo seguono (`sync_favorites`). Se un preferito naviga altrove, il suo indirizzo comune si aggiorna.
- **Il salvataggio** è unico per tutte le finestre: ogni 3 secondi se qualcosa è cambiato (le finestre segnano `dirty`, il registro lo raccoglie) e all'uscita.
- **La chiusura:** chiudere una finestra (pallino rosso o ⌘⇧W) la toglie dalla sessione, come in Safari. L'ultima finestra invece viene salvata così com'è, perché Sail esce subito dopo. Con nessuna finestra aperta non si scrive nulla.
- **La posizione:** ogni finestra ricorda dove stava (`bounds`) e si riapre lì, anche su un altro schermo. Una finestra nuova senza posizione salvata si apre un po' più in basso e a destra dell'ultima.

### I link dalle altre app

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

### Spazi, preferiti e sessione

Tutte le schede di una finestra stanno in **una lista sola** (`Browser::tabs`); il campo `place` dice se una scheda è un **preferito** (`Place::Favorite`, i riquadri in alto, uguali in ogni spazio) o appartiene a uno **spazio** (`Place::Space(id)`). L'ordine nella lista è l'ordine nella barra laterale. Ogni spazio ricorda la scheda scelta per ultima. Le nuove schede entrano in cima allo spazio corrente, come in Arc.

- **⌘W su un preferito** non lo toglie: lo addormenta e passa alla scheda dello spazio.
- **Togliere un preferito** (clic destro) lo rimette in cima allo spazio corrente.
- **Eliminare uno spazio** (cestino accanto al nome, solo se ce n'è più di uno) chiude le sue schede.

La sessione (`core/src/session.rs`) sta in `session.json`. Contiene i preferiti in comune e, per ogni finestra, i suoi spazi con le schede, lo spazio corrente, la scheda scelta e la posizione. Il formato di prima, con una finestra sola scritta in cima al file, viene letto e diventa la prima finestra. Per ogni scheda salva indirizzo, titolo e lo **stato di WebKit** (`interactionState`: cronologia avanti/indietro e scorrimento) in base64. Si scrive ogni 3 secondi se qualcosa è cambiato, e all'uscita. All'avvio **tutte le schede ripartono addormentate**, tranne quella scelta. Un file illeggibile dà una sessione nuova con uno spazio «Personale»; indici fuori misura vengono corretti.

### Le schede addormentate

Una pagina è il costo più grosso di Sail (da 40 a 700 MB, misurato il 27 novembre), quindi le schede dormono presto. Ogni 30 secondi la regola di `core/src/sleep.rs` (`tabs_to_sleep`, con i test) sceglie fra le schede sveglie:
- una scheda ferma da **15 minuti** (`sleep_after_minutes`, scelta nelle impostazioni), meno se macOS segnala memoria scarsa (`sleep_wait`);
- un **preferito** lasciato da **5 minuti** e una scheda di **un altro spazio** da **2**, se l'attesa scelta è più lunga;
- un **tetto di schede sveglie** per finestra (`max_awake_tabs`, di serie **4**): oltre, dormono quelle usate meno di recente, purché lasciate da almeno 30 secondi, così andare avanti e indietro fra poche schede non le ricarica.

Non dormono mai la scheda in vista, quella accanto nella vista divisa, il video agganciato, e tutto ciò che suona o è in PiP; contano comunque nel tetto. Con «Mai» non dorme nessuna scheda. Le scelte sono nelle impostazioni, sezione Schede.

Addormentare una scheda vuol dire salvare il suo `interactionState` e **chiudere la sua `WKWebView`**, liberando il processo della pagina. Quando la si sceglie, Sail crea una vista nuova e le ridà lo stato salvato: WebKit ricarica la pagina dov'era. Nella barra laterale le schede addormentate hanno il testo più chiaro, i preferiti addormentati sono più trasparenti.

**L'anteprima al risveglio:** quando si lascia una scheda Sail ne tiene una foto piccola (`keep_preview`, la stessa delle anteprime al passaggio del mouse). Una scheda che si risveglia resta nascosta (`waking`) e al suo posto si vede quella foto, appena attenuata, finché la pagina **ha finito di caricare**, più 250 ms per disegnarla, e comunque non oltre 4 secondi. La conferma della pagina da parte di WebKit (`didCommit`) arriva troppo presto: la pagina è ancora bianca.

### La cronologia e i suggerimenti

`history.sqlite` (`core/src/history.rs`, SQLite in modalità WAL): una riga per indirizzo con titolo, numero di visite e ultima visita. Una visita si conta quando la pagina ha finito di caricare e l'indirizzo è cambiato; il titolo si aggiorna se arriva dopo. Si salvano solo pagine `http` e `https`.

Mentre si scrive nella barra comandi compaiono fino a 6 pagine della cronologia, tolte quelle già aperte in una scheda. Devono corrispondere **tutte** le parole scritte, nell'indirizzo o nel titolo. Vengono prima gli indirizzi che iniziano con la prima parola (anche dopo `www.`), poi i più visitati, poi i più recenti. I caratteri jolly di SQL sono trattati come testo.

Quello che si scrive (`core/src/address.rs`) apre un indirizzo così com'è se ha uno schema noto (`http`, `https`, `file`, `about`, `data`). Altrimenti aggiunge `https://` a ciò che sembra un sito (parola senza spazi con un punto) e `http://` agli indirizzi locali (`localhost`, `127.…`). Tutto il resto va in ricerca su Google.

### L'adblock

- **Le liste:** EasyList, EasyPrivacy ed EasyList Italia (`core/src/adblock.rs`, `FILTER_SOURCES`).
- **La conversione:** il crate `adblock` di Brave converte le regole nel formato dei **content blocker di WebKit** (JSON), sia per bloccare richieste sia per nascondere elementi (`css-display-none`). Sail scarta le regole con caratteri non ASCII, perché una sola regola sbagliata farebbe rifiutare a WebKit l'intera lista. Le liste si spezzano oltre 100.000 regole (il limite di WebKit è 150.000).
- **I numeri, misurati il 23 novembre:** EasyList 74.253 regole, EasyPrivacy 56.710, EasyList Italia 4.187. La conversione richiede circa 50 ms per lista; la compilazione la fa WebKit una volta sola.
- **La compilazione:** WebKit compila le regole con `WKContentRuleListStore` e le tiene lui fra un avvio e l'altro. Gli identificatori sono `sail-<lista>-<impronta>-<n>`, dove l'impronta è FNV-1a del testo della lista. `adblock/state.json` ricorda cosa è stato compilato.
- **All'avvio** Sail cerca subito le liste già compilate, così il blocco c'è dalla prima pagina. Poi, in sottofondo, riscarica con `curl` ogni lista più vecchia di **4 giorni**. Se il testo è cambiato la riconverte, la ricompila, la passa a tutte le pagine aperte (globale `Adblock`, osservato dalle finestre) e cancella la versione vecchia.
- **Il costo:** il blocco avviene nel processo di rete di WebKit, quindi le pagine non pagano nulla.
- **Il limite:** i content blocker non eseguono gli *scriptlet* di uBlock, quindi alcune pubblicità «furbe», per esempio quelle di YouTube, possono passare.
- **Le liste «fastidi» (banner dei cookie e Fanboy Annoyance) senza le regole generiche:** dal 27 novembre per queste due liste si tengono solo le regole che bloccano richieste e quelle che nascondono elementi **su siti precisi** (`if-domain`). Le circa 42.000 regole «nascondi su qualunque sito» sono escluse (`hides_everywhere`). WebKit le trasformava in un foglio di stile enorme in ogni pagina: misurato su YouTube con il banco di misura, la pagina costava circa 160 MB in più (613 MB contro 450 senza quelle liste, 433 senza adblock, 487 in una `WKWebView` nuda); dopo la correzione circa 120 MB in meno per pagina (prima 738 e 663 MB in totale, dopo 614 e 543). EasyList generica invece costa poco (circa 17 MB per pagina) e resta intera. Qualche banner dei cookie coperto solo da regole generiche può tornare a vedersi.
- **La versione della conversione** (`CONVERSION`) entra nell'impronta delle liste (`list_fingerprint`): quando la conversione cambia, le liste già compilate vengono ricompilate al primo avvio anche se il testo non è cambiato. Va aumentata a ogni cambio di `to_webkit_rules`.

### Le icone dei siti

Quando una pagina riferisce la sua icona, Sail la scarica una volta con `curl` e la converte con `sips` in un PNG di 64 pixel: `favicons/<sito>.png`. Il nome è il sito senza `www.`, solo caratteri sicuri. Un sito fallito non si riprova nella stessa sessione. Le icone appaiono nelle schede, nei preferiti e nei suggerimenti; senza icona compare un globo, oppure l'iniziale nei preferiti.

### I download

- **Quando si scarica:** è WebKit a decidere che una risposta diventa un download, in tre casi: un tipo che non sa mostrare (`canShowMIMEType` falso), un'intestazione `Content-Disposition: attachment`, oppure un link con l'attributo `download`. Sail riceve il `WKDownload` e gli dà un suo delegato (`SailDownloadDelegate`).
- **Il nome:** il file va in `~/Downloads`, con il primo nome libero (`report.pdf`, `report (1).pdf`…). Il nome perde le cartelle e i punti iniziali che un server ci avesse messo (`unique_destination`, testato).
- **A fine download** il file viene marcato con l'attributo di quarantena (`com.apple.quarantine`), come fa Safari, così macOS lo controlla alla prima apertura.
- **L'avanzamento** si legge ogni 400 ms dal `progress` del download.
- **La vista dei download:** la freccia in basso a sinistra mostra l'avanzamento e cambia il contenuto della barra laterale con l'elenco degli ultimi download: clic per aprire il file, cartella per vederlo nel Finder, × per annullare uno in corso, clic destro per toglierlo dall'elenco. La freccia in cima riporta alle schede.
- **La memoria:** gli ultimi 30 download finiti sono ricordati in `downloads.json`.
- **Schede aperte solo per scaricare:** una scheda che non ha mai mostrato una pagina, per esempio quella aperta per un link a un file, si chiude da sola. Attenzione: per capirlo non basta l'`URL` della vista, che WebKit imposta già durante il caricamento. Serve il segnale `committed` del delegato.

### Dove tiene i dati

`~/Library/Application Support/Sail`, oppure la cartella in **`SAIL_DATA_DIR`**:
- `session.json`, `history.sqlite`, `downloads.json`;
- `settings.json`: motore di ricerca, adblock, attesa del sonno, video nella barra laterale, profilo di WebKit;
- `sites.json`: per ogni sito lo zoom e i permessi ricordati (`core/src/sites.rs`);
- `adblock/` (le liste scaricate e `state.json`);
- `favicons/`.

Cookie, accessi e dati dei siti sono di WebKit, in un **profilo** (`WKWebsiteDataStore` con un identificatore, macOS 14+). L'identificatore, un UUID, sta in `settings.json` (`profile`) e nasce al primo avvio. La cartella è `~/Library/WebKit/<app>/WebsiteDataStore/<profile>`: `com.manuelmezzanotte.sail` per l'app installata, `sail` per la versione di sviluppo, quindi le due hanno accessi separati.

**Gli accessi vengono da Nook.** Il 23 novembre, su richiesta dell'autore, il profilo di Nook (`a96ee16d-25d8-46ab-962a-eb7fc33367df`, in `~/Library/WebKit/com.gstudios.nook/WebsiteDataStore/`) è stato copiato con le due app chiuse in quello di Sail, con lo stesso identificatore. Sono stati copiati cookie, localStorage e IndexedDB, 25 MB, senza `NetworkCache` e `MediaCache` (628 MB di sola cache). Nook non è stato toccato; il vecchio archivio predefinito di Sail resta su disco, inutilizzato. Le password di Nook non passano, perché stanno nel Portachiavi.

**Per le prove si usa sempre `SAIL_DATA_DIR` con una cartella a parte**, mai quella vera: l'autore usa Sail tutti i giorni.

### L'app installata

`scripts/install.sh`:
- compila in modalità release;
- scrive `/Applications/Sail.app` (`Info.plist` da `assets/`, con la versione dal `Cargo.toml` e il numero di build dal numero di commit), l'icona e il programma;
- firma in locale (`codesign --sign -`) e avvisa Launch Services.

Lo script **non cancella mai nulla**: ogni file viene scritto accanto al vecchio e poi rinominato sopra, quindi una Sail aperta continua a funzionare fino alla riapertura. L'icona (una barca a vela su blu notte) si ridisegna da `assets/brand/sail-icon.svg` con `scripts/render-icon.swift` e `iconutil`.

### Il vetro

Dal 27 novembre, fase 1 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md) (l'aspetto sul modello di Zephium):
- **la finestra è di vetro** (`Settings::glass`, acceso di serie, «Vetro» nelle impostazioni): GPUI mette sotto l'interfaccia la vista sfocata di macOS (`WindowBackgroundAppearance::Blurred`, una `NSVisualEffectView`) e lo sfondo della finestra copre la scrivania solo in parte (`style::glass_cover`: 62–80% col tema scuro, 55–68% col chiaro). Lo sfondo si cambia anche a finestra aperta (`Browser::background` ricorda quello impostato, perché GPUI non lo dice);
- **le sovrapposizioni** (barra dei comandi, Peek) con il vetro sono finestre sfocate anch'esse: la pagina sotto si appanna, e la barra dei comandi ha un velo più leggero e la scheda semitrasparente;
- **il pannello della pagina** ha un'ombra morbida e un filo di luce sul bordo.

Costo misurato: nessuno (Sail 147 MB con il vetro, 146 senza, una pagina). Le foto della sola finestra (`scripts/window-shot.sh`) non mostrano il vetro, perché dietro risulta nero: l'effetto si giudica a occhio. **Non fotografare zone dello schermo**: si catturano le finestre dell'autore che stanno sopra o sotto.

### La nuova scheda col cielo

Dal 27 novembre, fase 2 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md). Una scheda senza indirizzo mostra (`browser/start.rs`):
- **un cielo** del mattino, di mezzogiorno, del tramonto o della notte secondo l'ora e il mese (`sky.rs`, `Sky::at`: mattino dall'ora prima dell'alba a due ore dopo, tramonto dall'ora prima del tramonto a quella dopo). Dal 27 novembre i cieli sono **quadri tessuti di caratteri ASCII**, nello stile chiesto dall'autore: i quattro dipinti di base (`assets/sky/paintings/`, paesaggi romantici di cielo su un lago italiano) li ha fatti il generatore di immagini di Figma, su sua scelta; `scripts/weave-sky.swift` li riduce a una tinta sola (tre toni dello stesso colore per ogni ora) e li copre di una griglia di caratteri monospazio (6×10 punti), più fitti dove il quadro è scuro. Le immagini finali sono in `assets/sky/` (2000×1125, circa 1 MB l'una) e stanno dentro il programma con `include_bytes!`; si decodifica solo il cielo in vista e quello dell'ora passata viene lasciato (`Image::remove_asset`). Per provarli: `SAIL_SKY=morning|noon|sunset|night`. Per rifarli: `swiftc -O scripts/weave-sky.swift -o /tmp/weave-sky && /tmp/weave-sky assets/sky/paintings assets/sky`;
- **«SAIL»** spaziato, l'ora e la data in italiano (`clock.rs`, ora locale con `localtime_r`), la ricerca a pillola che apre la barra dei comandi, i siti più visitati in riquadri di vetro;
- **i gettoni in basso:** le pubblicità e i tracker bloccati oggi, le schede che dormono con la memoria liberata, i download in corso (gli ultimi due solo se ci sono).

**Più cose sulla nuova scheda** (dal 27 novembre): un saluto secondo l'ora sopra il nome; i siti più visitati su una riga sola (6), e col clic destro «Togli dalla nuova scheda» (`Settings::hidden_top_sites`); sotto, le schede del giorno (`browser/start_cards.rs`). Dal 28 novembre sera sono quattro, come quelle di Zephium: un nome, **un numero grande** e una riga sotto — **Bloccati** (pubblicità e tracker di oggi; il gettone in basso compare solo se le schede non ci stanno), **Oggi** (quante attività entro oggi, quante in ritardo, la prima da spuntare lì), **Tempo** (il tempo sul web di oggi, o la concentrazione e la sua fine), **Note** (quante, le ultime due). Un clic apre il loro pannello. Le schede si vedono solo se la pagina è alta almeno 700 punti (`ROOM_FOR_CARDS`). Le note vuote (una nuova mai scritta) non compaiono negli elenchi.

**Il vetro sfocato della nuova scheda** (28 novembre sera, `frost.rs`): GPUI non sa sfocare quello che ha disegnato, ma lo sfondo della nuova scheda sta fermo. Sail lo sfoca una volta sola, piccolo (360 punti di larghezza, sfocatura gaussiana del crate `image`), in sottofondo; sotto ogni vetro (campo, siti, schede, gettoni, pulsanti; `start::frost`) disegna il pezzo di quell'immagine che il vetro copre, come lo copre `object-fit: cover`, più un velo neutro con un filo di luce in alto (più chiaro sotto il puntatore). **Il pezzo si fa già della grandezza del vetro** (2 pixel per punto, `frost::PIECE_SCALE`), leggendo ogni pixel dall'immagine sfocata dove cade (`frost::sample`): nella prima versione (build 62) il pezzo era minuscolo e la GPU lo allargava di circa 5 volte, mescolando ai bordi i pixel vuoti vicini nel suo atlante; il bordo diventava trasparente e lasciava vedere il fondo scuro del vetro, un anello scuro intorno a tutto (corretto il 28 novembre sera). Sotto un pezzo pronto il vetro non ha più fondo scuro. Dove sono la pagina e i vetri lo dicono dei `canvas` dopo l'impaginazione (`Browser::start_area`, `start_glass`); i pezzi si rifanno solo se si spostano, si lasciano andare quando la finestra mostra una pagina (`frost::release`) e tornano alla GPU (`frost::drop_stale`). Senza sfondo (tema) niente vetro sfocato.

**Home (⇧⌘H)**: il pulsante con la casetta accanto a indietro e avanti (e nella barra compatta, sotto la ricerca) porta alla nuova scheda: quella vuota dello spazio se c'è, altrimenti una nuova, senza aprire la barra dei comandi (`on_go_home`). Per fargli posto la barra laterale intera è larga almeno 236 punti.

**Lo sfondo si sceglie** (dal 27 novembre, `backdrop.rs`; dal 28 novembre sera nelle impostazioni, pagina Nuova scheda, con le miniature): «Cielo in ASCII», «Cielo dipinto» (i quadri di base senza caratteri, `painting`), «Nessuno», «La mia immagine» e «Scegli un'immagine…» (`Settings::new_tab_background` = `sky`, `painting`, `none` o `image`, `new_tab_image`). **In alto a destra della nuova scheda c'è un solo pulsante**, «Personalizza», che apre le impostazioni su quella pagina (prima c'erano due pulsanti: lo sfondo con un menu di macOS e la tavolozza). L'immagine scelta viene copiata in `backgrounds/` nei dati di Sail come JPEG di al massimo 2400 punti con `sips` (legge anche HEIC; le più piccole restano come sono), con un nome nuovo a ogni scelta perché GPUI non mostri quella vecchia, che viene cancellata. Sopra l'immagine c'è un velo scuro leggero per leggere le scritte; senza sfondo le scritte e il vetro prendono i colori del tema. Comando di prova: `backdrop sky|none|image|<percorso>`.

**I preferiti sulla nuova scheda** (28 novembre sera, `browser/start_favorites.rs`), se le impostazioni li vogliono lì al posto dei siti più visitati: sono gli stessi preferiti della barra laterale (un clic mostra la loro scheda, il clic destro il loro menu), **sei per pagina**, con i puntini sotto; **due dita di lato** girano la pagina (una pagina per gesto, `swipe_favorites`, 50 punti) e la nuova arriva dal lato giusto. Dopo l'ultimo c'è **+ Aggiungi**, che apre una finestrella di vetro con Nome e Indirizzo (`browser/add_site.rs`, `AddSiteWindow`). **Ogni preferito si modifica** (dal 28 novembre sera): il «…» che compare passando sopra la sua tessera nella nuova scheda (Modifica…, Elimina), «Modifica preferito…» nel clic destro della barra laterale e la matita nell'elenco delle impostazioni aprono la stessa finestrella in modo modifica: l'icona (quella del sito, o «Cambia icona…» per un'immagine propria, ridotta a 128 pixel con `sips` in `favorite-icons/` nei dati; «Icona del sito» torna a quella), il nome, l'indirizzo (la scheda del preferito ci va), «Elimina». Nome e icona propri stanno in `Favorite::name` e `Favorite::icon` e nella sessione (`SavedTab::name`, `icon`), a parte da titolo e indirizzo che seguono la pagina; la barra laterale, quella a icone e la nuova scheda li usano (`Browser::favorite_icon`, `favorite_label`). Comando di prova: `fav-edit <n>`. Se le impostazioni lo dicono, i preferiti non stanno più nella barra laterale (né in quella intera né in quella a icone). Comando di prova: `home-page <n>`.

Ora e gettoni si ridisegnano ogni 15 secondi, solo mentre la nuova scheda è in vista (`START_REFRESH`).

**Le pubblicità bloccate:** WebKit avvisa con il metodo privato del delegato di navigazione `_webView:contentRuleListWithIdentifier:performedAction:forURL:` (in `mac.rs`, `rule_acted`), che arriva come `WebEvent::Blocked { tab, host }` solo quando l'azione è un blocco (`blockedLoad`), non quando nasconde un elemento. Il totale del giorno sta in `stats.json` nella cartella dei dati (`stats.rs`, salvato ogni 30 secondi se cambiato, azzerato al cambio di giorno); ogni scheda tiene il suo conteggio e i domini bloccati (`Tab::blocked`, `Tab::blocked_hosts`), azzerati quando la pagina passa a un altro sito: servono al pannello dell'adblock della fase 3. Provato su corriere.it: 88 blocchi nei primi 20 secondi.

**La memoria liberata:** quando una scheda si addormenta, Sail legge la memoria del processo della sua pagina (`Tab::freed`); se un'altra scheda sveglia usa lo stesso processo non conta nulla, perché il processo resta. Le schede addormentate dall'avvio non hanno una misura e contano solo nel numero. Provato: 3 schede di giornali addormentate = 569 MB.

Costo misurato: la nuova scheda porta Sail da 147 a 149 MB. Comando di prova `blank` (apre una scheda vuota) in `debug-commands`.

### Viste, temi e pannelli

Dal 27 novembre, fase 3 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md):
- **la barra laterale compatta** (⌘S, menu Vista o le sezioni; `Settings::sidebar_compact`, `browser/compact.rs`): larga 86 punti, solo icone. In alto il pulsante che la riallarga e la ricerca, poi le schede dello spazio come icone dei siti (accese quella in vista, sbiadite quelle che dormono, un puntino per il suono), i preferiti tondi in basso, le sezioni e i download. Niente suggerimenti a comparsa: cadrebbero sotto la pagina; sulle schede compare l'anteprima già usata nella barra intera. La larghezza va su una molla (`Browser::width_motion`); sotto i 150 punti si vede la versione compatta (`COMPACT_SWAP`). Il video agganciato non ci sta: con la barra compatta va nel PiP di sistema. ⇧⌘J riapre la barra intera con i download. **Dal 27 novembre la barra laterale non si nasconde più**, su richiesta dell'autore: ⌘S e il pulsante accanto ai semafori la compattano o la riallargano; chi l'aveva nascosta la ritrova compatta (`settings::init`), e la vecchia riga «Barra laterale dal bordo» è uscita dalle impostazioni;
- **i temi** Mezzanotte (`dark`), Cielo (`sky`: lo scuro con i blu del cielo, `style::is_sky`), Chiaro e «come il sistema», nelle impostazioni e nelle sezioni; dal 28 novembre anche **il tema dell'autore** (`custom`, quarto pallino «Tuo» nelle sezioni). Si fa con **la tavolozza** (`browser/theme_panel.rs`), oggi nelle impostazioni, pagina Aspetto (prima era un pulsante della nuova scheda; il comando di prova `theme-panel` la apre ancora sopra la nuova scheda). Dal 28 novembre sera è una finestra sovrapposta (`ThemeWindow`, come i pannelli delle sezioni) **di vetro vero**: sotto la vista GPUI Sail mette il vetro di macOS (`sail_webkit::overlays::frost`: `NSGlassEffectView`, il Liquid Glass di macOS 26, che fa passare i colori di quello che c'è dietro e si arrotonda da solo; prima di macOS 26 `NSVisualEffectView` arrotondato con una maschera). Niente titolo né icona: in alto **il campo di colore** (tinte da sinistra a destra, dal vivo al grigio scendendo) con **da uno a tre punti**, i colori della sfumatura della finestra dall'alto in basso (`CustomTheme::more`; con tre colori la finestra ha due sfumature una sotto l'altra, `style::desk_middle`), **+** per aggiungerne uno, **−** per togliere l'ultimo toccato, **Scuro/Chiaro**; sotto **Luminosità** e **Profondità della sfumatura**, barre tonde dei loro colori. La luminosità va dalla notte al giorno **senza salti** (`style::Custom::day`, una curva morbida fra 0,15 e 0,9: a metà cambiano solo le scritte, da chiare a scure). Poi i tre **Temi** di Sail e **I tuoi**: i temi tenuti con il + tratteggiato (`Settings::saved_themes`, fino a 13, una x passandoci sopra li toglie; il nome compare in alto passandoci sopra), e l'interruttore del vetro. Il trascinamento è di Sail (`canvas` per sapere dove sono campo e barre). Mentre si trascina la finestra cambia subito (`settings::preview` e `refresh_windows`, senza scrivere); lasciando, il tema si salva (`Settings::custom_theme`). Gli angoli: GPUI ritaglia solo rettangoli, quindi le parti colorate arrotondano i propri angoli.

**Estensioni e Password** (28 novembre, sul modello di Zephium; `browser/vault.rs`, dalle sezioni o col comando di prova `vault extensions|passwords`): una finestra di vetro con due schede. **Estensioni**: quelle installate, con l'icona e il nome presi dal loro `manifest.json` (anche tradotto da `_locales`) e un interruttore; spenta, un'estensione resta installata ma non entra nelle pagine (`extensions::set_enabled`, `Settings::disabled_extensions`, non caricata all'avvio). **Password**: quelle che Sail ha tenuto nel portachiavi (`passwords::all`, servizio «Sail: <sito>»), da mostrare, copiare o dimenticare (un secondo clic su «Elimina»). Nelle prove la scheda Password non va aperta: legge il portachiavi vero. Corretto anche un errore vecchio: gli errori di WebKit (`WKNSError`) facevano cadere la versione di sviluppo leggendoli con objc2; ora si leggono con `CFErrorCopyDescription`.

**La barra dei comandi** (⌘T, ⌘L, il campo della nuova scheda) dal 28 novembre non sfoca più tutta la pagina (prima la finestra sovrapposta grande quanto la pagina era tutta sfocata da macOS, e agli angoli della pagina restavano dei pezzetti scoperti): la finestra è trasparente e il vetro sta solo sotto **il campo, una pillola**, e sotto **la scheda dei risultati**, posati dopo l'impaginazione e di nuovo solo se si spostano (`Palette::glass`). In fondo alla scheda **Attività, Note, Cronologia, Download** mostrano una sola cosa (`Only`), a destra cosa fa Invio («Vai alla scheda», «Cerca», «Apri»…). **Sulla nuova scheda la barra si apre al posto del suo campo** (`Browser::start_search`, misurato con un `canvas`; il campo sotto si nasconde), come in Zephium. Comandi di prova: `theme-panel`, `theme-ready <n>`, `theme-knob <n> <valore>`;
- **le sezioni** (il pulsante a griglia in fondo alla barra laterale; `popover.rs`): attività, note, tempo, segnalibri, cronologia, download, schede archiviate, pubblicità bloccate, barra compatta, i tre temi come piccoli cieli da scegliere, finestra privata, impostazioni;
- **il pannello dell'adblock**: lo scudo nel campo dell'indirizzo, con il numero dei blocchi della pagina, apre il conteggio, i domini bloccati (i più bloccati prima, fino a 8) e l'interruttore per il sito.

I due pannelli sono finestre sovrapposte (`overlay::open_over`, senza sfocatura perché sono piccole e disegnano la loro scheda con l'ombra) che si chiudono appena perdono la tastiera o con Esc. Il pannello riceve una copia dei conteggi (`AdblockSummary`) e la rilegge quando il browser cambia: leggere il browser mentre lo apre lo farebbe cadere. Un clic sul pulsante che ha appena chiuso il suo pannello non lo riapre (`popover_closed`, 300 ms). Comandi di prova: `action sail::ShowSections`, `action sail::ShowAdblock`, `action sail::ToggleCompactSidebar`.

Memoria misurata (build release, una pagina): un pannello aperto costa circa 20 MB finché resta aperto; quattro passaggi fra barra intera e compatta non aggiungono nulla. Sail in sé oscilla fra 160 e 250 MB da un avvio all'altro, come già visto.

### I pannelli della giornata

Dal 27 novembre, fase 4 di [`PIANO-ASPETTO.md`](PIANO-ASPETTO.md). Tre pannelli prendono il posto delle schede nella barra laterale (`browser/day_panel.rs`, `Browser::day_panel`), dalle sezioni o con le scorciatoie; con la barra compatta o nascosta la riaprono intera:
- **Attività (⇧⌘K):** si scrivono a parole e Sail capisce il giorno e l'ora (`core/src/day.rs`, `parse_activity`): «domani alle 10 chiamare Marco», «dentista lunedì alle 9:30», «stasera film», «tra 2 ore richiamare», «regalo per il 5 dicembre», «cena alle 8 di sera», «2/12 alle 7.45». Le parole della data escono dal testo. Dal 28 novembre sera (`read_activity`) anche **la lista** con `#lavoro` e **la priorità** con `!`, `!!`, `!!!`. Si scrivono in una scheda rialzata (il compositore): mentre si scrive, sotto compaiono i gettoni di quello che Sail ha capito (la data, «Domani 10:00»; la lista; le tre barre della priorità, che un clic cambia; la graffetta che **collega la pagina in vista**, mostrata poi sotto l'attività con la sua icona e aperta con un clic); la freccia o Invio la aggiungono. Il titolo del pannello è un menu delle **liste** (tutte, una sola, «Nuova lista…», togliere quella mostrata); la lente apre la ricerca. Gruppi con il numero: Scadute, Oggi, Domani, Più avanti, Senza data, Fatte (con «Svuota»); a parità d'ora prima le più importanti. Clic destro su un'attività: priorità, lista, «Apri la pagina», «Elimina». Salvate in `activities.json` (`day.rs`, con `lists` per le liste vuote). Nessuna notifica di sistema per ora.
- **Note (⇧⌘E):** file Markdown nella cartella `notes` dei dati di Sail (`notes.rs`). Dal 28 novembre sera si scrivono **formattate sul posto, nel pannello accanto alla pagina** (`browser/note_page.rs`), che si allarga ad almeno 340 punti mentre una nota è aperta (`Browser::full_width`). La nota è fatta di blocchi (`core/src/note_blocks.rs`: titoli, paragrafi, elenchi, caselle, numerati, citazioni, codice, linee), disegnati come si leggono, con grassetto, corsivo, codice, barrato e link (un clic sul link lo apre). Un clic su un blocco mostra il suo Markdown da scrivere; Invio passa al blocco dopo continuando l'elenco (su un elemento vuoto l'elenco finisce), Maiuscole-Invio va a capo, le frecce passano al blocco sopra o sotto, Cancella all'inizio unisce al blocco sopra, Esc torna al disegno; dentro il codice Invio va a capo. Le caselle si spuntano con un clic. Salva da sola 0,6 s dopo l'ultimo tasto e **solo se qualcosa è cambiato** (una nota solo letta tiene i suoi spazi). Nella testata «‹» torna all'elenco, «Mostra nel Finder», «Sposta nel Cestino». Una nota lasciata vuota non resta. Il vecchio editor sopra la pagina non c'è più.
- **Tempo (⇧⌘U):** in alto il totale grande, con **Oggi | Settimana**: oggi un **grafico per ore** (24 barre, l'ora in corso accesa; `SiteTime::hours`, nuovo dal 28 novembre: i giorni di prima hanno solo il totale), la settimana a barre; poi la scheda della **concentrazione** e i siti con le barre sottili (di oggi o della settimana). Si conta ogni 5 secondi il sito della scheda in vista, se la finestra è davanti o se la pagina suona; mai nelle finestre private. Salvato in `site-time.json`, tenuto 35 giorni.
- **Segnalibri (⇧⌘B; ⇧⌘D aggiunge o toglie la pagina):** pagine tenute da riprendere, a parte i preferiti (`bookmarks.rs`, `bookmarks.json`; `browser/bookmarks_panel.rs`). In cima la pagina in vista da tenere con un clic; poi le cartelle che si aprono e chiudono, con il numero, e i segnalibri sciolti. Clic: apre (nella scheda nuova se è quella in vista, altrimenti in una scheda nuova). Clic destro: apri in una nuova scheda o qui, copia l'indirizzo, sposta in una cartella (anche nuova), togli. Le cartelle si rinominano o tolgono col clic destro (i segnalibri restano). Una stella nel campo dell'indirizzo dice che la pagina è tra i segnalibri e la toglie. La barra dei comandi li trova (con il nome della cartella accanto) e ha il filtro «Segnalibri».
- **Concentrazione:** 25 min, 50 min o 1 h 30. Finché dura, i siti della lista (YouTube, Instagram, Facebook, X, TikTok, Reddit, Twitch, modificabile nel pannello) mostrano la pagina «FOCUS» di Sail. WebKit la carica nel controllo della navigazione (`mac.rs`, `set_focus`, `kept_away`) sotto l'indirizzo del sito, così la scheda lo conserva e dopo basta ricaricare. All'avvio della concentrazione le schede già aperte su quei siti si ricaricano in tutte le finestre. Finisce da sola all'ora (`Settings::focus_until`).

**Il lanciatore (⌘⇧Spazio da qualsiasi app):** `webkit/src/hotkey.rs` registra la scorciatoia globale con i tasti rapidi di Carbon (nessun permesso di accessibilità). Sail viene davanti con la barra dei comandi in modalità `Launcher`: schede aperte, attività, note, download, cronologia e comandi. Se un'altra app ha già la scorciatoia, Sail lo scrive nel log e va avanti senza.

**Finestre sovrapposte sugli altri schermi:** dal 27 novembre `overlay::open_over` passa a GPUI lo schermo della finestra (`display_id`). Prima barra dei comandi, Peek, pannelli ed editor si aprivano spostati quando Sail era su uno schermo che non è il principale: GPUI misura una finestra rispetto al suo schermo ma ne apre una nuova sul principale se non gli si dice quale.

**I pannelli sono colonne di vetro** (28 novembre sera): un foglio appena più chiaro della barra, arrotondato, staccato dal campo dell'indirizzo, che **si adatta alla barra stretta** (236 punti: i titoli non vanno a capo, Oggi/Settimana è largo quanto il pannello sotto il titolo, i pulsanti della concentrazione si stringono e l'anello va sopra le sue parole), con le schede rialzate (`style::card`, `day_panel::card_div`) per il compositore e la concentrazione; niente più frasi di spiegazione né esempi nei campi.

**La concentrazione** ha la sua scheda: spenta, i pulsanti 25 min, 50 min, 1 h 30; accesa, **un anello che si svuota** (disegnato con `PathBuilder`, aggiornato ogni secondo solo mentre il pannello Tempo è in vista) con i minuti e i secondi che restano, «Fino alle 17:03 · ferma 7 siti» e «Termina» (`day::focus_left`, `Settings::focus_minutes`). I siti in pausa stanno chiusi sotto «7 siti in pausa ▾».

**La barra laterale** (28 novembre sera): in cima alle schede il nome dello spazio è **un menu** («Personale ▾»: gli spazi da scegliere, «Nuovo spazio», nome, colore, icona, cookie separati, elimina); a destra i pallini degli altri spazi (solo se sono più d'uno; ci si lascia cadere una scheda) e **+ per una nuova scheda** (la riga «Nuova scheda» non c'è più; una scheda lasciata sul nome viene nello spazio). **In fondo**: sezioni, Attività (con il numero di quelle di oggi), Note, Tempo, Segnalibri, Download, accesi quando il loro pannello è aperto. Il vetro della finestra copre un po' meno (`style::glass_cover`: 54–74% col tema scuro, 50–68% col Cielo, 48–62% col chiaro).

Comandi di prova: `activity <testo>`, `compose <testo>` (scrive nel compositore senza aggiungere), `note [file.md]`, `note-edit <n>` (scrive nel blocco n della nota aperta), `time-week on|off`, `launcher`, `focus <minuti>`, `action sail::ShowActivities|ShowNotes|ShowTime|ShowBookmarks|ToggleBookmark`.

Memoria (build release, una pagina): la nuova scheda col cielo nuovo 154 MB contro 149 di prima; i pannelli non tengono memoria. Sail resta nella solita oscillazione della grafica di GPUI (fino a circa 270 MB per qualche secondo, poi torna giù).

### Gli strumenti per sviluppatori di Sail

Dal 27 novembre, su richiesta dell'autore («il design dell'inspect fa schifo, rifallo da zero»), ⌥⌘I apre **gli strumenti di Sail**, disegnati con GPUI e agganciati a destra della pagina (`browser/devtools.rs`, larghi 470 punti). L'ispettore di WebKit resta solo nel menu Sviluppo («Ispettore di WebKit»), con i colori di Sail (sezione sotto). **Il clic destro «Ispeziona elemento» apre gli strumenti di Sail** (dal 27 novembre sera, dopo che l'autore ha ritrovato l'ispettore vecchio da lì): `PageView::will_open_menu` ricorda il punto del clic in pixel CSS (zoom della pagina e `magnification` tolti) e dà alla voce `WKMenuItemIdentifierInspectElement` la propria azione `sailInspect:`, che manda `WebEvent::Inspect`; Sail cerca l'elemento in quel punto (`__sailDomPathAt`) *prima* di aprire il pannello, che restringe la pagina e la sposta, poi apre gli Elementi fino a lui (`inspect_at`). Il primo «page» che lo script manda entrando in una pagina già aperta non svuota l'albero (`Devtools::page_url`). Comando di prova: `inspect <x> <y>`.

- **Console:** i messaggi della pagina (`console.log/info/warn/error/debug`, gli errori e le promise rifiutate), con il file e la riga da cui vengono; filtri Tutto, Errori, Avvisi, Log; i conteggi di errori e avvisi sulla scheda; la riga in fondo esegue JavaScript nella pagina (un'espressione mostra il suo valore, altrimenti il codice gira come istruzioni) e un clic su un messaggio lo mostra intero con «Copia».
- **Rete:** tutte le richieste della pagina, la pagina stessa in cima, con tipo colorato, nome, sito, stato, dimensione (o «cache» quando il browser non dice i byte trasferiti) e la barra del tempo; filtri per tipo e **Bloccate** (quelle fermate dall'adblock, che WebKit annuncia a Sail con l'indirizzo); in alto quante richieste, quanti byte, quante bloccate e il tempo totale; un clic mostra i dettagli, con «Copia indirizzo» e «Apri in una nuova scheda».
- **Elementi** (la prima scheda, aperta di serie; `browser/devtools/elements.rs`): l'albero della pagina, caricato un livello alla volta (`__sailDomChildren(path)`, un nodo è il suo percorso di indici dei figli da `<html>`, spazi vuoti esclusi), con tag, attributi e testi colorati, e `<body>` aperto all'inizio; passando su una riga l'elemento si illumina nella pagina con un riquadro e un'etichetta (tag, classi, dimensioni); un clic lo sceglie e sotto compaiono i dettagli in tre schede: **Box** (il box model disegnato: margin, border, padding e contenuto con i valori sui lati), **Stili** (gli stili calcolati che contano, senza quelli di serie) e **Attributi**, con «Selettore» e «HTML» da copiare e «Mostra» che scorre la pagina fino a lui. **Scegli nella pagina** accende il selettore: l'elemento sotto il puntatore si illumina, un clic lo sceglie (Esc rinuncia) e l'albero si apre fino a lui. L'albero si ricarica quando la pagina ha finito di costruirsi (`ready`) o con «Aggiorna».
- **Archivio:** i cookie del sito dal `WKHTTPCookieStore` (anche HttpOnly, con dominio, scadenza e Secure) e il local storage.

**Come raccoglie i dati.** WebKit non dà la rete né la console a chi lo usa: lo fa `webkit/src/devtools.js` nel mondo della pagina, attivo solo mentre gli strumenti sono aperti e solo sulla scheda in vista (`WebView::set_devtools`). Sostituisce i metodi di `console`, ascolta gli errori, legge il resource timing del browser (`PerformanceObserver` con `buffered`, così vede anche le richieste di prima) e avvolge `fetch` e `XMLHttpRequest` per metodo e stato; manda tutto a gruppi ogni 200 ms al gestore `sailDevtools`, che esiste solo in quel momento. Dal secondo giro (sotto) le intestazioni vere e i corpi delle risposte ci sono; i tempi a fasi restano solo per il proprio sito o per chi manda `Timing-Allow-Origin`. Tiene al massimo 2.000 messaggi e 3.000 richieste, in liste virtuali (`uniform_list`).

**Dal 27 novembre sera le schede sono otto, sul modello di quelle di Chrome** (richiesta dell'autore: «tutte le funzionalità possibili, fatto bene, bello e organizzato»). La testata ha le schede come icone (quella in vista dice il nome), poi la **vista dispositivo** (telefono) e la **resa della pagina** (tavolozza), e la x. Il bordo sinistro si trascina per allargare il pannello (400 punti al minimo, la larghezza resta in `Settings::devtools_width`). Ogni scheda è un modulo in `browser/devtools/`:
- **Elementi** (`elements.rs`), **Console**, **Rete** come sopra; Console e Rete hanno un campo per filtrare e il cestino accanto, la Rete le intestazioni delle colonne, e la Console raggruppa i messaggi uguali consecutivi con un contatore;
- **Sorgenti** (`sources.rs`): i file della pagina (l'HTML di adesso, gli script e gli stili, anche quelli scritti nella pagina) da filtrare, e il visore con numeri di riga, colori per JS, CSS e HTML, **Impagina** per il codice minimizzato (`lay_out`), ricerca nel file, Copia e Apri. Il testo lo legge la pagina (`__sailSource`, con la cache); se un altro sito non lo permette lo legge Sail fuori dalla pagina (`sail_webkit::fetch_text`, `NSURLSession`);
- **Prestazioni** (`performance.rs`): il caricamento in una barra a fasi (redirect, DNS, connessione, TLS, attesa del server, download, costruzione), i **Web Vitals** (FCP, LCP, CLS, TTFB, INP, DOM pronto) con il giudizio buono / da migliorare / scarso alle soglie di Google, il peso per tipo (per numero di file quando gli altri siti nascondono i byte), la struttura (elementi, profondità, immagini, script), la memoria del processo della scheda e i fotogrammi al secondo misurati per 1,5 s («Misura la fluidità»);
- **Applicazione** (`application.rs`): local e session storage, cookie (anche HttpOnly, da `WKHTTPCookieStore`), IndexedDB, Cache, service worker, manifest; a sinistra le sezioni con i conteggi, ogni voce si cancella passandoci sopra, «Svuota» la sezione, «Cancella tutti i dati del sito» usa la cancellazione per sito di WebKit;
- **Sicurezza** (`security.rs`): il verdetto in alto (sicura, con contenuti in chiaro, non sicura, certificato non valido), la catena dei certificati con le scadenze (da `serverTrust` della WKWebView con le funzioni di Security.framework), i contenuti misti, i moduli in chiaro, i siti di terze parti contattati con le richieste bloccate, i permessi del sito in Sail e cosa dichiara la pagina (CSP, referrer, iframe, script esterni);
- **Controlli** (`audit.rs`): tre punteggi (accessibilità, SEO, buone pratiche) e i controlli uno per uno, i falliti in cima; ognuno si apre col consiglio e gli elementi colpevoli, che si aprono nell'albero degli Elementi con un clic. Controlla testi alternativi, nomi di pulsanti e link, etichette dei campi, id doppi, lingua, ordine dei titoli, contrasto dei testi, titolo e descrizione, viewport, un solo h1, canonical, noindex, https, doctype, codifica, immagini troppo grandi o senza dimensioni, link con noopener, numero di elementi.

**Vista dispositivo** (`device.rs`): una barra sopra la pagina con iPhone 16, iPhone SE, Pixel 9, iPad Air, Portatile, Desktop, il pulsante per girarlo e le misure; la pagina viene messa a quella larghezza al centro, rimpicciolita con la `magnification` della WKWebView se non ci sta, e riceve lo user agent del dispositivo (poi si ricarica). **Resa della pagina**: pagina scura, chiara o come Sail (`NSAppearance` sulla WKWebView, che i siti leggono come `prefers-color-scheme`), bordi attorno a tutti gli elementi, ricarica senza cache. Chiudendo gli strumenti tutto torna com'era (`reset_rendering`).

Comando di prova: `devtools elements|console|network|sources|performance|application|security|audit|device|fps|pick|<codice da eseguire>` (con `pick` acceso, `devtools document.querySelector('h1').click()` sceglie un elemento senza mouse).

### Il secondo giro degli strumenti: tutto quello che mancava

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

### L'ispettore web con l'aspetto di Sail

Dal 27 novembre l'ispettore di WebKit (menu Sviluppo, ⌥⌘I, o clic destro «Ispeziona elemento») ha i colori di Sail. Non è un ispettore nuovo: è quello di WebKit, che è una pagina HTML (`inspector-resource:///Main.html`, in `WebInspectorUI.framework`), con sopra un foglio di stile di Sail:
- `WebView::style_inspector` (`mac.rs`) prende la vista dell'ispettore col metodo privato `inspectorWebView` di `_WKInspector` e ci aggiunge uno `<style id="sail-theme">` (ogni volta lo rimpiazza, quindi si può ripetere);
- quando l'ispettore si apre WebKit chiama il metodo privato del delegato `_webView:didAttachLocalInspector:` (`WebEvent::InspectorOpened`), anche dal clic destro; Sail allora applica lo stile più volte nei primi 3 secondi, perché la pagina dell'ispettore si carica un attimo dopo (`Browser::style_inspector`);
- `webkit/src/inspector-dark.css` mette le variabili di colore dell'ispettore (`--background-color`, `--text-color`, `--selected-background-color`, `--tab-bar-background`…) ai blu di Sail, arrotonda le schede, assottiglia le barre di scorrimento e ammorbidisce i colori del codice; si usa solo quando Sail non è sul tema chiaro. `inspector.css` mette il codice in SF Mono sempre. **Dentro l'ispettore `prefers-color-scheme: dark` non scatta**: per questo il tema scuro lo sceglie Sail.

Per verificare: le foto della finestra di prova vengono scurissime, meglio misurare i pixel (prima `#424242`, dopo `#0E1A31`).

### Colori e misure

In `crates/sail/src/style.rs`: il blu notte del marchio (sfondo da `#0F1B33` a `#070B14`, pannello `#0B1426`, riquadri sospesi `#16223B`), barra laterale larga 248 punti, 8 punti di margine attorno alla pagina, riga dei pulsanti della finestra alta 44 punti. L'autore ama i fondi continui con sfumature e poca roba in vista.

### Comandi utili

```bash
cargo run -p sail                                   # avvio in sviluppo (usa la cartella dati vera!)
SAIL_DATA_DIR=/tmp/prova cargo run -p sail -- example.com   # prova con dati a parte
cargo test --workspace                              # tutti i test
cargo clippy --workspace --all-targets              # controlli
scripts/install.sh                                  # crea o aggiorna /Applications/Sail.app
scripts/window-shot.sh foto.png                     # foto della sola finestra di Sail
cargo run -p sail-core --example convert --release -- lista.txt   # misura una lista dell'adblock
scripts/memory-bench.sh https://www.youtube.com/    # memoria di Sail con quelle pagine (vedi «Misurare la memoria»)
swift scripts/memory.swift <pid>                    # memoria di una Sail aperta e dei suoi processi WebKit
```

Aiuti per le prove:
- **`SAIL_DEBUG=1`:** scrive nel terminale ogni evento delle pagine.
- **`SAIL_DEBUG_SWITCH=4`:** passa alla scheda successiva dopo 4 secondi, e di nuovo dopo altri 4. Serve a vedere cosa succede a un video, per esempio l'aggancio e il ritorno, senza toccare la finestra.
- Gli indirizzi passati da riga di comando si aprono in schede nuove; gli argomenti che iniziano con `-` vengono ignorati.
- I comandi di `debug-commands` comprendono `palette` e `close-palette`, che aprono e chiudono la barra dei comandi, e `blank`, che apre una scheda vuota.

### Misurare la memoria

Sail non è un processo solo: ogni pagina gira in un processo `com.apple.WebKit.WebContent`, più uno per la grafica (`WebKit.GPU`) e uno per la rete. macOS li attribuisce all'app che li ha fatti nascere (il suo processo «responsabile»), e Monitoraggio Attività somma tutto sotto Sail.

- **`swift scripts/memory.swift <pid>`** elenca Sail e i suoi processi WebKit con la memoria come la conta Monitoraggio Attività (`phys_footprint`). Una Sail aperta dal Finder è responsabile di se stessa; una lanciata dal terminale condivide il responsabile del terminale, e allora contano solo i processi WebKit nati dopo di lei. Quelli di Safari o di Chrome non contano mai.
- **`scripts/memory-bench.sh <pagine>`** lancia `target/release/sail` con la cartella dati `target/bench-data`, aspetta `WAIT` secondi (30) e misura. Le liste dell'adblock si scaricano e compilano al primo giro e restano, quindi il primo giro non vale come misura. Per confrontare due build: `SAIL_BIN` e `SAIL_BENCH_DATA` diversi.
- **La finestra deve essere visibile.** Una finestra coperta GPUI non la disegna, e la sua memoria grafica non si vede. Le prove sulla grafica vanno fatte con la finestra di prova scoperta, per esempio sullo schermo esterno.
- **Dentro un processo:** `footprint -p <pid>` divide per categoria (memoria di WebKit, grafica, IOSurface, malloc); `heap <pid>` conta gli oggetti vivi, per esempio `CAMetalLayer` per sapere quante finestre di GPUI sono ancora in memoria.

Cosa si è visto il 27 novembre:
- la parte grossa sono le pagine, ed è memoria dei siti («WebKit Malloc»): Gmail e YouTube stanno sui 450–700 MB l'uno, come in WebKit nudo;
- il processo di Sail sta fra 150 e 260 MB con una finestra: circa 100 MB di grafica di GPUI vanno e vengono da un avvio all'altro, senza un motivo trovato. La barra dei comandi non perde memoria: dopo 20 aperture resta viva una sola superficie Metal;
- la Sail dell'autore, accesa da due giorni e mezzo, era a 442 MB. Aveva anche 490 MB di superfici grafiche, ma nella colonna **«Reclaimable»** di `footprint` (le colonne sono Dirty, Clean, Reclaimable): memoria che macOS può riprendersi quando vuole, che Monitoraggio Attività non conta. Non è una perdita. La crescita da 150–260 a 442 MB invece va osservata nel tempo, con il registro della memoria.

### Il registro della memoria

`memory_log.rs`: ogni **15 minuti** (il primo dopo un minuto) Sail scrive quanta memoria usa, in `memory/` dentro la cartella dei dati:
- `memory-log.csv`: una riga per campione, da aprire in Numbers. Contiene ora, minuti di accensione, totale, Sail, pagine, GPU, rete; la memoria di Sail per tipo (grafica, IOSurface e IOSurface recuperabile, malloc, malloc di WebKit); finestre, schede sveglie e addormentate, pressione sulla memoria e la pagina più pesante;
- `memory-AAAA-MM-GG.jsonl`: lo stesso, con ogni processo e ogni scheda (sito senza indirizzo completo, sveglia o no, MB del suo processo). Un file al giorno.

I processi vengono da `webkit/src/processes.rs` (`app_processes`, come `scripts/memory.swift`); la memoria di ogni scheda dal processo della sua pagina, che WebKit dice con il metodo privato `_webProcessIdentifier`, usato solo dove esiste. La divisione per tipo viene da `/usr/bin/footprint` (circa un secondo, in sottofondo). Si spegne nelle impostazioni («Registro della memoria»). Nel menu Sviluppo ci sono «Mostra registro della memoria» e «Registra la memoria adesso». Per le prove `SAIL_MEMORY_LOG_SECONDS` cambia l'intervallo. I comandi di prova `sleep-others` (addormenta tutte le schede tranne quella in vista) e `palette`/`close-palette` sono in `debug_command`.

Misurato il 27 novembre con 6 schede leggere e il tetto di 4: dopo un minuto le sveglie sono scese a 4 e il totale da 706 a 292 MB.

---

## 3. Cosa è stato fatto

Tutto il 23 novembre 2026, sul branch `develop`:

| Commit | Contenuto |
|---|---|
| `77af240` | Prototipo: finestra GPUI con le `WKWebView`, schede, barra degli indirizzi, menu, PiP automatico |
| `638e6af` | Adblock nativo con le regole di WebKit |
| `906c564` | Preferiti, spazi, sessione salvata, cronologia con suggerimenti, schede addormentate, icone dei siti |
| `8b4b804` | Download con il pannello in fondo alla barra laterale |
| `92223c1` | Video agganciato nella barra laterale, trascinabile fuori verso il PiP di sistema |
| `a08e2db` | `Sail.app` in Applicazioni con l'icona |

Dopo questi: `SAIL_DATA_DIR`, `scripts/window-shot.sh` e questo documento; poi il profilo di WebKit, gli angoli sul contenitore, più finestre e i link aperti dalle altre app.

Poi, su richiesta dell'autore, il lavoro per farne un browser completo, a tappe:
1. **Le basi:** finestre di dialogo delle pagine, file da caricare, accesso HTTP, permessi, pagine aperte da altre pagine legate alla loro, zoom per sito, stampa, schede chiuse.
2. **Le sovrimpressioni:** la barra comandi al posto del campo degli indirizzi, la ricerca nella pagina, l'indirizzo del link sotto il puntatore, i menu nativi del clic destro.
3. **Le impostazioni:** la finestra con ⌘,, il motore di ricerca, il sonno delle schede, l'adblock per sito, la cancellazione di cronologia e dati.
4. **Schede e barra laterale:** trascinare le schede, «Sposta in», la barra laterale larga a piacere e nascondibile, la cronologia con ⌘Y.
5. **Oltre:** il sonno con la memoria che scarseggia, le pubblicità di YouTube, i video nei frame incorporati, le estensioni.

Il 24 novembre, su richiesta dell'autore: il pulsante della barra laterale, il bordo per allargarla più facile da prendere, il cursore a manina sempre, le pubblicità di Twitch e le estensioni complete (pulsanti, finestrelle, schede e finestre, permessi chiesti dopo, pagine delle opzioni).

### Come è stato verificato

- **74 test** (63 in `core`, 8 in `webkit`, 3 nell'app), clippy senza segnalazioni.
- **Foto della sola finestra** (`screencapture -l`, oggi in `scripts/window-shot.sh`). Le pagine non possono essere disegnate fuori dallo schermo come in Keel, perché sono viste di WebKit.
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

## 4. Cosa resta da fare

### Subito: le prove a mano

Cose che qui non si potevano provare senza usare il mouse e la tastiera nella finestra:
- «Nuova finestra» dal menu File, da ⌘N e dal Dock; la chiusura di una finestra con altre aperte; un preferito aggiunto in una finestra che compare nell'altra;
- trascinare il video agganciato fuori dalla barra laterale;
- i menu del clic destro (schede, preferiti, download);
- rinominare uno spazio (dal menu del suo nome), eliminarlo;
- del 28 novembre sera, terza parte: «Aggiungi a Sail» sul Chrome Web Store fino all'estensione installata (provato solo che il pulsante si accende e cambia nome), scegliere la cartella dei download, i menu «…» delle estensioni;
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
  - le finestrelle nella barra sottile, sotto il pulsante;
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

### Prossimi lavori possibili (da scegliere con l'autore)

La lista del 24 novembre è stata fatta tutta (vedi «Il giro del 24 novembre»), tranne:

- **Non si può, per ora:**
  - le passkey: servono il permesso di Apple per i browser e l'account sviluppatore;
  - le notifiche dei siti (Web Push): WebKit non le dà alle app come Sail;
  - il riempimento delle password di Safari: non esiste nelle `WKWebView` delle altre app (Sail ha il suo, nel portachiavi);
  - il «native messaging» delle estensioni: 1Password non si sblocca con la sua app;
  - il riassunto con Apple Intelligence e la traduzione di macOS: i framework (Foundation Models, Translation) sono solo per Swift; servirebbe un piccolo aiutante in Swift;
  - VoiceOver sui controlli disegnati da GPUI: GPUI non ha ancora l'accessibilità.
- **Da fare più avanti:**
  - trascinare un link dalla pagina nella barra laterale, e una scheda fuori dalla finestra: GPUI riceve solo file trascinati da fuori;
  - notarizzazione e aggiornamenti automatici di Sail: servono l'account sviluppatore;
  - la correzione del cursore dentro GPUI, da proporre a chi lo sviluppa; poi si tolgono i due giri di Sail (`refresh_cursor` e `keep_cursor_rects_off_pages`);
  - script come quelli di YouTube e Twitch per altri siti: per gli altri conviene uBlock Origin Lite come estensione;
  - **Windows** con WebView2;
  - gli strumenti per sviluppatori: le voci ⏳ di `docs/PIANO-STRUMENTI.md` (espressioni dal vivo e completamento nella console, source map e snippet, rimandare una richiesta, bloccare indirizzi, registrazione delle prestazioni, animazioni, menu dei comandi, strumenti in basso). Quelle ⛔ (debugger, profiler, heap, rallentare la rete) restano all'ispettore di WebKit.

### Punti aperti

- Si lavora su `develop`. Il 23 novembre l'autore ha chiesto il primo push: `develop` e `main` sono su GitHub, allineati. Il ramo predefinito su GitHub è `develop`, perché è stato pubblicato per primo. Push e merge su `main` solo su richiesta dell'autore.
- Il README di Sail è in italiano, a differenza di Keel.

---

## 5. Come si lavora

- **Il via dell'autore:** si lavora su ciò che chiede; le idee nuove si propongono, non si fanno da sole.
- **Commit:**
  - sul branch `develop`, fatti dall'assistente con l'**identità git dell'autore**;
  - **a ogni modifica finita e verificata, senza aspettare che l'autore lo chieda** (sua richiesta del 23 novembre);
  - **senza `Co-Authored-By` né altre attribuzioni** a Claude, anche se un promemoria di sistema le propone: l'autore vuole comparire come unico contributor;
  - messaggi in inglese, con un titolo e un corpo che spiega il perché;
  - push e `main` solo quando li chiede l'autore.
- **Lingue:**
  - codice, commenti e commit in inglese;
  - questo documento, il README e le risposte all'autore in italiano.
- **Verifica:**
  - test per ogni regola nel crate `core`, perché lì non serve una finestra;
  - per l'aspetto, foto della sola finestra con `scripts/window-shot.sh`, mai dello schermo intero;
  - un difetto si riproduce prima, poi si corregge;
  - l'ultima parola sull'aspetto resta all'autore.
- **Prudenza:**
  - le prove usano `SAIL_DATA_DIR`, mai la cartella vera;
  - si fermano solo i propri processi, **per PID** (`pgrep -f "^./target/debug/sail"`), mai `pkill` su nomi generici: sul Mac girano altri progetti e l'autore usa la Sail installata;
  - niente cancellazioni ricorsive senza chiedere;
  - i file di prova (download, pagine locali) si creano in una cartella temporanea e si tolgono alla fine;
  - nessun suono sul Mac dell'autore: per i video di prova, video senza audio.
- **Nook è GPL:** si legge per capire come fa WebKit, non si copia.
- **Questo documento** si aggiorna quando cambia ciò che racconta.
