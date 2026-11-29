# Sail per Windows — il piano

*Scritto il 28 novembre 2026 notte, su richiesta dell'autore. Si aggiorna a ogni fase fatta: le fasi 1 e 2 sono fatte (28 e 29 novembre notte).*

L'autore vuole Sail anche sul suo PC con Windows, con le stesse funzioni e lo stesso aspetto della versione per il Mac. Le regole restano quelle di sempre:
- **mai un fork di Chromium**: WebView2 è Chromium, ma è un pezzo di Windows, già installato e aggiornato dal sistema, come WebKit sul Mac. Sail non lo compila;
- poca RAM, interfaccia essenziale, un commit per ogni cosa (`HANDOFF.md`, punto 7).

**Come si prova.** Le prove le fa l'autore, alla fine, sul suo PC. Prima si finisce tutto il piano. Durante il lavoro si verifica che la versione per il Mac resti identica, e la versione per Windows si compila e si apre nella macchina virtuale Windows sul Mac (sotto, «Compilare per Windows»).

**Il comando.** Alla fine basta un comando in PowerShell per scaricare l'ultima versione di Sail, installarla e avviarla (fase 8).

---

## 1. Cosa c'è oggi e cosa cambia

| Parte | Righe | Su Windows |
|---|---|---|
| `crates/core` | 4.000 | resta così, salvo i percorsi del Mac (cartella dei dati, native messaging, importazione) |
| `crates/webkit` | 7.500 | **si riscrive** con WebView2, in un crate gemello |
| `crates/sail` | 30.500 | resta quasi tutto: GPUI gira su Windows. Cambiano le scorciatoie (⌘ → Ctrl), la barra in alto (i pulsanti di Windows a destra al posto dei pallini), i menu e le poche chiamate al Mac che oggi stanno qui |

Le chiamate al Mac che oggi stanno fuori da `crates/webkit`, e che vanno spostate:
- `passwords.rs`: il portachiavi (`security-framework`);
- i programmi del Mac lanciati come processi: `sips` (immagini e icone), `open`, `curl`, `ditto`, `xattr`, `footprint`, `PlistBuddy`, `chmod` (in `downloads.rs`, `backdrop.rs`, `adblock.rs`, `services.rs`, `settings_window.rs`, `memory_log.rs`, `extensions.rs`, `browser/interface.rs`, `browser/add_site.rs`);
- i percorsi `~/Library/…` (`paths.rs`, `import.rs`, `core/src/native_messaging.rs`);
- `overlay.rs` e `browser/mod.rs`, che prendono la vista nativa della finestra.

L'app usa il motore in 23 file, con circa 60 funzioni e i tipi `WebView`, `WebEvent`, `Download`, `RuleList`, `Security`, `TabInfo`…

## 2. Come si divide il codice

La richiesta dell'autore: la parte del Mac e quella di Windows **ben divise**, senza mescolarsi. La regola: **l'app non sa su quale sistema gira.** Tutto quello che tocca il sistema sta in un crate per sistema, e i due crate hanno la stessa interfaccia.

```
crates/
  core/      sail-core     le regole, con i test (nessun sistema)
  web/       sail-web      ciò che è uguale sui due sistemi: WebEvent e gli altri tipi,
                           il JavaScript di Sail (scripts, devtools.js, third_party/)
  macos/     sail-macos    il Mac: WKWebView, AppKit, portachiavi, sips…   (oggi crates/webkit)
  windows/   sail-windows  Windows: WebView2, Win32, Gestione credenziali…
  sail/      sail          l'app GPUI: nessun #[cfg(target_os)], nessuna chiamata al sistema
```

- **L'app sceglie il crate** nel suo `Cargo.toml`, con lo stesso nome per tutti e due:
  ```toml
  [target.'cfg(target_os = "macos")'.dependencies]
  platform = { package = "sail-macos", path = "../macos" }
  [target.'cfg(windows)'.dependencies]
  platform = { package = "sail-windows", path = "../windows" }
  ```
  Nel codice dell'app si scrive sempre `platform::…`. Oggi è `sail_webkit::…`.
- **I due crate espongono gli stessi nomi** (`platform::WebView`, `platform::system`, `platform::dialogs`, `platform::passwords`, `platform::images`…) e ripassano i tipi comuni di `sail-web` (`pub use sail_web::*`). Se uno dei due resta indietro, l'app non compila su quel sistema: è il controllo.
- **Il JavaScript è uno solo.** Gli script di Sail mandano i messaggi con una funzione (`__sailPost`) che ogni crate definisce a modo suo: `window.webkit.messageHandlers.sail.postMessage` sul Mac, il canale di WebView2 su Windows. Oggi le chiamate dirette sono cinque. Dove WebKit e Chromium differiscono (il PiP: `webkitSetPresentationMode` contro `requestPictureInPicture`) lo script prova l'uno e poi l'altro.
- **`crates/webkit` diventa `crates/macos`** con `git mv`, così la storia dei file resta. Quello che oggi è comune (gli eventi in `lib.rs`, `scripts.rs`, `devtools.js`, `third_party/`) passa in `crates/web`.
- **Dentro `crates/windows`** i file ricalcano quelli del Mac, con lo stesso nome dove fanno la stessa cosa: `page.rs` (la WebView2 di ogni scheda, il gemello di `mac.rs`), `downloads.rs`, `dialogs.rs`, `overlays.rs`, `system.rs`, `processes.rs`, `hotkey.rs`, `rules.rs`, `extensions/`, `passwords.rs`, `images.rs`.

## 3. Le tecnologie per Windows

- **GPUI su Windows** (`gpui-pre-windows` 0.3.12, già nelle dipendenze di `gpui-pre-platform`):
  - disegna con DirectX 11 e DirectComposition. La composizione non sta sopra le finestre figlie (`CreateTargetForHwnd(hwnd, false)`), quindi **la pagina, una finestra figlia, sta sopra quello che disegna GPUI**, come la `WKWebView` sul Mac. Il modello di Sail non cambia: quello che deve stare sopra la pagina è una finestra a parte;
  - il vetro c'è: `WindowBackgroundAppearance::Blurred` è l'Acrylic di Windows, e ci sono anche `MicaBackdrop` e `MicaAltBackdrop`;
  - i menu nativi di gpui-component fuori dal Mac sono disegnati dentro la finestra (`native_menu/fallback.rs`), quindi finirebbero sotto la pagina: Sail usa i menu di Win32 (`TrackPopupMenu`).
- **WebView2** con il crate **`webview2-com`** 0.39 (licenza MIT), che usa `windows` 0.62 come GPUI: una sola versione delle API di Windows. Ogni scheda ha il suo `ICoreWebView2Controller`, in una finestra figlia della finestra di GPUI (l'`HWND` viene da `raw-window-handle`, `RawWindowHandle::Win32`).
- **Il motore di Brave** (`adblock`, già in `core`), per l'adblock (fase 4).
- **Nessun Swift, nessun C#**: tutto in Rust, come sul Mac.

## 4. WebView2 rispetto a WebKit

Fonti: la pagina di Microsoft «Differences between Microsoft Edge and WebView2», aggiornata a ottobre 2026; le discussioni di WebView2Feedback; la specifica delle estensioni.

**Meglio:**
- **Il protocollo di DevTools** (`CallDevToolsProtocolMethod`, `GetDevToolsProtocolEventReceiver`): rete, console e DOM veri per gli strumenti di Sail, senza avvolgere `fetch` nella pagina. Permette anche di far valere uno script come gesto dell'utente (`Runtime.evaluate` con `userGesture`), che serve al PiP automatico.
- **La sospensione delle schede ferme** (`TrySuspend`) e la memoria che si chiede più bassa (`MemoryUsageTargetLevel`).
- **Profili e finestre private** già pronti (`ProfileName`, `IsInPrivateModeEnabled`).
- **Le API** per download (con pausa e ripresa), permessi, password HTTP, nuove finestre con `window.opener` (`NewWindowRequested` con la vista già pronta), menu del clic destro, testo della barra di stato, icona del sito, audio e silenzio, stampa in PDF, processi della pagina.
- **Widevine** è di serie.

**Peggio, e cosa fa Sail:**
- **L'accesso con Google.** Microsoft scrive che non funziona: Google blocca le webview incorporate. Nelle discussioni c'è chi entra con lo user agent di Chrome, con un'uscita ogni tanto. Sail si presenterà come Chrome su `accounts.google.com`, come già fa sul Chrome Web Store. La prova dell'autore dirà se basta.
- **L'adblock.** Non ci sono i content blocker di WebKit (fase 4).
- **Le estensioni.**
  - Si accendono solo all'avvio (`AreBrowserExtensionsEnabled`) e si installano solo da una cartella (`AddBrowserExtension`). Sail scarica e scompatta già da sé i pacchetti del Chrome Web Store.
  - WebView2 non ha pulsanti né finestrelle delle estensioni: li fa Sail, aprendo `chrome-extension://<id>/popup.html` in una sua WebView2.
  - `chrome.tabs` vede le WebView2 e non le schede di Sail. `tabs.create` di un'estensione non passa da `NewWindowRequested`.
  - Il native messaging è da provare.
- **Il PiP.** Non c'è un'API per l'app: tutto passa dagli script nella pagina, con l'evento `enterpictureinpicture` per sapere dov'è il video.
- **Lo stato delle schede.** Non c'è l'equivalente di `interactionState` (la cronologia avanti e indietro, salvata in `session.json`). Sail salva indirizzo e scorrimento; una scheda riaperta dopo il riavvio riparte senza la sua cronologia. Durante l'uso le schede che dormono si sospendono e la tengono.
- **Gli angoli arrotondati della pagina.** Una finestra figlia è rettangolare. Per gli angoli morbidi serve l'ospitata «visual» (`ICoreWebView2CompositionController`, dentro DirectComposition), che passa a Sail anche mouse e tastiera: si fa dopo il resto (fase 7). Prima ci sono gli angoli dritti.
- **Le notifiche dei siti** non ci sono, come sul Mac.

## 5. Compilare per Windows

**Scelto il 28 novembre notte: una macchina virtuale Windows sul Mac**, al posto di GitHub Actions (che su una repo privata dà macchine con 2 processori, 30–45 minuti la prima compilazione e 10–15 le altre, con un tetto di minuti al mese).
- **La macchina:** app VMPal, «Windows VM 1», Windows 11 Pro ARM64 in italiano, 6 CPU, 12 GB, disco da 96 GB. Ci sono Rust 1.100 (anche il target `x86_64-pc-windows-msvc` per il PC dell'autore, che è x64), Git 2.56 e Visual Studio Build Tools 2026 con il compilatore per ARM64 e per x64 e il Windows SDK 26100 (`fxc.exe` compreso, che GPUI usa in release). WebView2 158 era già installato.
- **L'accesso:** `ssh sailvm` dal Mac, con una chiave fatta apposta (`~/.ssh/id_ed25519_sailvm`, nelle chiavi degli amministratori di Windows) e l'impronta del server fissata (`~/.ssh/known_hosts_sailvm`). La shell è PowerShell 5.1.
- **Il codice:** `scripts/windows/vm.sh <comando>` copia l'albero del Mac in `C:\src\Sail` (con le date dei file, e togliendo lì quello che non c'è più sul Mac) e lancia il comando; `scripts/windows/vm.sh --no-sync <comando>` senza copiare.
- **La grafica:** la scheda di VMPal non ha Direct3D, quindi Windows disegna in software (WARP). Sail si apre lo stesso, più lenta: velocità, video e Netflix si provano sul PC.
- **Tempi misurati:** i test di `core` da zero 53 secondi, dopo una modifica 4; il programma completo si misura con la fase 2.

## 6. Le fasi

Ogni fase finisce con i test, clippy, la versione per il Mac provata in una Sail di prova (deve restare identica), la compilazione per Windows, i commit e l'aggiornamento di questo documento e dell'handoff.

### Fase 1 — Dividere il codice (solo Mac, nessuna funzione nuova) — *fatta il 28 novembre notte*
1. `crates/webkit` → `crates/macos` (`sail-macos`), con `git mv`; il crate è vuoto sugli altri sistemi (`#![cfg(target_os = "macos")]`). *(`e75f4fe`)*
2. Nuovo `crates/web` (`sail-web`): `WebEvent` e gli altri tipi comuni, gli script, `devtools.js`, `third_party/`. `WebEvent` è generico sulle tre cose del sistema (download, pagine nuove, richieste delle estensioni) e ogni crate dà il suo `platform::WebEvent`. I `messageHandlers` diventano `__sailPost` e `__sailDevtoolsPost`, legati da ogni sistema con `scripts::bind`. *(`e75f4fe`)*
3. L'app usa `platform::…` al posto di `sail_webkit::…`. *(`e75f4fe`)*
4. Le chiamate al Mac rimaste nell'app passano nel crate del Mac: `files` (dati, aprire, mostrare, scaricare, scompattare, quarantena, app installate, dati di Chrome e Arc), `images` (`sips`, `PlistBuddy`), `passwords` (portachiavi), `system::add_site_app`. Le cartelle del native messaging escono da `core`, che accetta i percorsi relativi come Chrome su Windows. *(`e1956f2`, `400ed7b`)*
5. Le scorciatoie `cmd-…` diventano `secondary-…` con `KeyBinding::load` (⌘ sul Mac, Ctrl su Windows); le etichette dei tasti passano da `platform::keys::shown`, e `core::keys::on_windows` le scrive alla maniera di Windows. *(`b39d546`)*
6. *Spostato alla fase 2, dove si può vedere:* la barra in alto chiede al sistema dove stanno i pulsanti della finestra (a sinistra sul Mac, a destra su Windows).

Verificato: 137 test e clippy puliti sul Mac; i test di `core` e `web` passano su Windows; una Sail di prova riceve ancora i messaggi delle pagine, scarica e converte le icone dei siti, apre le sezioni dai comandi di prova.

### Fase 2 — Sail si apre su Windows — *fatta il 29 novembre notte*
1. `crates/windows` (`sail-windows`) con gli stessi nomi del crate del Mac; quello che arriva nelle fasi dopo risponde «niente ancora» (adblock, estensioni, password, ricerca nella pagina). *(`c5e83c2`)*
2. La WebView2 di ogni scheda in una finestra figlia: caricare, posizione, mostrare e nascondere, titolo, indirizzo, caricamento con l'avanzamento, indietro e avanti, ricarica e ferma, zoom, silenzio, stampa, sorgente, l'ispettore di Edge. *(`c5e83c2`)*
3. Lo script di Sail in ogni documento e i messaggi verso Sail (`WebMessageReceived`, `__sailPost` legato a `chrome.webview.postMessage`): video, icone, link, clic, accessi. *(`c5e83c2`)*
4. I percorsi di Windows: dati in `%APPDATA%\Sail`, quelli di WebView2 in `%LOCALAPPDATA%\Sail\WebView2` (con `SAIL_DATA_DIR`, accanto ai dati di prova), download in `Download`. *(`c5e83c2`)*
5. La barra in alto con i pulsanti di Windows a destra, su una striscia sopra la pagina (`WindowControlArea`, così Windows sposta, ingrandisce e affianca la finestra). *(`c5e83c2`)*
6. La finestra torna dov'era, anche ingrandita (`window_bounds`). *(`ae0d5b5`)*

Verificato nella macchina virtuale, sulla scrivania vera: Sail si apre, la pagina sta nel suo pannello, `open` dai comandi di prova apre Wikipedia, un clic nella pagina arriva allo script, Ctrl+T dalla pagina apre la barra dei comandi sopra la pagina, la finestra resta ferma tra tre avvii; clippy pulito e 130 test passano su Windows, 137 sul Mac.

**Quello che si è imparato** (vale per le fasi dopo):
- **Il DPI.** VMPal fa girare Windows al 200%. La modalità di WebView2 che scala da sé le misure (`COREWEBVIEW2_BOUNDS_MODE_USE_RASTERIZATION_SCALE`) lasciava la pagina più piccola del pannello: Sail moltiplica i punti per `GetDpiForWindow / 96` e dà pixel.
- **I tasti della pagina.** Quando la pagina ha la tastiera, i tasti vanno alla finestra di WebView2, in un altro processo, e Windows non dice a Sail lo stato di Ctrl e Alt (`GetKeyState` e `GetAsyncKeyState` rispondono «su»). Sail tiene il conto dei modificatori dagli eventi `AcceleratorKeyPressed` e manda la scorciatoia come `WebEvent::Keystroke("ctrl-t")`; la finestra la esegue con `dispatch_keystroke` di GPUI, rimandato alla fine dell'aggiornamento. Copia, incolla, taglia, seleziona tutto, annulla e ripeti restano alla pagina, come Alt con le frecce.
- **Le finestre sopra la pagina.** GPUI su Windows le fa `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`; Sail le dà come proprietario la finestra del browser. Si chiudono quando perdono il primo piano, come sul Mac: anche una finestra di PowerShell nascosta lo ruba, quindi gli strumenti di prova girano con `conhost --headless`.
- **Il vetro.** Windows non mette vetro sotto le finestre sopra la pagina: le loro schede si dipingono quasi piene (`style::glass_tint`, `platform::overlays::NATIVE_GLASS`).
- **Le finestre di dialogo** di Windows aspettano con un loro giro di messaggi: partono un attimo dopo (`later`, un timer di Windows), fuori dall'aggiornamento di GPUI.
- **Per il PC dell'autore** (fase 8): `sail.exe` chiede `VCRUNTIME140.dll`, che nella macchina virtuale c'è per via dei Build Tools: il programma per il PC va compilato con il runtime dentro (`+crt-static`). `WebView2Loader.dll` non risulta fra le DLL importate; Sail l'ha accanto nelle prove (`vm.sh try` la copia).
- **La grafica della macchina virtuale** passa da «Neptune», il driver di VMPal, che ha un suo Direct3D: GPUI disegna senza problemi.

### Fase 3 — Le basi di un browser — *fatta il 29 novembre*
1. Le pagine di Sail uguali sui due sistemi (`sail_web::pages`: la pagina della concentrazione, il sorgente, la lettura semplificata). *(`e0152d0`)*
2. Quello che il crate del Mac fa alle pagine, alla maniera di WebView2 *(`e293bcc`)*:
   - i link delle altre app (`mailto:`, `tel:`…) con `ShellExecute`;
   - la concentrazione che tiene lontani i suoi siti, con la pagina di Sail;
   - i parametri di tracciamento tolti dai link cliccati, https provato e http per i siti che lo rifiutano;
   - la pagina d'errore di Sail (quella dei certificati resta di WebView2, con il suo modo di andare avanti);
   - le pagine aperte da un'altra (`window.open`, `target="_blank"`) in una scheda loro, con `window.opener` (le finestre di accesso); Ctrl‑clic dietro, con Maiusc davanti;
   - fotocamera, microfono e posizione chiesti a Sail, che li ricorda per sito;
   - la ricerca nella pagina (`window.find`), la pagina in PDF, la lettura semplificata, lo user agent, l'indirizzo del link in basso (la barra di WebView2);
   - i dati di un profilo dimenticati, tutti o di un sito (con il protocollo di DevTools).
3. **Restano di WebView2:** avvisi, conferme e richieste delle pagine, la scelta dei file da caricare, la password HTTP. Le schede che dormono fanno come sul Mac: la vista si chiude e resta la foto.

Verificato nella macchina virtuale: `window.open` con l'opener che risponde, Ctrl‑clic dietro, `utm_source` tolto, la pagina d'errore di un sito che non esiste, Ctrl+F con 3 risultati.

### Fase 4 — Adblock e privacy — *fatta il 29 novembre*
1. Il motore di Brave diventa `core::adblock::Blocker`; il crate di ogni sistema prepara le liste a modo suo (`platform::prepare_rules`): JSON di WebKit sul Mac, il motore serializzato su Windows, tenuto su disco per bloccare dalla prima pagina dell'avvio dopo. *(`c60cdd8`, `badaf6e`)*
2. Le richieste delle pagine con l'adblock acceso passano da `WebResourceRequested` (anche quelle dei frame e dei worker); quelle bloccate ricevono un 403 vuoto e contano per lo scudo e la nuova scheda. Gli elementi nascosti con un foglio di stile al `DOMContentLoaded`; gli script di YouTube e Twitch seguono l'adblock del sito. *(`5e81169`)*
3. Il filtro chiede solo gli indirizzi `http` e `https`: i file `blob:` e `data:` della pagina non si bloccano mai. *(`0fc23e3`)*

Verificato su corriere.it: 32 richieste bloccate al primo avvio, mentre i motori si costruivano, 60 in 30 secondi dalla prima pagina al secondo. Il costo per richiesta si misura sul PC.

### Fase 5 — Video, download, finestre sopra la pagina — *fatta il 29 novembre*
1. **I download** nel pannello di Sail: il nome scelto da Sail nella cartella dei download, «Chiedi dove salvare» con «Salva con nome» di Windows, pausa e ripresa con l'operazione di WebView2, il Mark of the Web; la piccola lista di WebView2 non compare. Anche «Salva come PDF» e gli altri file chiedono dove. *(`c7d300c`)*
2. **Il PiP** nella finestrella di Windows, dal menu, dalla scorciatoia e lasciando la scheda di un video guardato. *(`b3a1ef0`)* Il video nella barra laterale resta del Mac (`VIDEO_IN_SIDEBAR`): WebView2 tiene i clic sulla sua pagina, quindi la barra non potrebbe spostare né riportare il video. Su Windows l'opzione non si vede.
3. **I menu del clic destro:** quelli di Sail sono già di Win32 (gpui-component); quello della pagina è di Edge, con «Apri link in una nuova scheda» di Sail al posto della nuova finestra e senza codice QR, condivisione e Web Capture. *(`5ef8845`)*
4. **Il lanciatore** da Ctrl+Maiusc+Spazio, con `RegisterHotKey`. *(`e814c3d`)*
5. **Le anteprime delle schede:** una finestra «layered» di Windows che Sail disegna da sé, con le misure del Mac, e la foto della pagina da `CapturePreview`. *(`66c97ed`, `f14b28d`)*
6. **Le prove:** le pagine di prova nella repo (`scripts/windows/prova/pagine`), un piccolo server in PowerShell su `http://localhost:8123/` con un download lento per pausa e ripresa, clic destro, rotella e spostamenti del mouse veri. *(`95c90b9`, `c5f9ca7`)*

Verificato nella macchina virtuale: download da link `data:`, da `blob:` fatto al clic e da un server (20 MB, pausa al 78% e ripresa, file completo); «Salva con nome» con Salva e con Annulla; il PiP dal comando e lasciando la scheda, e il ritorno; il menu della pagina che apre la scheda; il lanciatore anche con Esplora file davanti; l'anteprima con la foto della pagina.

**Quello che si è imparato:**
- **Una navigazione che diventa download** finisce per WebView2 come «connection aborted» *prima* che arrivi `DownloadStarting`: la pagina d'errore aspetta 400 ms e si fa da parte se parte un download.
- **Il PiP vuole il gesto dell'utente:** lo script passa da `Runtime.evaluate` con `userGesture`.
- **GPUI porta avanti una finestra su Windows un attimo dopo**, con un compito suo: una finestrella aperta prima si chiude quando la finestra torna davanti. Il lanciatore si apre in un compito successivo.
- **Una pagina nascosta mentre la si fotografa** può non rispondere mai: nascondere aspetta la fine della foto, al massimo 300 ms.
- **Per le prove:** `SetCursorPos` sposta il puntatore senza contare come input, e Windows, quando compare una finestra, ricalcola cosa c'è sotto dall'ultimo input vero; nei `onclick` scritti nell'HTML `URL` è `document.URL` (serve `window.URL`); i video con `loop` non contano come guardati.

### Fase 6 — Estensioni e strumenti per sviluppatori — *fatta il 29 novembre*
1. **Le estensioni** *(`25caed5`)*:
   - WebView2 le esegue: ogni profilo con una pagina aperta riceve le cartelle di `extensions/` (`AddBrowserExtension`) e le tiene da un avvio all'altro, con i loro dati; quelle che un avvio prima ha lasciato e che Sail non ha più se ne vanno. La finestra privata non ne esegue, come Chrome. Lo script di compatibilità di WebKit non serve: WebView2 è Chromium.
   - Quello che WebView2 non ha lo fa Sail dal manifest: i pulsanti con nome e icona (WebView2 non dice il numero sull'icona né l'icona cambiata dopo); la finestrella del pulsante, una piccola finestra con una WebView2 sulla pagina dell'estensione, grande quanto il contenuto, accanto al pulsante, che si chiude quando perde il primo piano o apre una pagina (la pagina va nella finestra di Sail); le opzioni in una finestra loro, o in una scheda se il manifest la chiede.
   - Le pagine `chrome-extension:` sono di WebView2, non più passate a Windows come link di un'altra app.
   - **Non ci sono:** il native messaging (WebView2 non lo apre alle app), il clic su un pulsante senza finestrella (WebView2 non permette di avvisare l'estensione: le impostazioni lo dicono), i permessi uno per uno (WebView2 dà quello che il manifest chiede).
2. **Gli strumenti per sviluppatori di Sail** *(`4de35bc`)*: lo script condiviso nella pagina come sul Mac; il resto dal protocollo di DevTools: la console con `Runtime.evaluate` in `replMode` (con `await`), la rete con le intestazioni vere dagli eventi `Network`, la connessione e il certificato dagli eventi `Security`, la vista dispositivo e la resa con `Emulation`, i cookie dal gestore dei cookie di WebView2. «Ispeziona» nel menu della pagina apre gli strumenti di Sail sull'elemento cliccato.
3. L'interfaccia nomina il motore del suo sistema (`system::ENGINE`, `system::ABOUT`). *(`1746293`)*
4. Per le prove: un'estensione di prova (`scripts/windows/prova/estensione`) e `extension <id> options` fra i comandi di prova. *(`bffd706`)*

Verificato nella macchina virtuale: l'estensione di prova carica, il suo script segna le pagine, la finestrella si apre della misura giusta e il suo link apre una scheda di Sail, le opzioni si aprono, spegnerla e riaccenderla funziona, e resta dopo un riavvio; negli strumenti gli elementi, la console (espressioni, istruzioni, `await`), la rete con le intestazioni, la sicurezza con il certificato di example.com, la vista dispositivo, «Ispeziona» sull'elemento giusto. Le estensioni vere dal Chrome Web Store le prova l'autore.

### Fase 7 — Aspetto, sistema, rifiniture — *fatta il 29 novembre*
1. **Una Sail per cartella di dati.** Windows avvia il programma di nuovo per ogni indirizzo aperto da un'altra app e per ogni voce del menu della barra delle applicazioni: la Sail appena avviata passa gli argomenti a quella già aperta (`WM_COPYDATA` a una finestra solo-messaggi col nome della cartella dei dati) e si chiude. La Jump List la fa GPUI dal menu del Dock («Nuova finestra», `--dock-action`). *(`6a1b82c`)*
2. **`sail.exe` con l'icona e la versione** di Sail (`embed-resource`, già usato da GPUI): la barra delle applicazioni, Alt+Tab ed Esplora file mostrano la vela. Il manifest resta quello di GPUI (Common Controls 6, PerMonitorV2). *(`ee8b710`)*
3. **Le password** nella Gestione credenziali di Windows, credenziali generiche «Sail: <sito> <nome>». *(`792ceac`)*
4. **Le parole del sistema:** Esplora file, la Gestione credenziali, il menu Start al posto del Finder, del portachiavi e del Dock; «il sistema» e «questo computer» dove vale per entrambi. *(`31f47ad`)*
5. **Le domande di Sail** nei task dialog di Windows, con le parole di Sail sui pulsanti e «Ricorda la scelta per questo sito». *(`d89f005`)*
6. **Le finestre sopra la pagina** senza il bordo sottile e gli angoli arrotondati che Windows 11 aggiunge. *(`a3eb614`)*
7. **L'importazione da Edge** accanto a Chrome e Arc, sui due sistemi; **il browser predefinito**: Sail lo sa leggendo la scelta per `https` (`SailHTML`), e «Rendi predefinito» apre le App predefinite sulla pagina di Sail. *(`cb3b355`)*
8. **Un sito come app nel menu Start:** un collegamento nella cartella «Sail» con l'icona del sito, che apre il sito in Sail. *(`e38066e`)*
9. **Il registro della memoria** con i processi di WebView2 (motore, pagine, grafica, servizi); ogni processo dice il suo tipo, sui due sistemi. *(`349101c`, `d289d40`)*
10. **I tasti dei browser di Windows:** F5, Ctrl+F5, Alt con le frecce. *(`4406247`)*
11. Per le prove: `vm.sh again` (un secondo avvio), una pagina di accesso, F4. *(`e708cc2`, `c4056d0`)*

Verificato nella macchina virtuale: il secondo avvio passa l'indirizzo e si chiude, la voce della Jump List apre una finestra; l'icona nella barra; una password tenuta e poi elencata; la domanda con «Salva», «Non ora», «Mai per questo sito»; il collegamento nel menu Start; il registro con 189 MB, di cui 49 delle pagine e 38 della grafica.

**Non fatto, e perché:**
- **Il vetro sotto le schede delle finestre sopra la pagina.** Il vetro della finestra principale c'è (Acrylic, con «Vetro»). Per le finestre sopra la pagina servirebbe ritagliare la finestra sulle schede (`SetWindowRgn`) e darle Acrylic: per ora le schede restano piene.
- **Gli angoli arrotondati della pagina:** servirebbe l'ospitata «visual» di WebView2, che passa a Sail anche mouse e tastiera. Restano dritti.
- **La condivisione di Windows:** non è nell'interfaccia di Windows (il menu della barra del Mac non c'è).
- **La registrazione fra i browser e i link `sail://`:** la fa lo script d'installazione (fase 8).

### Fase 8 — Il comando per installare e aggiornare — *fatta il 29 novembre, manca la scelta di dove scaricare*
1. **La versione per i PC:** `scripts/windows/release.ps1` compila in release per x64 con il runtime C dentro `sail.exe` (`.cargo/config.toml`); il caricatore di WebView2 è già dentro, statico. Ne esce `dist/Sail-windows-x64.zip` (31 MB), con la versione in `dist/version.txt`. `vm.sh release` lo fa nella macchina virtuale in circa 4 minuti e lo copia sul Mac. `sail.exe` chiede solo DLL di Windows. *(`1a617ee`)*
2. **`scripts/windows/install.ps1`**, da lanciare con `irm <indirizzo dello script> | iex`:
   - scarica lo zip (con `SAIL_ZIP` usa uno zip già sul disco, per le prove);
   - chiude la Sail installata se è aperta, solo quella, chiedendole prima di chiudersi (così salva le schede);
   - la mette in `%LOCALAPPDATA%\Programs\Sail`, senza toccare i dati in `%APPDATA%\Sail`;
   - crea il collegamento «Sail» nel menu Start;
   - registra Sail fra i browser di Windows (`SailHTML`, `RegisteredApplications`) e per i link `sail://`, solo per l'utente, senza amministratore;
   - la avvia. Rilanciarlo aggiorna. *(`1a617ee`)*
3. **Verificato** nella macchina virtuale con lo zip appena fatto: installata, collegamento e registro a posto, avviata (la versione x64 gira emulata su Windows ARM), poi aggiornata dal secondo lancio, che ha chiuso la Sail aperta e l'ha riavviata.

**Da decidere con l'autore: da dove si scarica.** Lo script scarica da `https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/Sail-windows-x64.zip`, ma la repo è privata e GitHub non dà quei file senza accesso. Le strade:
- **rendere pubblica la repo:** lo zip va in una «release» di GitHub e il comando diventa `irm https://raw.githubusercontent.com/Manuel-Mezzanotte/Sail/main/scripts/windows/install.ps1 | iex` (serve il push su `main`);
- **una repo pubblica solo per le versioni** (lo script e gli zip), lasciando privato il codice;
- **un posto pubblico dell'autore**, per esempio il mini PC dietro Cloudflare: si cambia l'indirizzo in `$release` e il comando punta lì.

## 7. Cosa non ci sarà, o sarà diverso

- Le passkey: da provare. Chromium su Windows usa Windows Hello, ma nelle webview potrebbe non esserci.
- Password di iCloud: c'è l'estensione per Windows di Apple, da provare con il native messaging.
- Il riassunto con Apple Intelligence e Handoff: solo Mac.
- La cronologia avanti e indietro delle schede dopo un riavvio (punto 4).
- VoiceOver o l'Assistente vocale sui controlli di GPUI: GPUI non ha ancora l'accessibilità, come sul Mac.

## 8. Le prove dell'autore, alla fine

Sul PC, dopo il comando della fase 8:
- **l'accesso con Google** su `accounts.google.com` e «Accedi con Google» su un sito terzo;
- Netflix e YouTube con l'audio;
- il PiP automatico;
- un'estensione vera dal Chrome Web Store (uBlock Origin Lite, Bitwarden, Dark Reader);
- la memoria in Gestione attività;
- il vetro e l'aspetto, con le foto di quello che non va.

Tutto quello che non si è potuto provare durante il lavoro va nella lista delle prove a mano dell'handoff.

## 9. Tempi

Circa **3–5 settimane** di lavoro, come stimato il 28 novembre:
- fasi 1–3: una prima versione usabile;
- fasi 4–5: adblock, video, finestre;
- fasi 6–8: estensioni, strumenti, rifiniture e il comando.

La parte lunga è il motore. L'interfaccia c'è già.
