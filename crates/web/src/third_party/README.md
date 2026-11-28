# Codice di terzi

## twitch-vaft.js

Lo script «vaft» di [TwitchAdSolutions](https://github.com/pixeltris/TwitchAdSolutions),
con licenza MIT (`twitch-vaft-LICENSE`). Sail lo inserisce, così com'è, nelle pagine di
twitch.tv dove l'adblock è acceso (vedi `TWITCH_ADS` in `scripts.rs`).

Le pubblicità di Twitch sono cucite dentro il flusso video, quindi le liste di blocco
non le fermano. Mentre passa una pubblicità, vaft prende il video da un flusso di
riserva che non ne ha. Lo script parla solo con i server di Twitch (`usher.ttvnw.net`,
`gql.twitch.tv`).

- Versione: 37.0.0
- Commit: `f8f86706daf90daa534b26bce5b2f01238667d5f` del 28 febbraio 2026
- SHA-256: `06861594a5e6e984ec3da73a4f25d84bea6a816b97ab7cbf4c80fa205583b3ee`

Twitch cambia spesso il modo in cui manda le pubblicità. Per prendere l'ultima
versione:

```bash
scripts/update-twitch.sh
```

Poi rileggi la differenza con `git diff` prima di fare il commit.

## readability.js

[Readability](https://github.com/mozilla/readability) di Mozilla, la libreria della
lettura semplificata di Firefox, con licenza Apache 2.0 (`readability-LICENSE.md`). Sail la
usa per «Lettura semplificata» (vedi `reader` in `scripts.rs`): prende l'articolo della
pagina e lo mostra con lo stile di lettura di Sail.

- Commit: `ab4027a8b37669745016869a37a504727992b2ba` del ramo `main`, 24 novembre 2026
