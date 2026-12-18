# Water

Una piccola app nativa per la barra dei menu di macOS che ti ricorda di bere. Scritta in Rust con AppKit puro: niente webview, niente rete, niente account. Tutto resta sul tuo Mac.

[English](README.md)

## Funzioni

- **Promemoria** a intervalli regolari, con azioni rapide sul banner: *Ho bevuto*, *Rimanda 5 min*, *Ignora*.
- **Fasce silenziose**: più intervalli, per giorno della settimana, anche a cavallo della mezzanotte.
- **Salto intelligente**: i promemoria aspettano se sei assente (schermo bloccato o inattivo) o in riunione (camera accesa o evento di calendario con altre persone). Ne arriva uno solo al ritorno.
- **Pausa** dal menu: 1 ora, 2 ore, fino a domani o finché non riprendi.
- **Obiettivo giornaliero** con goccia che si riempie, serie di giorni, "stop dopo l'obiettivo" opzionale e riepilogo della domenica.
- **Storico**: grafico a pile per settimana, mese e anno di bevuti, rimandati e ignorati; passa il mouse per i numeri, clicca un giorno per correggerlo.
- Icona nella barra con conteggio, progresso (`3/8`) o solo goccia; icona nel Dock opzionale.
- Annulla l'ultimo bicchiere, undici lingue (inglese, italiano, francese, tedesco, spagnolo, portoghese, olandese, polacco, russo, giapponese, cinese semplificato), etichette per VoiceOver.

## Installazione

Serve **macOS 13 o successivo** (Apple silicon).

1. Scarica `Water-<versione>.dmg` dalla [pagina delle release](https://github.com/mattiamalonni/water/releases).
2. Trascina **Water** in *Applicazioni* e aprilo.
3. Consenti le notifiche quando macOS lo chiede; altrimenti Impostazioni di Sistema → Notifiche → Water.

Le build non firmate con un Developer ID vengono bloccate da Gatekeeper la prima volta: clic destro sull'app → *Apri*.

## Compilazione

```bash
./scripts/build-app.sh      # crea Water.app (firma ad-hoc, per il tuo Mac)
./scripts/release.sh        # crea anche dist/Water-<versione>.dmg, .zip e SHA256SUMS
cargo test --release        # test unitari
```

Firma e notarizzazione per la distribuzione sono spiegate in cima a `scripts/release.sh`.

## Privacy e licenza

Vedi [PRIVACY.md](PRIVACY.md). Rilasciata con licenza [MIT](LICENSE).
