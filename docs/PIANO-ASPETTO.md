# Sail — piano dell'aspetto, sul modello di Zephium

*Scritto il 27 novembre 2026, su richiesta dell'autore.*

L'autore ha visto **Zephium** (`github.com/zephium-browser/Zephium`, `zephium.app`), un browser in Rust costruito come Sail (WebKit su Mac, WebView2 su Windows, adblock-rust, schede che dormono), e lo trova «stupendo graficamente», con funzioni e viste molto belle. Vuole portare in Sail quell'aspetto e quelle funzioni.

**Si prendono le idee, non il codice.** Il sito di Zephium dice che il codice è sotto MPL-2.0 (GitHub non mostra la licenza): ogni file copiato resterebbe MPL. Tutto qui si scrive da zero, con GPUI e objc2 come il resto di Sail.

**Vincolo che resta:** la memoria. Ogni effetto deve costare poco: il vetro e le sfocature li fa macOS (window server), le immagini grandi si caricano solo dove servono, niente animazioni continue sullo sfondo. Ogni fase si misura con `scripts/memory-bench.sh` prima e dopo.

L'ordine l'ha scelto l'autore; l'intelligenza artificiale (assistente nella barra laterale) viene più avanti.

## Cosa ha Zephium (visto il 27 novembre)

- Finestra a vetro: il cielo o la scrivania traspaiono dalla barra laterale; Liquid Glass su macOS 26.
- La pagina in un pannello arrotondato con ombra morbida.
- La barra dei comandi galleggia in alto al centro della pagina («Search or enter an address»), sfocata.
- La nuova scheda: un cielo di giorno o di notte, il nome grande, ora e data, e in basso dei gettoni: pubblicità e tracker bloccati, tempo di concentrazione, attività del giorno.
- La barra laterale: pallini della finestra, pulsante della barra, indietro, avanti, ricarica; il selettore Browse/Work; l'indirizzo; lo spazio con il `+`; le schede; in basso il profilo e i preferiti come icone tonde.
- Una vista con la barra laterale ridotta a sole icone.
- Un menu con Ask ⌘E, Note ⇧⌘E, Attività ⇧⌘K, Tempo ⇧⌘U, Cronologia ⌘Y, Download ⇧⌘J, Segnalibri ⇧⌘B, Impostazioni ⌘,.
- Il pannello dell'adblock: quante richieste bloccate nella pagina e da quali domini.
- Un lanciatore da ⌘⇧Spazio, da tutto il Mac: schede, attività, note, cronologia, download.
- Attività scritte a parole («domani alle 10…»), note in Markdown, tempo per sito e modalità concentrazione.

## Fase 1 — Vetro e luce *(fatta il 27 novembre)*

1. **Il vetro:** la finestra con lo sfondo sfocato di macOS (`WindowBackgroundAppearance::Blurred` di GPUI, una `NSVisualEffectView` sotto l'interfaccia) e la barra laterale in colori semitrasparenti, così la scrivania traspare sfocata. Un'impostazione «Vetro», accesa di serie; spenta torna il blu notte pieno.
2. **Il pannello della pagina:** ombra morbida e un filo di luce sul bordo, angoli un po' più tondi.
3. **La barra dei comandi:** in alto al centro sopra la pagina, a pillola, con la sua finestra sfocata: si vede la pagina sotto, appannata.
4. **Il tema chiaro** con lo stesso vetro.

## Fase 2 — La nuova scheda col cielo *(fatta il 27 novembre)*

1. Un cielo di giorno, di tramonto o di notte secondo l'ora, come immagine leggera (caricata solo nella nuova scheda).
2. «Sail» grande, ora e data.
3. I gettoni in basso: pubblicità bloccate oggi, memoria risparmiata dalle schede addormentate, download in corso.
4. Per contare le pubblicità bloccate serve sapere cosa blocca WebKit: il metodo privato del delegato di navigazione che lo dice per ogni richiesta funziona (verificato su corriere.it).

Fatta così: tre cieli dipinti da Sail stessa, il conteggio salvato giorno per giorno, la memoria letta nel momento in cui una scheda si addormenta. Costo: circa 2 MB. Con la fase 4 i cieli sono diventati quattro quadri tessuti di caratteri ASCII. I dettagli sono in `HANDOFF.md`, «La nuova scheda col cielo».

## Fase 3 — Viste e temi *(fatta il 27 novembre)*

1. La barra laterale ridotta a sole icone (⌘S o dal menu), con i preferiti in basso come icone tonde.
2. I temi: Mezzanotte, Chiaro, Cielo (il vetro con una tinta azzurra).
3. Il menu con tutte le sezioni e le loro scorciatoie, aperto da un pulsante nella barra laterale.
4. Il pannello dell'adblock con il conteggio e i domini bloccati.

Fatta così: la barra compatta con ⌘S, che dal 27 novembre ha preso il posto della barra nascosta (i preferiti tondi in basso), il tema Cielo accanto a Mezzanotte e Chiaro, le sezioni dal pulsante a griglia in fondo alla barra laterale (con i temi da scegliere), lo scudo nel campo dell'indirizzo che apre il pannello dell'adblock. Dettagli in `HANDOFF.md`, «Viste, temi e pannelli».

## Fase 4 — I pannelli della giornata *(fatta il 27 novembre)*

1. Attività: scritte a parole, con il giorno capito dal testo, nella barra laterale.
2. Note in Markdown, file tuoi in una cartella.
3. Tempo per sito, oggi e nella settimana, e la modalità concentrazione che blocca i siti che distraggono.
4. Il lanciatore da ⌘⇧Spazio, da tutto il Mac.

Fatta così: attività a parole (⇧⌘K), note Markdown con anteprima (⇧⌘E; dal 28 novembre sera scritte formattate sul posto, accanto alla pagina), tempo per sito e concentrazione (⇧⌘U), lanciatore globale. Insieme, su richiesta dell'autore, i cieli della nuova scheda rifatti in quattro ore (mattino, mezzogiorno, tramonto, notte), come quadri tessuti di caratteri ASCII. Dettagli in `HANDOFF.md`, «I pannelli della giornata» e «La nuova scheda col cielo».

## Poi

L'assistente nella barra laterale (⌘E), che legge la pagina, con le chiavi dell'autore o modelli locali. Per ora l'autore non lo vuole: si riparte solo quando lo chiede lui.
