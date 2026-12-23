<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
  <img src="assets/logo-light.svg" alt="Lichtpult" height="80">
</picture>
</p>

<p align="center"><b>Lichtsteuerung, bei der du siehst, was du bekommst.</b><br>
Frei und offen, für Linux, macOS und Windows.</p>

<p align="center"><a href="README.md">English</a></p>

![Klicks durch die Looks einer Show: Mit jedem Klick ändern sich die Lampen auf dem Bühnenplan](docs/pictures/live.webp)

Lichtpult steuert Bühnenlicht über DMX. Du siehst deine Bühne auf dem Bildschirm, jede Lampe dort, wo sie
wirklich hängt, und was sie gerade macht. Klick eine Lampe an, such eine Farbe aus, speichere sie und leg
sie auf einen Button. Das geht mit vier Lampen im Proberaum genauso wie mit einer Halle voller Moving Heads.

> [!NOTE]
> **Lichtpult ist noch jung.** Du kannst es [herunterladen](#download) und ausprobieren, aber es wurde noch
> nicht mit echten Lampen getestet. Verlass dich bei einer Veranstaltung bitte noch nicht darauf.

## Was du damit machen kannst

### Auf eine Lampe zeigen und sie ändern

Wähle Lampen auf der Bühne aus, dreh am Farbkreis, zieh den Strahl dorthin, wo er hin soll. Das Bild
ändert sich dabei sofort. So bereitest du eine ganze Show zu Hause vor, ohne dass eine einzige Lampe
angeschlossen ist.

![Acht Moving Heads auswählen, ihre Farbe ändern und ihre Strahlen bewegen](docs/pictures/colour.webp)

### Bewegung hineinbringen

Wellen, Regenbogen, Lauflichter, Feuer, Kreise: Such einen Effekt aus, und er läuft sofort auf den
gewählten Lampen. Stell die Geschwindigkeit in Sekunden oder passend zum Beat ein, oder zeichne eigene
Kurven und Bahnen.

### Lampen in Minuten einrichten

Such dein Modell in einer freien Bibliothek mit über 650 Lampen und zieh es an seinen Platz. Lichtpult
findet die nächste freie Adresse und zeigt, wem welcher Kanal gehört. Nicht dabei? Beschreib die Lampe
nach der Tabelle in ihrer Anleitung, oder importiere eine GDTF-Datei vom Hersteller.

![Der Bereich Patch: Lampen auf dem Bühnenplan und die Karte ihrer DMX-Adressen](docs/pictures/patch.webp)

### Mit der Musik spielen

Leg deine Looks auf Buttons und Fader oder in eine Liste, durch die du Schritt für Schritt gehst. Bedien
sie mit der Tastatur, einem MIDI-Controller mit leuchtenden Tasten, Ableton Live, VirtualDJ oder einem
DMX-Pult. Effekte folgen dem Beat. Eine Liste kann auch dem Timecode eines Songs oder Films folgen,
dann kommt jeder Cue in der richtigen Sekunde.

### Eine KI fragen

Ein Chat neben der Bühne weiß, wo jede Lampe hängt und was daneben steht. Du kannst also um *„ein warmes
Licht auf die Sängerin, und die hintere Traverse langsam blau“* bitten. Verbinde Claude, ChatGPT, Gemini,
Mistral oder ein Modell auf deinem eigenen Computer. Der Assistent fragt, bevor er etwas ändert, und
Änderungen an der Show kannst du rückgängig machen. Ohne einen Dienst wird nichts an eine KI gesendet.
Andere KI-Programme können sich über MCP verbinden.

![Der Assistent neben der Bühne: Nach einem Cue für den Refrain gefragt, wartet er auf ein Ja, bevor er ihn einschaltet](docs/manual/pictures/de/assistant.webp)

### Deine Lightkey-Shows behalten

Öffne ein Lightkey-Projekt und mach weiter: Lampen, Bühne, Presets, Sequenzen, Cues und MIDI-Zuweisungen
kommen mit. Das Projekt selbst wird nie verändert.

## Was du brauchst

- **Einen Computer** mit Linux, macOS 11 oder neuer oder Windows 10 oder neuer
- **Einen Weg zu den Lampen:** ein USB-Interface (Enttec, DMXking, Eurolite, Open DMX) oder das Netzwerk
  mit Art-Net oder sACN
- **Lampen** mit DMX, oder Philips Hue

Die meisten dieser Verbindungen warten noch auf ihren ersten Test mit einem echten Gerät.
[Was geht und was noch nicht](docs/features.md) sagt, welche (auf Englisch).

## Download

Alle Dateien liegen auf der [Seite mit den Veröffentlichungen](https://github.com/mbirnbach/Lichtpult/releases) (auf Englisch):

| System | Datei |
|---|---|
| Ubuntu 24.04, Mint 22, Debian 13 oder neuer | `.deb` |
| Andere Linux-Systeme | `.AppImage` oder `.flatpak`, dazu `70-lichtpult.rules` für USB-Interfaces |
| macOS | `.dmg`, für Intel und Apple-Chips |
| Windows | `-setup.exe`, oder `-portable.zip` ohne Installation |

Windows warnt vor einem unbekannten Herausgeber: Wähle „Weitere Informationen“, dann „Trotzdem ausführen“.
Das Handbuch führt dich Schritt für Schritt durch [die Installation](docs/manual/de.md#installieren) und
[deine erste Show](docs/manual/de.md#deine-erste-show-in-zehn-minuten).

An deine Lampen wird nichts gesendet, bis du sie unter Verbindungen hinzufügst.

## Selbst bauen

Du brauchst [Rust](https://rustup.rs), CMake, einen C++-Compiler und libclang. Dann:

```bash
cargo run --release -p lichtpult-app
```

Unter Ubuntu, Mint und Debian holt das alles außer Rust:

```bash
sudo apt install build-essential cmake clang libclang-dev pkg-config libasound2-dev libudev-dev libfontconfig-dev libxkbcommon-dev libwayland-dev
```

## Weiterlesen

- **Zum Benutzen:** [Handbuch](docs/manual/de.md), auch [als PDF zum Drucken](site/src/static/de/handbuch/lichtpult-handbuch.pdf)
- **Zum Mitarbeiten, auf Englisch:** [wie es gebaut ist](docs/architecture.md), [das Lightkey-Format](docs/lightkey-format.md),
  [Vergleich mit Lightkey, Punkt für Punkt](docs/lightkey-parity.md), [Pakete und Veröffentlichungen](packaging/README.md),
  [Übersetzungen](crates/app/lang/README.md)

`cargo test` startet die Tests. Mit `LIGHTKEY_PROJECTS=/pfad/zum/ordner` öffnen sie auch deine eigenen Projekte.

## Mithelfen

Hast du Lichtpult mit echten Lampen ausprobiert? [Erzähl uns, wie es lief](https://github.com/mbirnbach/Lichtpult/issues/new?template=hardware.yml),
das hilft gerade am meisten. Wie du Fehler meldest, Texte verbesserst oder am Code mitarbeitest, steht
unter [Mitmachen](CONTRIBUTING.md) (auf Englisch). Schreiben kannst du uns auf Deutsch.

## Lizenz

Lichtpult ist freie Software unter der [GNU General Public License](LICENSE), Version 3 oder neuer. Du darfst
es benutzen, verändern und weitergeben. Wenn du eine veränderte Fassung weitergibst, muss ihr Quelltext zu
denselben Bedingungen verfügbar sein. Es gibt keinerlei Garantie.

Enthalten sind Ableton Link von der Ableton AG (GPL, Version 2 oder neuer) und die Schrift
[Manrope](https://github.com/googlefonts/manrope) ([SIL Open Font License](assets/Manrope-OFL.txt)).
Lichtpult hat nichts mit Lightkey oder der Monospace GmbH zu tun.
