# Sail

Browser personale e leggero per macOS, scritto in Rust.

- **Interfaccia:** GPUI, il motore grafico di Zed, con gpui-component, come Keel.
- **Pagine:** la `WKWebView` di sistema (WebKit), una per scheda, pilotata con `objc2`. Niente Chromium da compilare.

## Cosa fa il prototipo

- Schede nella barra laterale, barra degli indirizzi (indirizzo o ricerca Google), indietro, avanti, ricarica.
- I link con `target="_blank"`, `window.open` e ⌘‑clic aprono una nuova scheda.
- **Picture in picture automatico:** se stai guardando un video con l’audio, il video passa nella finestrella quando cambi scheda, passi a un’altra app o la finestra non si vede più (altra scrivania, schermo, finestra ridotta). Torna nella pagina quando ci torni tu. Non parte per video muti, in loop o verticali (feed e reel). Un PiP aperto a mano (⌘⇧P) resta finché non lo chiudi.

## Avvio

```bash
cargo run -p sail
```

Si possono passare indirizzi o ricerche, uno per scheda:

```bash
cargo run -p sail -- netflix.com "meteo trento"
```

Con `SAIL_DEBUG=1` Sail scrive nel terminale gli eventi delle pagine.

## Scorciatoie

| Tasti | Azione |
|---|---|
| ⌘T | Nuova scheda |
| ⌘W | Chiudi scheda |
| ⌘L | Barra degli indirizzi |
| ⌘R | Ricarica |
| ⌘[ / ⌘] | Indietro / avanti |
| ⌃⇥ / ⌃⇧⇥ | Scheda successiva / precedente |
| ⌘⇧P | Picture in picture |

## Com’è fatto

| Percorso | Contenuto |
|---|---|
| `crates/core` | modello senza interfaccia: cosa apre la barra degli indirizzi, regole del PiP automatico (con test) |
| `crates/webkit` | le `WKWebView`: creazione, posizione nella finestra, eventi (titolo, indirizzo, video, nuove schede), script nelle pagine |
| `crates/sail` | l’app: finestra, barra laterale, menu e scorciatoie |

Gli script di Sail girano in un *content world* tutto suo: la pagina condivide il DOM ma non può vederli né fingersi Sail.

## Prove

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```
