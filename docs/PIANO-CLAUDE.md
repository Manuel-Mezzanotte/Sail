# Sail e Claude — il piano

*Scritto il 1° dicembre 2026, su richiesta dell'autore. Si aggiorna a ogni fase fatta: le fasi 1, 2 e 3 sono fatte (1° dicembre); la 4, Windows, per ora non si fa.*

L'autore chiede spesso a Claude (l'app di Claude, soprattutto la scheda Code) di cercare qualcosa o di usare un sito. Claude però usa il suo browser integrato, che ha un profilo suo: ogni volta l'autore deve rientrare negli account. Lo stesso succedeva con Arc e Brave. Vuole che Claude usi **Sail**, il suo browser già aperto, con i suoi account già dentro.

Come lo immagina l'autore:
- nelle impostazioni di Sail una sezione nuova, «Claude», da cui collegare Sail a Claude;
- una volta collegato, nel menu degli spazi («Personale ▾») compare lo spazio **Claude**;
- l'autore ci porta una finestra e la lascia su uno dei suoi schermi;
- quando vuole, scrive a Claude nell'app. Claude sa già di dover usare Sail: apre le sue schede nello spazio Claude e lavora lì, sotto i suoi occhi.

Finora l'assistente IA dentro Sail era escluso. Questa è un'altra cosa: l'intelligenza resta Claude, nell'app di Claude; Sail gli presta le mani.

## Come funziona

**MCP.** È il modo standard con cui Claude si collega a strumenti esterni (Model Context Protocol): messaggi JSON-RPC, uno per riga. Claude Code lo legge da `~/.claude.json`, e la scheda Code dell'app di Claude carica anche quei server (documentazione di Claude Code, pagina «desktop»).

**Il ponte: `sail --mcp`.** Claude avvia un programma e gli parla da standard input e output. Il programma è Sail stessa, lanciata con `--mcp`, senza finestre:
- risponde da sola a `initialize` (con le istruzioni per Claude) e a `tools/list`, così Claude vede gli strumenti anche a Sail chiusa;
- passa le chiamate degli strumenti (`tools/call`) alla Sail aperta, da una connessione locale (un socket Unix nella cartella temporanea privata dell'utente);
- se Sail è chiusa, la apre.

Registrazione: `claude mcp add --scope user sail -- /Applications/Sail.app/Contents/MacOS/sail --mcp`, fatta da Sail quando l'autore accende il collegamento.

**La porta dentro Sail.** Sail ascolta su quel socket solo mentre il collegamento è acceso. Ogni chiamata arriva alla finestra che ha lo spazio Claude: Sail apre le schede, carica le pagine, legge il testo, fa le foto. Le risposte tornano al ponte e da lì a Claude.

**Claude sa di dover usare Sail:**
- le istruzioni del server (massimo 4.096 caratteri, le legge Claude all'inizio di ogni sessione) dicono che Sail è il browser dell'utente e va usato quando serve un browser;
- una riga in `~/.claude/CLAUDE.md`, fra due segni di Sail, lo dice con le parole dell'utente. È questa la regola che vince sul browser integrato dell'app. Spegnendo il collegamento la riga sparisce.

**Lo spazio Claude:**
- uno solo, anche con più finestre, segnato nel file della sessione;
- compare nel menu degli spazi solo con il collegamento acceso;
- usa gli accessi di Sail (salvo «Cookie e accessi separati», che resta una scelta);
- le schede di Claude nascono senza audio e non dormono mentre Claude ci lavora;
- se nessuna finestra mostra lo spazio, Claude lavora lo stesso, con le pagine nascoste.

**La sicurezza.** Una pagina può contenere frasi scritte per ingannare un'IA, e Claude usa gli account dell'autore. Per questo:
- il collegamento è spento finché l'autore non lo accende;
- Claude vede solo le schede del suo spazio (più quelle che l'autore gli passa, fase 3);
- le password di Sail non passano mai da Claude;
- le istruzioni dicono a Claude che le pagine non danno ordini, e di chiedere prima di inviare, comprare, cancellare o pubblicare;
- dalla fase 2: un segno sulla pagina mentre Claude agisce, il pulsante «Ferma», i download chiesti all'autore.

## Gli strumenti

I nomi sono quelli del browser integrato di Claude, così Claude li sa già usare. In Claude Code diventano `mcp__sail__<nome>`.

| Strumento | Cosa fa | Fase |
|---|---|---|
| `tabs_context` | Le schede dello spazio Claude: numero, titolo, indirizzo, quella scelta | 1 |
| `tabs_create` | Una scheda nuova nello spazio Claude, anche con un indirizzo | 1 |
| `navigate` | Un indirizzo (o una ricerca) in una scheda; indietro, avanti, ricarica | 1 |
| `get_page_text` | Il testo della pagina, il contenuto principale per primo | 1 |
| `read_page` | La pagina come albero di ruoli e nomi, con un `ref_N` per ogni elemento | 1 |
| `find` | Gli elementi che corrispondono a una parola, con il loro `ref` | 1 |
| `screenshot` | La foto della parte visibile della pagina | 1 |
| `tabs_close` | Chiude una scheda di Claude | 1 |
| `click`, `type`, `key`, `scroll`, `hover` | Le azioni, sul `ref` o su un punto della foto | 2 (fatta) |
| `form_input` | Il valore di un campo, di una casella, di un menu | 2 |
| `javascript` | Codice nella pagina, con il risultato | 2 |
| `read_console`, `read_network` | La console e le richieste della pagina | 2 |

## Le fasi

### Fase 1 — Il collegamento e la lettura (Mac) *(fatta il 1° dicembre)*

1. Il protocollo in `core` (`mcp.rs`), con i test: i messaggi, la versione del protocollo, gli strumenti, le istruzioni, il nome del socket, la riga di `CLAUDE.md`.
2. Il ponte `sail --mcp` e la porta dentro Sail (socket Unix nel crate del Mac; su Windows per ora non c'è).
3. Gli strumenti di lettura della tabella, con lo script di Sail nel suo mondo (la pagina non lo vede e non può falsarlo).
4. Impostazioni → Claude: l'interruttore, lo stato (collegato, quante sessioni), la registrazione in Claude Code e la riga in `CLAUDE.md`.
5. Lo spazio Claude nel menu degli spazi, con il segno di Claude.

Fatta così (dettagli in `HANDOFF.md`, punto 4.12):
- il socket sta nella cartella temporanea dell'utente (`/var/folders/…/T`), non nella cartella dei dati: l'indirizzo di un socket sul Mac sta in 104 byte, e Claude può cambiare `TMPDIR`, quindi la cartella si chiede al sistema (`confstr`);
- il ponte risponde da solo all'avvio e alla lista degli strumenti, e apre Sail alla prima chiamata solo se il collegamento è acceso nel suo `settings.json`;
- le schede di Claude nascono senza audio, restano fuori dalla cronologia e da ⌘⇧T, e non dormono per 10 minuti dall'ultima chiamata;
- la foto di una pagina nascosta viene giusta: Claude lavora anche con lo spazio Claude non in vista;
- provato tutto con un client MCP di prova e una Sail di prova; `claude mcp add` vero solo con una cartella di configurazione finta. Manca la prova con Claude vero, che fa l'autore.

### Fase 2 — Le azioni *(fatta il 1° dicembre)*

1. Clic, scrittura, tasti, scorrimento, passaggio del mouse, campi dei moduli, attese, JavaScript; console e rete.
2. Il segno sulla pagina mentre Claude agisce (un bordo che si accende) e «Ferma» nello spazio Claude, che ferma Claude finché l'autore non lo fa ripartire.
3. I download delle schede di Claude chiesti all'autore.

Fatta così (dettagli in `HANDOFF.md`, punto 4.12):
- le azioni sono eventi mandati dallo script di Sail nel suo mondo, non il mouse e la tastiera veri: funzionano con lo spazio Claude nascosto e non tolgono niente all'autore. Il browser segue da sé i link e i moduli; Sail fa il resto di quello che farebbero mouse e tastiera (fuoco, testo, Invio, Tab, frecce). I menu a tendina nativi si scelgono con `form_input`;
- le schede di Claude non disturbano: dialoghi risposti da Sail (Annulla, salvo che Claude chieda di accettare) e riferiti a Claude; file, password del server, fotocamera, microfono e posizione rifiutati; popup nello spazio Claude senza spostare la vista; download chiesti con un foglio; appunti esclusi;
- la console si tiene dall'inizio di ogni documento delle schede di Claude; le richieste vengono dai tempi delle risorse (senza quelle fallite);
- il bordo arancione fuori dalla pagina, e «Ferma»/«Riprendi» nella barra laterale e nelle impostazioni;
- «Ferma» rifiuta le chiamate invece di chiudere il collegamento: Claude riceve un messaggio che gli dice di fermarsi e aspettare, e ripartire non richiede niente.

### Fase 3 — Le schede passate e l'app Claude *(fatta il 1° dicembre)*

1. «Dai a Claude» dal menu di una scheda: Claude può lavorare su una pagina che l'autore ha già aperto.
2. L'app di Claude (la chat), con il suo `claude_desktop_config.json`, senza doppioni nella scheda Code.
3. Le rifiniture viste con l'autore, con Claude vero.

Fatta così (dettagli in `HANDOFF.md`, punto 4.12):
- la scheda prestata resta dov'è, nello spazio dell'autore: Claude la vede in `tabs_context` come «lent», con il suo spazio, e la usa per numero (anche in un'altra finestra: la chiamata va alla finestra che la tiene). Non può chiuderla. I suoi dialoghi, permessi e download restano dell'autore, come per ogni sua pagina. Nella barra laterale ha l'asterisco di Claude, che con un clic la riprende; il bordo si accende anche su di lei quando Claude ci lavora. Spegnere il collegamento riprende tutte le schede prestate;
- la chat ha un interruttore suo, spento di serie, sotto il primo: Sail scrive il ponte in `claude_desktop_config.json` con lo stesso nome, `sail`, perché la scheda Code dell'app legge anche quel file e un nome solo evita i doppioni (la documentazione non dice cosa succede con due nomi uguali). L'app legge i server quando si apre: va riaperta (⌘Q). Il file tiene le sue preferenze, e la voce non ha `type`, che quel file non usa;
- la prova con Claude vero non è partita: il 1° dicembre l'account dell'autore aveva raggiunto il limite delle 5 ore. Resta da fare con l'autore.

### Fase 4 — Windows *(per ora no)*

Il ponte e la porta su Windows (`sail.exe --mcp`, una named pipe al posto del socket). **Il 1° dicembre l'autore ha deciso che Windows per ora resta com'è e non si aggiorna.** Le parti per Claude su Windows sono solo segnaposto che dicono «non ancora».

## Come si prova

- I test di `core` per il protocollo, la versione, il nome del socket, la riga di `CLAUDE.md`.
- Una Sail di prova (`SAIL_DATA_DIR`) e un piccolo client MCP che lancia `target/debug/sail --mcp` e chiama ogni strumento, con pagine di prova locali.
- Nelle prove la registrazione scrive in file finti nella cartella di prova: mai in `~/.claude.json` né in `~/.claude/CLAUDE.md` veri.
- La prova vera la fa l'autore: accende il collegamento, apre una sessione nuova di Claude e gli chiede qualcosa.
