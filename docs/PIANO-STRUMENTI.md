# Gli strumenti di Sail confrontati con Chrome e Safari

Ricerca del 27 novembre 2026 sulle funzioni di Chrome DevTools e del Web Inspector di Safari, voce per voce, con quello che Sail ha fatto. Fonti: la documentazione di Chrome DevTools (developer.chrome.com/docs/devtools), il Web Inspector Reference di WebKit (webkit.org/web-inspector), web.dev su LCP e INP in Safari 26.2.

**Come si legge:** ✅ c'è in Sail · 🟡 c'è in parte · ⏳ si potrebbe fare, non ancora · ⛔ WebKit non lo dà a chi lo usa (resta l'ispettore di WebKit, menu Sviluppo → «Ispettore di WebKit»).

Il limite di fondo: una WKWebView non espone il protocollo dell'ispettore. Sail vede la pagina dal suo interno (`devtools.js`, attivo solo con gli strumenti aperti) e dai delegati di WebKit, anche privati (`_WKResourceLoadDelegate` per la rete). Quello che vive solo nel motore (debugger, profiler, heap) resta all'ispettore di WebKit.

## Elementi

| Funzione | Stato | Note |
|---|---|---|
| Albero del DOM che segue la pagina | ✅ | `MutationObserver`; aperti e scelto riallineati |
| Ricerca per testo, selettore, XPath | ✅ | «n di m», frecce, ⇧Invio indietro |
| Copia selettore, percorso JS, XPath, HTML, testo, stili | ✅ | menu dell'elemento |
| Nascondi (H), elimina (⌫), annulla (⌘Z), variabile globale | ✅ | |
| Modifica attributi e come HTML | ✅ | |
| Trascinare i nodi per spostarli | ⏳ | |
| Stati forzati (:hover, :focus…) | ✅ | regole copiate con un attributo |
| Riquadri sopra l'elemento (margin, border, padding, contenuto) | ✅ | |
| Righelli, sovrapposizione di grid e flex | 🟡 | distintivi flex/grid nell'albero; il disegno delle linee no |
| Shadow DOM, anche chiuso; frame dello stesso sito | ✅ | `attachShadow` avvolto dall'inizio della pagina |
| Stili: regole, specificità, ereditati, sovrascritti, pseudo-elementi | ✅ | |
| Stili di altri siti | 🟡 | letti da Sail e mostrati, in sola lettura |
| Stili: spegnere, riscrivere, aggiungere, nuova regola, colori | ✅ | campioni di colore; il selettore di colore no |
| Riga del file di una regola | 🟡 | apre il file dove compare il selettore (il CSSOM non dà la riga) |
| Dichiarazioni non valide | ⛔ | il CSSOM le scarta |
| Modificare selettori e at-rule, elenco delle modifiche | ⏳ | |
| Calcolati con filtro e la regola che li mette | ✅ | |
| Box model | ✅ | |
| Event listener (con antenati, rimozione) | ✅ | visti quelli aggiunti con gli strumenti aperti |
| Interrompere su modifiche del DOM | ⛔ | serve il debugger; si potrebbe solo registrarle |
| Proprietà dell'elemento | ✅ | |
| Accessibilità: ruolo, nome, ARIA, stati | ✅ | calcolati da Sail con le regole ARIA, non dall'albero di macOS |

## Console

| Funzione | Stato | Note |
|---|---|---|
| Tutti i metodi di `console` e i formati | ✅ | table, group, time, count, assert, trace, dir, clear |
| Errori e promise rifiutate, richieste fallite | ✅ | |
| Valori che si aprono, elementi verso gli Elementi | ✅ | |
| `await`, `let` tra un comando e l'altro, cronologia con le frecce | ✅ | |
| `$0`, `$_`, `$`, `$$`, `$x`, `copy`, `inspect`, `monitorEvents`, `getEventListeners` | ✅ | |
| `debug`, `monitor`, `queryObjects` | ⛔ | serve il motore |
| Filtro per livello e testo, messaggi uguali raggruppati | ✅ | |
| Filtro con espressioni regolari e `url:` | ⏳ | |
| Espressioni dal vivo, completamento automatico, salva come .log | ⏳ | |
| Valutazione mentre si scrive (eager), `[[Scopes]]`, `[[PromiseState]]` | ⛔ | |
| Scegliere il frame in cui eseguire | ⏳ | `evaluateJavaScript(in: frame)` |

## Sorgenti

| Funzione | Stato | Note |
|---|---|---|
| File della pagina, raggruppati per sito | ✅ | |
| Visore con colori, numeri di riga, «Impagina» | ✅ | |
| Ricerca nel file e in tutti i file | ✅ | |
| Andare alla riga di un messaggio | ✅ | |
| Source map, snippet, workspace, override | ⏳ | |
| Breakpoint, passo passo, scope, stack, watch, pausa sulle eccezioni | ⛔ | ispettore di WebKit |
| Modificare il JavaScript dal vivo | ⛔ | |

## Rete

| Funzione | Stato | Note |
|---|---|---|
| Tutte le richieste con metodo, stato, intestazioni vere | ✅ | `_setResourceLoadDelegate:` |
| Payload, anteprima, risposta, tempi, cookie, messaggi WebSocket | ✅ | |
| Filtri per tipo, terze parti, bloccate, conserva il registro | ✅ | |
| Ordinare per colonna, esportare HAR | ✅ | |
| Copia come cURL e fetch | ✅ | |
| Importare HAR, cercare nei corpi | ⏳ | |
| Rimandare una richiesta modificata | ⏳ | per fetch/XHR |
| Bloccare indirizzi a scelta | ⏳ | con una `WKContentRuleList` |
| Disattivare la cache | 🟡 | «Ricarica senza cache» |
| Rallentare la rete, fuori linea | ⛔ | si potrebbe solo con un proxy locale |
| Indirizzo remoto, priorità, connessione | ⛔ | |
| Filmstrip | ⏳ | `takeSnapshot` |
| Chi l'ha chiesta (initiator) | ⏳ | |

## Prestazioni e memoria

| Funzione | Stato | Note |
|---|---|---|
| Monitor dal vivo: CPU, memoria, elementi, listener, fotogrammi | ✅ | |
| Web Vitals (FCP, LCP, CLS, TTFB, INP) | ✅ | LCP e INP da Safari 26.2 |
| Fasi del caricamento, peso per tipo, struttura | ✅ | |
| Registrazione con tracce (rete, tempi, animazioni) | ⏳ | |
| Flame chart, call tree, rallentare la CPU | ⛔ | ispettore di WebKit (Timelines) |
| Heap snapshot, allocazioni | ⛔ | ispettore di WebKit |
| Elementi staccati dal DOM | ⏳ | con `WeakRef`, senza chi li tiene |

## Applicazione

| Funzione | Stato | Note |
|---|---|---|
| Panoramica: spazio usato e concesso, persistente, contesto | ✅ | |
| Local e session storage: vedere, scrivere, aggiungere, cancellare | ✅ | |
| Cookie con HttpOnly e Secure | ✅ | da `WKHTTPCookieStore`; modificarli ⏳ |
| IndexedDB fino ai record, Cache fino alle risposte | ✅ | |
| Service worker: stato, aggiornare, annullare | ✅ | |
| Manifest e installabilità | ✅ | |
| Cancellare tutti i dati del sito | ✅ | |
| Cache avanti/indietro, frame, Reporting API | ⏳ | |
| Push, sync in background, quota simulata | ⛔ | |

## Sicurezza e controlli

| Funzione | Stato | Note |
|---|---|---|
| Verdetto, certificato con la catena, contenuti misti | ✅ | |
| Intestazioni di sicurezza del documento | ✅ | |
| Cifrario e versione di TLS | ⛔ | |
| Controlli di accessibilità, SEO, buone pratiche | ✅ | |

## Resa ed emulazioni

| Funzione | Stato | Note |
|---|---|---|
| Vista dispositivo, user agent | ✅ | |
| Pagina scura o chiara | ✅ | `NSAppearance` |
| Come in stampa | ✅ | `WKWebView.mediaType` |
| Movimento ridotto, contrasto maggiore, trasparenza ridotta | ✅ | regole copiate e `matchMedia` |
| Difetti della vista e vista sfocata | ✅ | filtro SVG |
| Bordi degli elementi | ✅ | |
| Misuratore dei fotogrammi | ✅ | nel monitor |
| Lampeggio dei ridisegni, bordi dei livelli, spostamenti del layout | ⛔ | |
| Posizione, orientamento, fuso orario, lingua | ⏳ | si possono simulare nella pagina dall'inizio |
| Disattivare JavaScript, immagini, stili | ⏳ | `allowsContentJavaScript`, regole di contenuto |

## Altro

| Funzione | Stato | Note |
|---|---|---|
| Pannello delle animazioni | ⏳ | `getAnimations()` |
| Copertura del CSS usato | ⏳ | |
| Menu dei comandi (⌘⇧P), apri file, vai alla riga | ⏳ | |
| Strumenti in basso o in una finestra a parte | ⏳ | oggi a destra, larghezza regolabile |
| Script di avvio dell'ispettore (Safari) | ⏳ | uno script dell'autore a inizio pagina |
| Registrazione dei canvas e WebGL (Safari) | ⏳ | |
