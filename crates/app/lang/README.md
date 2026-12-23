# Languages

English is in the code. German is in `de/*.json`: the English words are the key. How the code asks for
words is at the top of [lang.rs](../src/lang.rs). The test `german_is_complete` finds what is missing.
`python3 crates/app/lang/loose.py` lists text in the code that nobody can translate yet.

## German: how Lichtwerk speaks

- Say "du", as on the website. Short, friendly, plain. No "Bitte", no exclamation marks.
- Buttons and menus: the infinitive ("Speichern", "Seite hinzufügen"), first letter large, no full stop.
- Whole sentences where English has them. Do not translate word by word; say what a German lighting
  technician or a teacher would say.
- Space is short. If the German is much longer than the English on a button, find a shorter word.
- No long dashes. Units with a space: "50 %", "2 s". Quotes: „so".
- `{n} lights` needs the same `{n}`. Numbers keep the decimal point.

| English | German |
|---|---|
| light, lights | Lampe, Lampen |
| light type, model, maker, mode | Lampentyp, Modell, Hersteller, Modus |
| lamp (the bulb), Lamps on | Leuchtmittel, Leuchtmittel an |
| cue, cuelist | Cue (der), Cueliste (die) |
| preset, palette | Preset (das), Palette (die) |
| effect, sequence, step | Effekt, Sequenz, Schritt |
| page, frame, button (on a page) | Seite, Rahmen, Button |
| button (on a controller), key (keyboard) | Taste, Taste |
| fader, slider, knob | Fader, Regler, Drehregler |
| Design, Live, Patch, Master, Blackout, Freeze | the same (Freeze: "Freeze") |
| Try out (without the lights) | Ausprobieren |
| Connections | Verbindungen |
| stage, stage plan, preview | Bühne, Bühnenplan, Vorschau |
| truss, riser, screen | Traverse, Podest, Leinwand |
| dimmer, brightness, colour, position | Dimmer, Helligkeit, Farbe, Position |
| warm / cold white, colour temperature | Warmweiß / Kaltweiß, Farbtemperatur |
| pan, tilt, zoom, iris, focus, frost, prism, gobo, strobe, shutter | the same (Fokus, Prisma, Strobe) |
| colour wheel (of a light), colour disc | Farbrad, Farbkreis |
| beam | Strahl |
| fade, fade in, fade out, fade time, crossfade | Überblendung, Einblenden, Ausblenden, Blendzeit, Überblendung |
| hold time | Haltezeit |
| beat, tempo, tap | Beat, Tempo, tippen |
| speed, size, offset, order | Geschwindigkeit, Größe, Versatz, Reihenfolge |
| spread | Verteilen |
| group | Gruppe |
| set by hand, overrides, clear | von Hand gesetzt, von Hand gesetzt, Zurücksetzen |
| universe, channel, address | Universum, Kanal, Adresse |
| lighting desk | Lichtpult |
| controller, assignment, assign | Controller, Zuweisung, zuweisen |
| control set | Tastenbelegung |
| control log, DMX monitor | Protokoll, DMX-Monitor |
| lock, unlock | Sperren, Entsperren |
| undo, redo | Rückgängig, Wiederholen |
| show (a file) | Show (die) |
| take out of use | Außer Betrieb nehmen |
| out of use | Außer Betrieb |
