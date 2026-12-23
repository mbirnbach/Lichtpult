# Handbuch für Lichtpult

## Willkommen

Lichtpult ist ein freies Programm, mit dem du Bühnenlicht vom Computer aus steuerst. Du siehst deine Bühne auf dem Bildschirm, jede Lampe dort, wo sie wirklich hängt. Klick eine Lampe an, such eine Farbe aus, speichere sie und leg sie auf einen Button. Während der Show drückst du die Buttons.

Es läuft auf Linux, macOS und Windows. Es passt zu vier Lampen im Proberaum genauso wie zu einer Halle mit vielen Moving Heads.

### Was du brauchst

- **Einen Computer** mit einem 64-Bit-Linux, macOS 11 oder neuer oder Windows 10 oder neuer.
- **Lampen**, die sich über DMX steuern lassen, oder Lampen von Philips Hue.
- **Einen Weg vom Computer zu den Lampen.** Meist ist das ein kleines Kästchen mit USB-Anschluss, ein USB-DMX-Interface. Größere Anlagen nutzen oft das Netzwerk.
- **DMX-Kabel** und Strom für die Lampen.

Du kannst eine ganze Show vorbereiten, ohne dass eine Lampe angeschlossen ist. Das Bild auf dem Bildschirm zeigt, was die Lampen tun würden.

### So liest du dieses Handbuch

Bühnenlicht ist neu für dich? Dann lies zuerst [Die Grundlagen](#die-grundlagen) und mach danach [Deine erste Show in zehn Minuten](#deine-erste-show-in-zehn-minuten). Alles andere schlägst du nach, wenn du es brauchst. Wenn du DMX schon kennst, überspring die Grundlagen.

**Fett** gedruckte Wörter stehen genau so auf dem Bildschirm. **Datei > Öffnen…** heißt: Öffne das Menü **Datei** und wähle dort **Öffnen…**. Tasten sehen so aus: `Strg+S`. Auf dem Mac drückst du Cmd statt Strg. „Rechtsklick“ heißt: Klick mit der rechten Maustaste. Auf dem Trackpad eines Macs klickst du dafür mit zwei Fingern.

> **Achtung:** Lichtpult ist noch jung. Die meisten Lampen und Interfaces, die es ansprechen kann, wurden noch nicht damit ausprobiert. Bau alles rechtzeitig vor deiner Veranstaltung auf und teste es gründlich, nicht erst am Abend selbst.

## Die Grundlagen

### DMX

DMX ist die Sprache, die Bühnenlampen verstehen. Der Computer schickt viele Male pro Sekunde eine lange Liste mit Zahlen an alle Lampen. Die Liste hat 512 Plätze, und jeder Platz heißt **Kanal**. In jedem Kanal steht eine Zahl von 0 bis 255.

Eine Lampe hört nur auf ihre eigenen Kanäle. Ein Kanal bestimmt zum Beispiel die Helligkeit, der nächste, wie viel Rot dabei ist. Die Lampe liest ihre Zahlen und tut, was sie sagen.

### Adresse und Modus

Jede Lampe muss wissen, wo ihr Teil der Liste anfängt. Das ist ihre **Adresse**. Du stellst sie an der Lampe selbst ein, meist an einem kleinen Display mit Tasten, bei älteren Lampen mit winzigen Schaltern.

Viele Lampen können wahlweise wenige oder viele Kanäle benutzen. Diese Einstellungen heißen **Modi**. In einem Modus mit mehr Kanälen kannst du mehr steuern. Ein Modus mit weniger Kanälen spart Platz. Auch den Modus stellst du an der Lampe selbst ein.

> **Achtung:** Adresse und Modus müssen in Lichtpult und an der Lampe gleich sein. Sonst bleibt die Lampe dunkel oder macht seltsame Dinge.

### Ein kleines Beispiel

Du hast zwei LED-Scheinwerfer. Beide stehen auf einem Modus mit vier Kanälen: Helligkeit, Rot, Grün und Blau.

| Lampe | Adresse | Ihre Kanäle |
|---|---|---|
| Links | 1 | 1 Helligkeit, 2 Rot, 3 Grün, 4 Blau |
| Rechts | 5 | 5 Helligkeit, 6 Rot, 7 Grün, 8 Blau |

Damit die rechte Lampe grün leuchtet, müssen die Kanäle 5 und 7 hoch. Ausrechnen musst du das nicht. Du klickst die rechte Lampe an und wählst Grün, und Lichtpult sendet die passenden Zahlen.

Gibst du beiden Lampen die Adresse 1, machen beide dasselbe. Das kann praktisch sein, aber dann kannst du sie nicht mehr einzeln steuern.

### Universum

Eine Liste mit 512 Kanälen heißt **Universum**. Für eine kleine Show reicht eines. Bei vielen Lampen oder bei LED-Streifen mit vielen Kanälen brauchst du ein zweites. Dafür ist ein zweiter DMX-Ausgang mit eigenem Kabel nötig.

### Die Kabelkette

Die Lampen werden hintereinander angeschlossen, als Kabelkette:

1. Ein Kabel führt vom DMX-Interface zur Buchse **DMX IN** an der ersten Lampe.
2. Das nächste Kabel führt von **DMX OUT** an der ersten Lampe zu **DMX IN** an der zweiten.
3. So geht es weiter bis zur letzten Lampe.
4. In **DMX OUT** an der letzten Lampe kommt ein **Endwiderstand (Terminator)**. Das ist ein Stecker mit einem kleinen Widerstand darin. Er verhindert, dass das Signal am Ende des Kabels zurückgeworfen wird.

In welcher Reihenfolge die Lampen in der Kette hängen, ist egal. Es zählt nur die Adresse.

- Nimm DMX-Kabel. Mikrofonkabel haben die gleichen Stecker und funktionieren auf kurzen Strecken oft auch, aber die Lampen können damit flackern.
- Teile das Kabel nicht mit einem Y-Adapter. Wenn du mehrere Abzweige brauchst, nimm einen DMX-Splitter.
- Häng ohne Splitter höchstens 32 Lampen an eine Kette.

> **Achtung:** Lampen, die über Menschen hängen, brauchen zusätzlich zur Klemme ein Sicherungsseil (Safety). Wenn du unsicher bist, hol dir jemanden dazu, der sich damit auskennt.

## Installieren

Lade die Datei für deinen Computer von der Download-Seite von Lichtpult herunter. Auf einem geliehenen Notebook ist Lichtpult vielleicht schon installiert.

### Linux

Es gibt drei Varianten. Mit Ubuntu, Mint oder Debian nimmst du die erste.

**Deb-Paket**, für Ubuntu 24.04, Mint 22, Debian 13 und neuer: Mach einen Doppelklick auf die `.deb`-Datei und installiere sie. Das Paket richtet auch den Zugriff auf USB-DMX-Interfaces ein. Danach findest du Lichtpult bei deinen Programmen.

**AppImage**, für andere Linux-Systeme: Das ist eine einzelne Datei, die du nicht installieren musst. Mach einen Rechtsklick darauf, öffne die Eigenschaften und erlaube, die Datei als Programm auszuführen. Öffne sie danach mit einem Doppelklick.

**Flatpak**: Mach einen Doppelklick auf die `.flatpak`-Datei, falls dein System solche Dateien öffnet. Oder öffne im Ordner der Datei ein Terminal und gib das hier ein, mit dem Namen deiner Datei:

```
flatpak install --user Lichtpult.flatpak
```

### USB-Zugriff für AppImage und Flatpak

Unter Linux darf nicht jedes Programm USB-Interfaces benutzen. Das Deb-Paket kümmert sich darum. Beim AppImage und beim Flatpak machst du es selbst, einmal pro Computer. Du brauchst dafür ein Passwort mit Administratorrechten.

1. Lade zusätzlich die Datei `70-lichtpult.rules` herunter. Du findest sie bei den anderen Downloads.
2. Öffne ein Terminal im Ordner dieser Datei.
3. Gib diese Zeile ein und drück die Eingabetaste:

```
sudo cp 70-lichtpult.rules /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=tty --action=change
```

Zieh danach das Interface ab und steck es wieder ein.

### macOS

1. Öffne die `.dmg`-Datei.
2. Zieh Lichtpult auf den Ordner **Programme**.
3. Öffne Lichtpult aus deinen Programmen. Beim ersten Mal fragt der Mac, ob du ein Programm aus dem Internet öffnen möchtest. Bestätige das.

Dieselbe Datei läuft auf Macs mit Apple-Chip und mit Intel-Prozessor.

### Windows

Es gibt zwei Varianten:

- **Mit Installation:** Öffne die Datei, die auf `-setup.exe` endet, und folge den Schritten.
- **Ohne Installation:** Entpacke die Datei, die auf `-portable.zip` endet, zum Beispiel auf einen USB-Stick, und öffne `Lichtpult.exe`. Die Einstellungen liegen im Ordner `Data` daneben. Lass diesen Ordner also dort, wo er ist.

Vielleicht warnt Windows vor einem unbekannten Herausgeber. Wenn du die Datei von der Download-Seite von Lichtpult hast, klick auf **Weitere Informationen** und dann auf **Trotzdem ausführen**.

### Sprache

Lichtpult spricht Deutsch und Englisch. Es richtet sich nach der Sprache deines Computers. Wenn du eine andere möchtest, öffne **Ansicht** und wähle **Deutsch** oder **English**. Mit **Sprache dieses Computers** richtet es sich wieder nach dem Computer.

## Deine erste Show in zehn Minuten

Hier kommst du Schritt für Schritt vom leeren Fenster bis zu einem Button, der einen Look einschaltet. Lampen brauchst du erst im letzten Schritt.

### 1. Lichtpult starten

Beim ersten Start bietet Lichtpult an, fertige Lampen zu laden. Es sind über 650 Modelle von vielen Herstellern. Klick auf **Lampen laden**. Das dauert ein paar Sekunden, danach brauchst du kein Internet mehr. Hast du gerade kein Internet, klick auf **Jetzt nicht**. Mit **Lampen > Mehr Lampen laden…** kannst du es später nachholen.

![Der Startbildschirm mit den Buttons zum Öffnen einer Show und zum Hinzufügen von Lampen](pictures/de/start.webp)

### 2. Lampen hinzufügen

1. Klick auf **Lampen hinzufügen**. Der Tab **Patch** öffnet sich.
2. Tippe Hersteller oder Modell deiner Lampe in **Lampentyp suchen**. Zum Üben kannst du auch **LED PAR** aus der Liste **Allgemein** nehmen.
3. Klick deine Lampe in der Liste an.
4. Wähle rechts den Modus, der an deiner Lampe eingestellt ist. Zum Üben nimm **Dimmer, RGB (4 Kanäle)**.
5. Gib bei **Anzahl** eine 4 ein.
6. Klick auf **4 Lampen hinzufügen**.

Lichtpult sucht für jede Lampe eine freie Adresse. Die Karte in der Mitte zeigt, welche Kanäle sie benutzen.

![Der Tab Patch mit einem gewählten Lampentyp und den Angaben für vier neue Lampen](pictures/de/add-lights.webp)

### 3. Lampen an ihren Platz ziehen

Oben im Fenster siehst du deine Bühne. Am unteren Rand sitzt das Publikum. Klick auf eine leere Stelle, damit keine Lampe ausgewählt ist. Zieh dann jede Lampe dorthin, wo sie hängt.

### 4. Einen Look bauen

1. Klick auf den Tab **Design**.
2. Zieh auf der Bühne einen Rahmen um alle vier Lampen. Ihre Namen leuchten auf. Jetzt sind sie ausgewählt.
3. Zieh den Fader **Dimmer** nach oben. Die Lampen gehen an.
4. Klick im Farbkreis auf eine Farbe.

Die Bühne zeigt das Ergebnis sofort.

### 5. Als Preset speichern

1. Klick oben auf das Symbol **Als Preset speichern** oder drück `Strg+P`.
2. Gib einen Namen ein, zum Beispiel „Blau“.
3. Klick auf **Preset speichern**.

Das Preset erscheint rechts in der Palette. Es ist gerade an, das erkennst du am weißen Hintergrund. Klick darauf, um es auszuschalten.

Mach auf die gleiche Weise ein zweites Preset mit einer anderen Farbe und schalte es auch aus.

### 6. Auf einen Button legen

1. Klick auf den Tab **Live**.
2. Klick auf **Seite hinzufügen**. Jetzt kannst du die Seite gestalten.
3. Zieh dein erstes Preset aus der Palette auf die Seite. Es wird zu einem Button.
4. Zieh das zweite Preset auf eine leere Stelle daneben. Auch daraus wird ein Button.
5. Zieh diesen Button so weit, bis er den ersten berührt.
6. Klick auf **Fertig**.

### 7. Buttons drücken

Klick auf den ersten Button. Die Lampen auf der Bühne gehen an. Klick auf den zweiten. Die Farbe wechselt, denn [Buttons, die sich berühren, lösen einander ab](#buttons-die-sich-berühren). Klick noch einmal auf den zweiten, um ihn auszuschalten.

Drück jetzt `Strg+S`, um die Show zu speichern.

### 8. Lampen anschließen

Diesen Schritt machst du, wenn die Lampen vor dir stehen.

1. Stell an jeder Lampe den Modus und die Adresse ein, die Lichtpult im Tab **Patch** zeigt. Klick eine Lampe auf der Bühne an, um ihre Adresse zu sehen.
2. Verbinde die Lampen mit DMX-Kabeln und schalte sie ein.
3. Steck dein USB-Interface ein.
4. Klick oben auf **Verbindungen**. Das ist das Symbol mit dem Stecker.
5. Klick unter **DMX-Ausgang** auf **USB**.
6. Wähle dein Interface aus der Liste.
7. Prüfe darunter die Art des Interface. Der Text dabei erklärt, welche die richtige ist.
8. Klick auf **Verbinden**.

Drück einen Button auf deiner Seite. Die echten Lampen sollten jetzt dasselbe tun wie die auf dem Bildschirm. Wenn nicht, hilft dir [Wenn etwas nicht klappt](#wenn-etwas-nicht-klappt).

![Das Fenster Verbindungen mit einem gewählten USB-Interface](pictures/de/connections.webp)

> **Tipp:** An deine Lampen wird nichts gesendet, bis du einen Ausgang verbindest. Du kannst in Lichtpult alles ausprobieren, ohne etwas kaputt zu machen.

## Das Fenster

![Das ganze Fenster mit einer offenen Show: Bühne, Seite mit Buttons und Palette](pictures/de/window.webp)

### Die obere Leiste

Links sind die Menüs, der Name der Show und die Ausgänge, die gerade benutzt werden. Steht „(nicht gespeichert)“ hinter dem Namen, gibt es Änderungen, die du noch speichern musst. Auf dem Mac sind die Menüs wie gewohnt ganz oben am Bildschirm.

In der Mitte siehst du kurze Meldungen und wie viele Lampen von Hand gesetzt sind. Rechts sind diese Buttons, von links nach rechts:

| Button | Was er tut |
|---|---|
| **Als Preset speichern** | Behält, was du von Hand gesetzt hast |
| **Zurücksetzen** | Verwirft, was du von Hand gesetzt hast, und überlässt die Lampen wieder den Cues |
| **Ausprobieren** | Lässt die echten Lampen, wie sie sind, während du auf dem Bildschirm etwas änderst |
| **Freeze** | Hält das Licht so fest, wie es ist |
| **Blackout** | Dimmt alles auf null |
| **Verbindungen** | Zeigt, wohin das Licht geht und was es steuert |
| **Assistent** | Blendet den Chat mit einer KI ein oder aus |
| **Palette** | Blendet die Palette ein oder aus |
| **Sperren** | Schützt die Show vor Änderungen |

Manche davon sind nur Symbole. Lass die Maus kurz darauf stehen, dann siehst du den Namen.

### Die Bühne

Das große Bild ist deine Bühne. Du siehst jede Lampe mit ihrer Farbe, ihrer Helligkeit und der Richtung ihres Strahls.

- Klick eine Lampe an, um sie auszuwählen. Klick auf eine leere Stelle, um keine auszuwählen.
- Halte `Umschalt` und klick, um weitere Lampen auszuwählen.
- Zieh einen Rahmen um mehrere Lampen, um alle davon auszuwählen.
- Gehört eine Lampe zu einer Gruppe, wählt ein Klick die ganze Gruppe aus. Ein Doppelklick wählt nur diese Lampe aus.

### Die Tabs

Unter der Bühne sind drei Tabs:

- In **Design** änderst du Lampen von Hand.
- In **Live** sind die Seiten mit deinen Buttons. Hier fährst du die Show.
- In **Patch** fügst du Lampen hinzu, stellst Adressen ein und richtest die Bühne ein.

Öffnest du einen Effekt oder eine Sequenz, erscheint ein vierter Tab mit deren Namen. **Fertig** schließt ihn.

Du kannst die Kante zwischen Bühne und Tabs verschieben, um einem der beiden mehr Platz zu geben.

### Die Palette

In der Palette rechts liegen deine Presets. Klick auf ein Preset, um es ein- oder auszuschalten. Alles andere, was du damit tun kannst, findest du mit einem Rechtsklick.

**Preset suchen** sucht nach dem Namen. **Unbenutzt** zeigt nur Presets, die in keinem Cue und keiner Sequenz vorkommen.

### Master und Tempo

Der Fader **Master** links dimmt die ganze Show. Normalerweise bleibt er ganz oben. Zieh ihn herunter, wenn es überall dunkler werden soll.

Darunter steht das Tempo in Beats pro Minute (bpm). Tippe im Takt der Musik darauf, um es einzustellen, oder drück im Tab Live die Taste `T`. Für kleine Änderungen zeig mit der Maus darauf und scroll.

### Rückgängig machen und speichern

`Strg+Z` nimmt eine Änderung an deiner Show zurück, `Strg+Umschalt+Z` holt sie wieder. Du kannst bis zu 50 Schritte zurückgehen.

`Strg+S` speichert die Show als Datei. Du kannst eine Kopie weitergeben oder auf einen USB-Stick legen. Die Lampentypen, die du benutzt, sind in der Datei enthalten.

## Lampen und Bühne

### Der Patch

Die Liste deiner Lampen mit ihren Adressen heißt **Patch**. Die Karte im Tab Patch zeigt alle 512 Kanäle eines Universums. Zeig auf einen Kanal, um zu sehen, welche Lampe ihn benutzt.

![Der Tab Patch mit mehreren ausgewählten Lampen und der Karte der Kanäle](pictures/de/patch.webp)

Klick eine Lampe an, um sie rechts zu ändern. Du kannst Name, Modus, Universum und Adresse einstellen und noch mehr:

- **Höhe**: wie hoch sie über dem Boden hängt.
- **Pan umkehren**: für einen Moving Head, der sich falsch herum dreht.
- **Master-Fader ignorieren**: für Lampen, die anbleiben sollen, oder für eine Nebelmaschine.
- **Typ ändern**: wenn dort jetzt eine andere Lampe hängt. Plätze, Presets und Effekte bleiben, soweit die neue Lampe sie kann.

Hast du mehrere Lampen ausgewählt, stellt **Ausrichten** sie mit gleichen Abständen in eine Reihe. **Links drehen** und **Rechts drehen** drehen sie. Mit den Pfeiltasten verschiebst du sie in kleinen Schritten.

### Mehr Lampentypen bekommen

**Lampen > Mehr Lampen laden…** lädt die neueste Liste fertiger Lampen. Sie stammt aus der Open Fixture Library, einem freien Projekt von Ehrenamtlichen. Deine eigenen Lampen und Shows bleiben, wie sie sind.

Ist deine Lampe nicht in der Liste, gibt es drei Wege:

1. Such auf der Website des Herstellers nach einer **GDTF-Datei**. Klick im Tab Patch auf **Lampentypen importieren** und wähle sie aus, oder zieh die Datei auf das Fenster.
2. Nimm aus **Allgemein** eine Lampe mit den gleichen Kanälen in der gleichen Reihenfolge. Für schlichte Scheinwerfer reicht das oft.
3. Beschreib die Lampe selbst. Wie das geht, steht im nächsten Abschnitt.

### Eine eigene Lampe beschreiben

Du brauchst die Anleitung deiner Lampe. Such darin die Tabelle mit den Kanälen, und zwar für den Modus, den du benutzen willst.

1. Klick im Tab Patch auf **Selbst beschreiben**.
2. Gib einen Namen ein.
3. Wähle **Eine Lampe**, **Mehrere Köpfe oder LEDs** oder **LED-Streifen**.
4. Klick für jede Zeile der Tabelle auf **Kanal hinzufügen** und wähle, was dieser Kanal tut. Halte dich an die Reihenfolge in der Anleitung.
5. Bei einem Farbrad oder Goborad trägst du auch die Werte ein: von welcher Zahl bis zu welcher, und was die Lampe dort zeigt.
6. Klick auf **Diese Lampe verwenden**.

Die Lampe steht danach in deiner Liste, für diese Show und alle anderen. Mit einem Rechtsklick in der Liste kannst du sie ändern, kopieren oder entfernen.

### Die Bühne zeichnen

Mit Traversen, Podesten und Menschen auf dem Plan findest du schneller die richtige Lampe.

1. Klick im Tab Patch auf eine leere Stelle, damit nichts ausgewählt ist.
2. Klick auf **Zur Bühne hinzufügen** und wähle etwas aus, zum Beispiel **Traverse**, **Schlagzeug**, **Person** oder **Publikum**. Mit **Bild** legst du ein eigenes Bild auf den Plan.
3. Zieh es an seinen Platz.
4. Zieh an den weißen Punkten, um die Größe zu ändern und es zu drehen.

Du kannst auch einen Rechtsklick auf den Plan machen und **Hier hinzufügen** wählen.

![Traversen, Schlagzeug und Menschen auf dem Bühnenplan, eines davon ist ausgewählt](pictures/de/stage-things.webp)

### Pläne aus anderen Programmen

Planungsprogramme für Bühnen wie Vectorworks, Capture oder grandMA3 können **MVR-Dateien** speichern. Öffne so eine Datei mit **Datei > Öffnen…** oder zieh sie auf das Fenster. Alle Lampen sind dann an ihrem Platz, mit Typ und Adresse, ebenso Traversen und andere Teile der Bühne. Der Plan öffnet sich als neue Show.

Ändert sich der Plan später, wähle **Datei > Aus neuerem Bühnenplan aktualisieren…**. Lichtpult listet auf, was anders ist. Hak an, was du übernehmen willst, und klick auf **Show aktualisieren**. Deine Presets und Cues bleiben.

**Datei > Bühnenplan für andere Programme…** macht aus deiner Show eine MVR-Datei.

### Philips Hue

Auch Hue-Lampen können bei der Show mitmachen. Richte sie zuerst in der Hue-App ein. Der Computer und die Hue Bridge müssen im selben Netzwerk sein.

1. Wähle **Lampen > Philips-Hue-Lampen…**.
2. Klick auf **Suchen** und dann neben deiner Bridge auf **Verbinden**.
3. Drück die runde Taste oben auf der Bridge.
4. Klick neben jeder Lampe, die du haben willst, auf **Hinzufügen**.
5. Zieh die Lampen im Tab Patch an ihren Platz.

**Blinken** zeigt dir, welche Lampe welche ist. Hue-Lampen sind langsam, also nimm für sie keine schnellen Effekte. In einem Entertainment-Bereich werden sie schneller. Den legst du in der Hue-App an und wählst ihn unter **Schnelle Wechsel für** aus.

### Eine Lampe ist kaputt oder fehlt

Wähle die Lampe im Tab Patch aus und klick auf **Außer Betrieb nehmen**. Bei einer einzelnen Lampe setzt du den Haken bei **Außer Betrieb**. Sie bleibt dunkel, behält aber ihren Platz und ihre Presets. Ist sie wieder da, klick auf **Wieder benutzen** oder nimm den Haken weg.

### Eine Liste zum Drucken

**Datei > Lampenliste drucken…** macht ein PDF mit der Adresse jeder Lampe. Nimm es mit, wenn du die Lampen aufhängst und ihre Adressen einstellst.

## Looks bauen

### Lampen von Hand einstellen

Klick auf den Tab **Design** und wähle eine oder mehrere Lampen aus. Für alles, was sie können, siehst du eine Karte. Ein schlichter Scheinwerfer hat **Dimmer** und **Farbe**. Ein Moving Head hat mehr.

![Der Tab Design mit acht ausgewählten Moving Heads und den Karten für Helligkeit, Farbe, Position und Strahl](pictures/de/design.webp)

| Karte | Wofür sie da ist |
|---|---|
| **Dimmer** | Helligkeit |
| **Farbe** | Der Farbkreis oder die festen Farben der Lampe |
| **Weiß und mehr** | Warmweiß, Kaltweiß, Amber, UV und andere zusätzliche LEDs |
| **Position** | Wohin ein Moving Head zeigt |
| **Strahl** | Zoom, Fokus, Strobe, Nebel und Ähnliches |

Was du von Hand setzt, ist stärker als alle Presets und Cues. Oben im Fenster steht, wie viele Lampen von Hand gesetzt sind. **Zurücksetzen** gibt sie wieder frei, `Strg+Rücktaste` ebenso.

> **Tipp:** Folgt eine Lampe deinen Buttons nicht, schau oben ins Fenster. Oft ist sie noch von Hand gesetzt.

### Farbe

Klick oder zieh im Farbkreis. **Helligkeit** macht die Farbe dunkler. Darunter sind deine Lieblingsfarben. Mit **+** behältst du die aktuelle Farbe. Mit einem Rechtsklick entfernst du eine Lieblingsfarbe wieder.

Manche Moving Heads haben statt LEDs ein Farbrad mit festen Farben. Dann siehst du diese Farben und klickst eine davon an.

### Position

Zieh den Punkt in der Karte **Position**. Die Strahlen auf der Bühne folgen ihm. Sind mehrere Lampen ausgewählt, zeigen alle in die gleiche Richtung. Wie jede ihre eigene bekommt, steht unter [Werte verteilen](#werte-verteilen).

### Gobos und Prismen

Ein **Gobo** ist ein Plättchen, das ein Muster in den Strahl bringt. Hat deine Lampe Gobos, siehst du sie als kleine Bilder. Klick eines an, um es zu benutzen. Danach kannst du es drehen lassen, seinen Winkel einstellen oder es wackeln lassen. Ein **Prisma** teilt den Strahl in mehrere auf und funktioniert genauso.

Die Bilder sind Skizzen, die nach den Namen der Gobos gezeichnet sind. Das echte Muster kann anders aussehen.

### Mehrere Lampen

Wenn du Lampen oft zusammen benutzt, mach eine Gruppe daraus. Wähle sie aus und drück `Strg+G`, oder wähle **Gruppen > Ausgewählte Lampen gruppieren**. Ab dann wählt ein Klick alle zusammen aus.

Du kannst Lampen auch durch Tippen auswählen. Tippe in Design oder Patch den Anfang eines Namens:

- `mh` wählt alle Lampen aus, deren Name mit MH beginnt.
- `mh2` wählt nur MH2 aus.

**Kopieren** merkt sich, was eine Lampe gerade tut. Wähle andere Lampen aus und klick auf **Einfügen**, damit sie dasselbe tun. Das geht auch zwischen verschiedenen Modellen, soweit sie das Gleiche können. Effekte kommen als neues Preset mit.

### Werte verteilen

Mit **Verteilen** bekommt die erste Lampe einen Wert, die letzte einen anderen, und dazwischen geht es schrittweise vom einen zum anderen.

1. Wähle im Tab Design mindestens zwei Lampen aus.
2. Klick auf **Verteilen**.
3. Wähle, was du verteilen willst, zum Beispiel die Farbe.
4. Stell die Werte bei **Erste Lampe** und **Letzte Lampe** ein.

So entsteht ein Farbverlauf oder ein Fächer aus Strahlen. **Von außen zur Mitte** macht beide Seiten gleich.

### Einzelne LEDs

Manche Lampen haben mehrere LEDs oder Köpfe, die du einzeln einstellen kannst. Wähle solche Lampen aus und klick auf **Einzelne LEDs**. Jetzt siehst du sie aus der Nähe. Klick LEDs an oder zieh darüber und stell nur diese ein. Mit `Esc` kommst du zurück zu den ganzen Lampen.

### Presets

Ein Preset merkt sich, was du von Hand gesetzt hast. Es kann alles enthalten oder nur eine Sache. So kann ein Preset eine Farbe enthalten und ein anderes eine Position. Dann kannst du beide zusammen benutzen.

Kleine Presets lassen sich leichter wiederverwenden. Für den Anfang reichen ein paar für Farben, ein paar für Positionen und ein paar für die Helligkeit.

- Speichern: Drück `Strg+P`.
- Ändern: Stell die Lampen von Hand ein, mach einen Rechtsklick auf das Preset und wähle **Mit von Hand gesetzten Werten aktualisieren**.
- Sehen, welche Cues es benutzen: Mach einen Rechtsklick darauf und wähle **Wo es verwendet wird**.

Änderst du ein Preset, ändern sich alle Buttons mit, die es benutzen.

### Standardwerte

Der Standard ist das, was eine Lampe tut, wenn ihr sonst nichts etwas vorgibt. Ein Moving Head kann dann zum Beispiel auf die Mitte der Bühne zeigen. Stell die Lampe ein, klick auf den Titel der Karte, etwa **Position**, und wähle **Als Standard nehmen**.

### Effekte

Ein Effekt bringt Bewegung ins Licht.

1. Wähle die Lampen aus. Ist keine ausgewählt, nimmt der Effekt alle.
2. Klick in der Palette auf **Neuer Effekt**.
3. Klick einen an. Er läuft sofort.

![Die Liste der fertigen Effekte für Helligkeit, Farbe und Bewegung](pictures/de/effect.webp)

| Art | Effekte |
|---|---|
| **Helligkeit** | **Welle**, **Atmen**, **Beat-Blitz**, **Lauflicht**, **Hin und zurück**, **Funkeln**, **Eigene Kurve** |
| **Farbe** | **Regenbogen**, **Farbwechsel**, **Farblauf**, **Tropfen**, **Feuer** |
| **Bewegung** | **Kreis**, **Acht**, **Schwenk**, **Nicken**, **Eigener Pfad** |

Ein Effekt ist ein Preset, deshalb liegt er jetzt in der Palette. In seinem Tab kannst du ihn ändern:

- **Geschwindigkeit**: mit **Nach Zeit** in Sekunden, mit **Im Beat** passend zur Musik.
- **Lampen**: welche Lampen mitmachen und in welcher Reihenfolge er über sie läuft.
- **Versatz, erste bis letzte**: wie weit die Lampen auseinander sind. Bei 0 % machen alle dasselbe.
- **Aussehen**: Farben, Größe und anderes, je nach Effekt.

Eine Lampe braucht auch Helligkeit. Wenn du vom Effekt nichts siehst, setz den Haken bei **Lampen einschalten** oder schalte ein Preset mit Helligkeit ein.

**Weiteren Effekt hinzufügen** legt einen zweiten in dasselbe Preset, zum Beispiel einen Farblauf zu einem Kreis. **Als Vorlage speichern** behält einen Effekt mit seinen Einstellungen, damit du ihn in dieser Show auch für andere Lampen nehmen kannst.

### Kurven und Pfade zeichnen

Bei **Eigene Kurve** zeichnest du, wie die Helligkeit steigt und fällt. Bei **Eigener Pfad** zeichnest du, wohin die Strahlen wandern. Auch bei vielen anderen Effekten kannst du die Form ändern.

- Zieh einen Punkt, um ihn zu verschieben.
- Zieh an der Linie, um einen Punkt hinzuzufügen.
- Mach einen Doppelklick auf einen Punkt, um ihn zu entfernen.
- Unter **Fertige Formen** findest du etwas zum Anfangen.

![Die gezeichnete Helligkeitskurve mit ihren Punkten](pictures/de/curve.webp)

### Sequenzen

Eine Sequenz spielt Presets nacheinander ab. Nimm sie für ein Lauflicht oder für einen langsamen Wechsel zwischen mehreren Farben.

1. Klick in der Palette auf **Neue Sequenz**.
2. Zieh Presets aus der Palette in die Liste der Schritte.
3. Stell ein, wie lange jeder Schritt stehen bleibt und wie lange die Blende zum nächsten dauert. Mit **Im Beat** richtet sich beides nach der Musik.
4. Wähle die Reihenfolge: vorwärts, rückwärts, vor und zurück oder zufällig.

Du kannst auch Lampen von Hand einstellen und auf **Gesetzte Werte hinzufügen** klicken. Jeder Schritt kann eigene Zeiten haben. Nimmst du den Haken bei **Wiederholen bis zum Stopp** weg, hört die Sequenz nach so vielen Runden auf, wie du angibst.

![Eine Sequenz mit drei Schritten, ihren Zeiten und ihrer Reihenfolge](pictures/de/sequence.webp)

### Programme und Befehle

Viele Lampen haben eigene Programme, zum Beispiel einen eingebauten Farbwechsel. Wenn Lichtpult sie kennt, findest du sie im Tab Design unter **Programme und Einstellungen**. Die Bühne auf dem Bildschirm kann sie nicht zeigen, denn nur die Lampe weiß, wie sie aussehen.

Wähle ein Programm aus der Liste. Bei manchen erscheint darunter ein Regler, zum Beispiel für die Geschwindigkeit. **Aus** beendet das Programm. Du kannst ein Programm in einem Preset speichern, genau wie eine Farbe.

Bei manchen Lampen bekommen andere Kanäle eine neue Aufgabe, solange ein Programm läuft. Dann stellt zum Beispiel der Dimmer die Geschwindigkeit des Programms ein. Wenn Lichtpult das von deiner Lampe weiß, kümmert es sich darum. Bei diesen Lampen beendet **Blackout** auch das Programm, damit die Lampe wirklich dunkel wird.

Unter **Befehle** gibt es Dinge wie einen Reset. Wähle einen Befehl und klick auf **Senden**.

Manche älteren Moving Heads haben ein Leuchtmittel, das extra eingeschaltet werden muss. Das machen **Lampen > Leuchtmittel an** und **Lampen > Leuchtmittel aus**. Unter **Verbindungen** kannst du einstellen, dass es von selbst passiert, wenn die Lampen verbunden werden und wenn Lichtpult beendet wird.

### Presets aus einer anderen Show

**Datei > Presets aus anderer Show holen…** öffnet eine andere Show, auch eine mit anderen Lampen. Hak die Presets an, die du haben willst, und wähle, welche deiner Lampen die Rolle welcher anderen übernimmt.

## Die Show fahren

### Seiten, Buttons und Cues

Im Tab **Live** fährst du die Show von **Seiten** aus. Eine Seite hat Buttons, Fader und auf Wunsch eine Liste mit Cues. Du kannst zum Beispiel für jede Band eine eigene Seite machen.

Hinter jedem Button steckt ein **Cue**. Ein Cue besteht aus einem oder mehreren Presets und ihren Blendzeiten. So schaltet ein Button eine Farbe, eine Position und einen Effekt zusammen ein.

### Eine Seite bauen

Klick auf **Seite bearbeiten**. Die Seite zeigt jetzt ein Raster, und du kannst alles darauf ändern.

- Zieh ein Preset aus der Palette auf die Seite, um einen Button zu machen.
- Zieh ein Preset auf einen Button, um es zu diesem Cue hinzuzufügen.
- Zieh einen Button, um ihn zu verschieben, und zieh an seiner Ecke, um seine Größe zu ändern.
- **Neuer Button** macht einen Button aus allem, was gerade an ist: aus Presets der Palette und aus Werten, die von Hand gesetzt sind.
- **Neuer Rahmen** zeichnet einen Rahmen mit Titel um Buttons, damit die Seite übersichtlich bleibt.
- **Neue Seite** legt eine weitere Seite an.

Klick einen Button an, um ihn rechts zu ändern. Wenn du so weit bist, klick auf **Fertig**.

![Eine Seite beim Bearbeiten, rechts die Einstellungen eines Buttons](pictures/de/edit-page.webp)

Die nützlichsten Einstellungen für einen Button:

| Einstellung | Was sie tut |
|---|---|
| **Einblenden**, **Ausblenden** | Wie lange das Licht zum Kommen und Gehen braucht |
| **Button**, **Fader** | Mit einem Fader stellst du die Helligkeit des Cues stufenlos ein |
| **Nur an, solange gedrückt** | Das Licht ist an, solange du drückst, gut für Blitze |
| **Priorität** | Wollen zwei Cues dieselbe Lampe, gewinnt die höhere Zahl |
| **Beim Öffnen der Show einschalten** | Für ein Grundlicht, das immer da sein soll |
| **Leuchtet kurz beim Schließen der Show** | Moving Heads bleiben dort, wo dieser Cue sie hinstellt, bevor alles dunkel wird |
| **Nicht, solange Lichtpult gesperrt ist** | Für Buttons, die nicht alle drücken sollen |

### Buttons, die sich berühren

Buttons, die sich berühren, lösen einander ab. Schaltest du einen ein, geht der andere mit einer weichen Blende aus. Leg deine Farben direkt nebeneinander, dann ist immer nur eine davon an.

Buttons mit einer Lücke dazwischen beeinflussen sich nicht. Sie können zusammen an sein.

Setz den Haken bei **Immer einen davon anlassen**, wenn ein zweiter Klick den letzten nicht ausschalten soll.

### Regler für einen laufenden Cue

Ein Cue kann Regler haben, zum Beispiel für Geschwindigkeit, Helligkeit oder Farbton. Klick auf **Seite bearbeiten**, dann auf den Button und auf **Regler hinzufügen**. Der Regler erscheint unter der Seite. Ein Rahmen kann Regler für alle seine Buttons haben, eine Seite Regler für alle Cues in ihrer Liste.

Klick auf die Zahl über einem Regler, um ihn auf seinen Anfangswert zurückzustellen.

### Die Cueliste

Für ein Theaterstück oder ein Konzert mit festem Ablauf nimmst du eine **Cueliste**. Du gehst sie Schritt für Schritt mit einer einzigen Taste durch.

1. Klick auf **Seite bearbeiten**.
2. Klick für jeden Schritt auf **Neuer Listen-Cue** oder zieh Presets in die Liste.
3. Gib jedem Cue einen Namen, zum Beispiel „Szene 2, Abend“.
4. Stell unter **Blendzeit** die Zeit ein.
5. Klick auf **Fertig**.

![Eine Seite mit einer Cueliste und den Buttons Zurück, Go, Pause und Stopp](pictures/de/cuelist.webp)

**Go** startet den nächsten Cue, **Zurück** geht einen Schritt zurück. Im Tab Live tut die Leertaste dasselbe wie **Go**.

- Mit **Von selbst weiter** geht es nach einem Cue ohne dich weiter, und zwar nach der Zeit, die du unter **Haltezeit** einstellst.
- **Diesen Cue überspringen** lässt einen Cue aus, ohne ihn zu löschen.
- **Pause** hält die Uhr der Liste an. **Weiter** lässt sie weiterlaufen.
- Mit dem Regler unter den Buttons blendest du von Hand in den nächsten Cue.

Wird die Liste lang, wähle mehrere Cues aus und klick auf **Gruppieren**. Die Gruppe hat einen Namen, und du kannst sie zuklappen. Die Cues laufen in derselben Reihenfolge wie vorher.

### Überblendungen

Mit der kleinen Kurve neben einer Blendzeit bestimmst du, wie das Licht überblendet: gleichmäßig, langsam am Anfang, in Stufen oder so, wie du es zeichnest. Zeigst du darin auf mehrere Lampen, können einige davon anders überblenden.

### Blackout, Freeze und Ausprobieren

**Blackout** dimmt alles auf null. Klick noch einmal darauf, und das Licht kommt zurück. Im Tab Live geht das auch mit der Taste `B`.

**Freeze** hält das Licht so fest, wie es ist, egal was du tust. Das hilft, wenn du Buttons ändern willst, ohne dass es jemand sieht.

**Ausprobieren** ist dafür da, während der Show den nächsten Look vorzubereiten. Die echten Lampen bleiben, wie sie sind, nur das Bild auf dem Bildschirm ändert sich. Klick danach auf **An die Lampen senden**, um deinen Look zu zeigen, oder auf **Änderungen verwerfen**, um ihn zu vergessen.

### Mit der Tastatur spielen

Im Tab Live geht `Leertaste` zum nächsten Cue in der Liste. Mit den Pfeiltasten suchst du einen Button aus, und `Leertaste` drückt ihn dann. `Esc` lässt ihn wieder los.

Hast du einen Fader ausgesucht, tippe einen Wert: `5` heißt 50 %, `55` heißt 55 % und `05` heißt 5 %. Alle Tasten stehen unter [Tastenkürzel](#tastenkürzel).

Du kannst auch jedem Cue eine eigene Taste geben. Mehr dazu unter [Tasten für Cues](#tasten-für-cues).

### Mehrere Seiten oder Bildschirme

**Ansicht > Neues Fenster mit Live-Seite** öffnet eine weitere Seite in einem eigenen Fenster, zum Beispiel auf einem zweiten Bildschirm. Alle Seiten, die du siehst, spielen gleichzeitig. Seiten, die in keinem Fenster sind, ruhen, bis du sie wieder zeigst.

**Ansicht > Zwei Live-Seiten nebeneinander** teilt das Fenster. Bis zu vier Seiten sind möglich.

**Ansicht > Vorschau in eigenem Fenster** zeigt die Bühne in einem eigenen Fenster. **Ansicht > Vollbild an/aus** nutzt den ganzen Bildschirm.

### Sperren

Klick oben auf **Sperren**, damit niemand aus Versehen die Show ändert. Die Buttons funktionieren weiter. Du kannst ein Passwort setzen oder das Feld leer lassen. **Nur die Live-Seite erlauben** blendet auch den Tab Design und die Palette aus. Das ist gut, wenn Gäste oder jüngere Kinder die Buttons drücken.

Zum Entsperren klickst du noch einmal auf dasselbe Symbol. **Datei > Passwort entfernen** schafft das Passwort ganz ab. Hast du das Passwort vergessen, beende Lichtpult und lösch die Datei `lock.json` im Ordner mit den Einstellungen:

- Linux: `.local/share/Lichtpult` in deinem persönlichen Ordner. Er ist versteckt. In den meisten Dateimanagern zeigt `Strg+H` versteckte Ordner an. Das Flatpak hat einen eigenen Ordner für seine Einstellungen, unter `.var/app/app.lichtpult.Lichtpult`.
- macOS: `Library/Application Support/Lichtpult` in deinem Benutzerordner.
- Windows: `%APPDATA%\Lichtpult`, oder der Ordner `Data` bei der Variante ohne Installation.

Die Sperre schützt vor Versehen und neugierigen Händen. Wer dein Benutzerkonto benutzen kann, lässt sich davon nicht aufhalten.

### Nach einem Neustart

Geht der Computer mitten in der Show aus, öffne die Show wieder. Lichtpult fragt, ob es zurückholen soll, was an war. Klick auf **Wiederherstellen**. Mit **Immer** passiert das jedes Mal ohne Nachfrage. Später änderst du das mit **Ansicht > Letzten Stand immer wiederherstellen, ja/nein**.

## Controller, Musik und andere Programme

### Ein MIDI-Controller

Ein MIDI-Controller ist ein Gerät mit Tasten, Fadern oder Drehreglern. Steck ihn ein, und Lichtpult findet ihn von selbst.

1. Mach einen Rechtsklick auf einen Cue, eine Seite, den Master oder einen Button wie **Blackout**.
2. Wähle **MIDI oder Taste zuweisen**.
3. Drück die Taste oder beweg den Fader an deinem Controller.

Hat dein Controller beleuchtete Tasten oder Motorfader, folgen sie der Show.

**Datei > MIDI und Tasten** zeigt alle deine Zuweisungen. Unter **Hinzufügen** gibt es Aufgaben, für die es im Fenster keinen Button gibt, zum Beispiel **Nächste Seite**, **Tempo tippen** oder Fader für die ausgewählten Lampen. **Optionen** neben einer Zuweisung ist für besondere Fälle da, etwa für einen Fader, der verkehrt herum arbeitet.

![Das Fenster MIDI und Tasten mit mehreren Zuweisungen](pictures/de/midi.webp)

### Tasten für Cues

Mit den Tasten am Computer geht das genauso. Wähle **MIDI oder Taste zuweisen** und drück eine Taste. In **MIDI und Tasten** stellst du ein, wie sie wirkt: **Ein und aus**, **Solange gedrückt**, **Nur an** oder **Nur aus**.

Tastenkombinationen mit Strg oder Cmd, die Pfeiltasten, `Esc`, `Tab`, `Entf` und `Rücktaste` haben schon eine Aufgabe und gehen dafür nicht.

### Eine Shift-Taste

Eine Shift-Taste gibt jeder anderen Taste eine zweite Aufgabe. Wähle in **MIDI und Tasten** den Eintrag **Hinzufügen > Shift-Taste** und drück die Taste, die du dafür nehmen willst. Halte sie ab jetzt gedrückt, während du etwas zuweist. Das Bedienelement tut dann allein das eine und zusammen mit Shift das andere.

### Farbige Tasten

Manche Controller, zum Beispiel ein Launchpad, haben Tasten in vielen Farben. Klick neben der Zuweisung auf **Optionen** und setz den Haken bei **Eigene Farben für diese Taste**. Wähle dann die Zahl für an und die für aus. Welche Zahl welche Farbe ist, steht in der Anleitung des Controllers.

### Tastenbelegungen

Mit Tastenbelegungen können dieselben Tasten bei einem anderen Song oder für eine andere Person etwas anderes tun. Klick in **MIDI und Tasten** auf **Tastenbelegungen** und wähle **Neue Tastenbelegung**. Welche gerade gilt, wählst du in der Liste. Auch eine Taste kann zur nächsten Tastenbelegung wechseln.

**Als Datei speichern…** hebt eine Tastenbelegung für eine andere Show oder einen anderen Computer auf.

### Ableton Link

Über Ableton Link teilen sich Musikprogramme im selben Netzwerk das Tempo. Viele Programme und Apps können das.

1. Starte das Musikprogramm und schalte dort Link ein. In Ableton Live klickst du dafür oben links auf **Link**.
2. Öffne in Lichtpult **Verbindungen** und setz den Haken bei **Ableton Link folgen**.

Alle Effekte und Sequenzen, die auf **Im Beat** stehen, folgen jetzt der Musik. Mit **Cueliste mit der Musik starten und stoppen** startet und stoppt auch die gerade gezeigte Cueliste zusammen mit dem Song. Schalte dafür in Ableton Live **Start Stop Sync** ein.

### Tempo von einer MIDI-Clock

Drumcomputer, Keyboards und viele Musikprogramme können ihr Tempo als MIDI-Clock senden. Öffne **Datei > MIDI und Tasten** und setz den Haken bei **Tempo von der MIDI-Clock übernehmen**. Alles, was **Im Beat** läuft, folgt dann diesem Gerät.

### Songs und Filme mit Timecode

Timecode sagt anderen Programmen, an welcher Stelle ein Song oder Film gerade ist, auf den Bruchteil einer Sekunde genau. Kann dein Musik- oder Videoprogramm MIDI-Timecode senden, folgt ihm eine Cueliste. Such in seinen MIDI-Einstellungen nach „MTC“. Ableton Live kann ihn nicht senden, nimm dort Clips.

1. Schick im anderen Programm den MIDI-Timecode an **Lichtpult Input**. Unter Windows brauchst du dafür ein virtuelles MIDI-Kabel, das ist ein kleines Zusatzprogramm.
2. Öffne in Lichtpult **Datei > MIDI und Tasten** und setz den Haken bei **Cuelisten folgen dem MIDI-Timecode**. Während der Song läuft, siehst du dort seine Zeit.
3. Klick auf **Seite bearbeiten**, wähle einen Cue in der Liste und setz den Haken bei **Bei Timecode**.
4. Gib die Zeit ein, zum Beispiel 0:01:23.5. Oder spiel den Song ab und klick im richtigen Moment auf **Jetzt**.

Kommt der Song bei dieser Zeit an, geht der Cue an. Springst du an eine andere Stelle im Song, geht Lichtpult zu dem Cue, der dort hingehört. Stoppt der Song, bleibt das Licht, wie es ist. Dazwischen kannst du weiter **Go** benutzen: Der nächste Cue mit einer Zeit übernimmt dann wieder.

### Clips für Ableton Live

Lichtpult kann für jeden Cue einen Clip machen. Diese Clips legst du in dein Set in Ableton Live, und das Licht folgt dem Song.

1. Klick in **MIDI und Tasten** auf **Clips erzeugen**.
2. In Ableton Live findest du die Clips in der User Library, im Ordner **Lichtpult**.
3. Zieh sie in dein Set.
4. Schick ihre Spur an **Lichtpult Input**, Kanal 16.

Ein Cue bleibt an, solange sein Clip läuft. Wenn du Cues hinzugefügt hast, klick auf **Clips aktualisieren**.

Unter Windows brauchst du zusätzlich ein Programm, das ein virtuelles MIDI-Kabel bereitstellt.

### VirtualDJ

1. Öffne in Lichtpult **Verbindungen** und setz den Haken bei **VirtualDJ den Beat vorgeben und Cues schalten lassen**.
2. Such in den Einstellungen von VirtualDJ nach `os2l` und wähle **Ja**.

Die Effekte folgen jetzt dem Beat der Musik. Um einen Cue mit einem Pad zu schalten, gib dem Pad diese Aktion, mit dem Namen deines Cues: `os2l_button 'Blau'`.

### Ein DMX-Pult

Du kannst deine Cues mit den Fadern und Tasten eines DMX-Pults steuern. Verbinde das Pult über das Netzwerk oder mit einem USB-Interface, das DMX empfangen kann. Wähle in **Verbindungen** unter **DMX-Eingang** den Weg, stell das Universum ein und klick auf **Empfangen**. Mach dann einen Rechtsklick auf einen Cue, wähle **MIDI oder Taste zuweisen** und beweg etwas am Pult.

### OSC

Programme, die OSC sprechen, können Lichtpult steuern, aber nur, wenn sie auf demselben Computer laufen. Die Adresse für einen Cue sieht so aus, mit den Namen deiner Seite und deines Cues:

```
/live/Hauptseite/cue/Rotes_Gegenlicht/activate
```

Den Port findest du unter **Verbindungen** bei **Fernsteuerung**.

### Der Assistent

![Der Assistent neben der Bühne fragt, bevor er einen Cue einschaltet](pictures/de/assistant.webp)

Der Assistent ist ein Chat mit einer KI neben deiner Bühne. Er sieht, wo deine Lampen hängen und was sie können. Bitte ihn zum Beispiel um „ein warmes Licht auf die Sängerin“ oder frag ihn, was ein Cue macht. Du brauchst ihn für nichts: Ohne einen Dienst sendet Lichtpult nichts an eine KI.

Zum Öffnen klickst du oben rechts auf **Assistent**. Beim ersten Mal wählst du, wer antwortet:

- **Mit eigenem Schlüssel:** Claude, ChatGPT, Gemini, Mistral, OpenRouter oder **Anderer Dienst**. Den Schlüssel bekommst du auf der Website des Dienstes. Die meisten verlangen Geld für das, was du nutzt, unabhängig von einem Abo für ihre Chat-App. Füge den Schlüssel ein und klick auf **Verbinden**.
- **Auf diesem Computer:** die kostenlosen Programme Ollama und LM Studio. Nichts verlässt den Computer, aber er muss stark sein. Nimm ein Modell, das Werkzeuge (Tools) benutzen kann, und gib ihm in den Einstellungen des Programms einen großen Kontext, 32.000 oder mehr. Sonst vergisst es die Hälfte von dem, was es braucht.
- **Mit einem Assistenten, den du schon nutzt:** Claude Code, Codex und andere. Sie nutzen ihre eigene Anmeldung und sind für Leute gemacht, die programmieren. Manche können auch Dateien auf deinem Computer lesen.

Was du schreibst, geht an den Dienst, den du wählst, zusammen mit dem, was der Assistent in deiner Show nachsieht, zum Beispiel die Namen von Lampen und Cues. Frag in der Schule oder bei der Arbeit vorher, ob du ihn benutzen darfst.

Wenn du vorher Lampen auswählst, kannst du „diese Lampen“ sagen. Mit Enter schickst du ab, mit Umschalt+Enter beginnst du eine neue Zeile.

**Wann er fragt:**

Oben im Chat wählst du, wie viel er darf:

| Auswahl | Was das heißt |
|---|---|
| **Vor jeder Änderung fragen** | Ohne dein Ja ändert sich nichts. So fängt er an |
| **Nur bei Wichtigem fragen** | Er fragt, bevor er etwas löscht oder etwas für alle Lampen ändert |
| **Nie fragen** | Alles, was er tut, ist sofort auf den Lampen. Besser nicht während einer Show |

**Erlauben** tut genau diese eine Sache, **Nicht erlauben** lässt sie weg. **Alles erlauben** gilt, bis die Antwort fertig ist. **Antwort stoppen** beendet sie sofort. Änderungen an der Show kannst du rückgängig machen wie deine eigenen.

**Ein anderes Modell oder ein anderer Dienst:**

Darüber ist die Liste der Modelle. Größere sind oft besser, aber langsamer und teurer. Am Ende der Liste fügst du mit **Dienst wechseln …** einen weiteren Dienst hinzu. Mit **Trennen** entfernst du dort einen, zusammen mit seinem Schlüssel.

**Neuer Chat** vergisst alles Gesagte und beginnt neu. Mach das, wenn du mit etwas anderem anfängst: Ein langer Chat kostet mehr, und die Antworten werden schlechter.

Eine KI macht Fehler. Nimm **Ausprobieren**, wenn du ihre Ideen vor dem Publikum sehen willst.

Dein Schlüssel liegt bei den Passwörtern des Computers, nicht in der Show. Unter Linux braucht es dafür das Programm `secret-tool` aus dem Paket `libsecret-tools`. Fehlt es, fragt Lichtpult nach jedem Start wieder nach dem Schlüssel. Solange Lichtpult gesperrt ist, ist der Assistent geschlossen.

### KI-Programme außerhalb von Lichtpult

Auch ein KI-Assistent außerhalb von Lichtpult kann mit der offenen Show arbeiten, wenn er MCP kann. Das ist ein verbreiteter Weg, auf dem Assistenten mit Programmen arbeiten. Die Adresse dafür steht unter **Verbindungen** bei **Fernsteuerung**. Er fragt in Lichtpult nicht, bevor er etwas ändert.

Wenn keine KI etwas ändern soll, nimm den Haken bei **KI darf das Licht ändern** weg. Das gilt auch für den Assistenten in Lichtpult.

## Umstieg von Lightkey

Öffne dein Lightkey-Projekt mit **Datei > Öffnen…** oder zieh es auf das Fenster. Lampen, Plätze, Bühne, Presets, Sequenzen, Cues, Cuelisten, MIDI-Zuweisungen und Tastenkürzel kommen mit. Lichtpult speichert die Show in einer eigenen Datei. Dein Lightkey-Projekt wird nie verändert.

Wenn etwas anders funktioniert oder noch nicht geht, erscheint oben das Symbol **Importhinweise**. Lies diese Hinweise, bevor du die Show benutzt.

Prüfe dann diese Dinge:

1. Verbinde die Ausgänge unter **Verbindungen** neu.
2. Probiere jede Seite mit den echten Lampen aus.
3. Beweg jeden Fader und jeden Drehregler an deinem Controller einmal.

Das ist neu:

- Lichtpult läuft auch auf Linux und Windows.
- Es liest GDTF-Dateien der Hersteller und liest und schreibt Bühnenpläne als MVR-Dateien.
- Ein Assistent im Fenster hilft bei der Show, wenn du einen KI-Dienst verbindest. Auch andere KI-Programme können mit der offenen Show arbeiten.

Das fehlt zurzeit: das Interface Stage-Profi und RDM, mit dem man Lampen vom Computer aus einstellt.

## Wenn etwas nicht klappt

### Das prüfst du zuerst

Die meisten Probleme haben eine von vier Ursachen: Strom, Kabel, Adresse oder Modus. Prüfe diese zuerst. Teste dann eine Lampe allein, mit einem kurzen Kabel direkt vom Interface.

### Häufige Probleme

| Was du siehst | Mögliche Ursache | Was hilft |
|---|---|---|
| Alle Lampen bleiben dunkel, auch auf dem Bildschirm | Blackout ist an, oder der Master ist unten | Schalte **Blackout** aus und zieh **Master** hoch |
| Alle Lampen bleiben dunkel, aber der Bildschirm zeigt Licht | Kein Ausgang ist verbunden, oder **Freeze** oder **Ausprobieren** ist an | Schau oben links unter den Namen der Show. Steht dort **Kein Ausgang**, öffne **Verbindungen**. Schalte **Freeze** und **Ausprobieren** aus |
| Eine Lampe bleibt dunkel | Falsche Adresse oder kein Signal | Vergleich die Adresse an der Lampe mit dem Tab Patch. Prüfe das Kabel. Schau nach, ob die Lampe außer Betrieb ist |
| Eine Lampe hat eine Farbe, bleibt aber dunkel | Ihr fehlt die Helligkeit | Zieh ihren **Dimmer** hoch oder füg dem Cue ein Preset mit Helligkeit hinzu |
| Die Farben stimmen nicht, oder die Lampe blitzt oder dreht sich von allein | Falscher Modus | Stell an der Lampe und im Tab Patch denselben Modus ein |
| Ab einer bestimmten Lampe tut sich nichts mehr | Ein Kabel ist kaputt, oder die Lampe davor hat keinen Strom | Tausch das Kabel und prüfe die Lampe, bei der das Problem anfängt |
| Lampen flackern oder springen | Kein Endwiderstand, ein schlechtes Kabel oder ein schlichtes USB-Kabel an einem ausgelasteten Computer | Steck einen Endwiderstand in die letzte Lampe. Tausch Kabel. Schließ andere Programme oder nimm ein Interface mit eigenem Prozessor |
| Ein Moving Head fährt in die falsche Richtung | Er hängt anders herum | Nimm im Tab Patch **Links drehen** und **Rechts drehen** oder setz dort den Haken bei **Pan umkehren** |
| Der Assistent antwortet nicht | Kein Internet, ein falscher Schlüssel oder kein Guthaben mehr beim Dienst | Lies die Meldung im Chat. Prüfe den Schlüssel unter **Dienst wechseln …** und dein Konto auf der Website des Dienstes |
| Eine Lampe ignoriert einen Button | Sie ist von Hand gesetzt, oder ein Cue mit höherer Priorität ist an | Klick auf **Zurücksetzen** und schau dann nach der **Priorität** |

### Das USB-Interface wird nicht gefunden

- Zieh es ab und steck es wieder ein. Schließ dann das Fenster **Verbindungen** und öffne es wieder.
- Probiere eine andere USB-Buchse oder ein anderes Kabel. Manche USB-Kabel können nur laden.
- Unter Linux mit AppImage oder Flatpak richtest du den [USB-Zugriff](#usb-zugriff-für-appimage-und-flatpak) ein. Ohne ihn wird das Interface nicht gefunden oder lässt sich nicht öffnen.
- Beende andere Lichtprogramme. Nur ein Programm kann das Interface benutzen.

### Das Interface ist verbunden, aber nichts passiert

Viele Interfaces sehen für den Computer gleich aus. Lichtpult kann deshalb nur raten, welche Art du hast, und dabei falschliegen. Trenn die Verbindung, wähle eine andere Art und verbinde das Interface neu.

| Dein Interface | Das wählst du |
|---|---|
| Enttec DMX USB Pro, DMXking mit einem Ausgang | **DMX USB Pro und kompatible** |
| DMXking mit zwei Ausgängen | **DMXking mit zwei Ausgängen** |
| Enttec Open DMX USB und günstige Kabel | **Open DMX und einfache Kabel** |
| Eurolite USB-DMX512 PRO, auch der MK2 und das Kabel | **Eurolite USB-DMX512 PRO** |

> **Achtung:** Der Eurolite MK2 wird leicht für ein schlichtes Kabel gehalten. Hast du ein schwarzes Kästchen von Eurolite und die Lampen bleiben dunkel, wähle **Eurolite USB-DMX512 PRO**.

### Lampen im Netzwerk tun nichts

- Der Computer und die Netzwerkbox für das Licht müssen im selben Netzwerk sein. Prüfe die Adresse der Box unter **Verbindungen**.
- Art-Net-Boxen zählen Universen unterschiedlich. Manche fangen bei 0 an, andere bei 1. Kommt nichts an, probiere an der Box die nächste Nummer.
- Eine Firewall auf dem Computer kann das Signal blockieren.

### Sehen, was hinausgeht

**Ansicht > DMX-Monitor** zeigt die Zahl auf jedem Kanal. Zeig auf einen Kanal, um zu sehen, zu welcher Lampe er gehört. **Nur die ausgewählten Lampen** zeigt deine ausgewählten Lampen mit Namen.

Ändern sich dort die Zahlen, aber die Lampe tut nichts, liegt das Problem zwischen Computer und Lampe. Ändern sich die Zahlen nicht, liegt es in der Show.

### Sehen, was hereinkommt

Tut ein Controller oder ein anderes Programm nicht, was du erwartest, öffne **Ansicht > Protokoll**. Dort steht jede Nachricht, die hereinkommt, und was Lichtpult damit gemacht hat. Erscheint nichts, wenn du eine Taste drückst, kommt die Nachricht nicht bei Lichtpult an. Steht dort „dem ist nichts zugewiesen“, dann weise etwas zu. **Zeigen** bringt dich zur Zuweisung.

![Das Protokoll mit Nachrichten von einem Controller](pictures/de/control-log.webp)

## Tastenkürzel

Auf dem Mac drückst du in diesen Tabellen Cmd statt Strg. Nur `Strg+Tab` ist auf allen Computern gleich.

### Show und Fenster

| Tasten | Was sie tun |
|---|---|
| `Strg+Umschalt+N` | Neue Show |
| `Strg+O` | Show öffnen |
| `Strg+S` | Speichern |
| `Strg+Umschalt+S` | In einer anderen Datei speichern |
| `Strg+D` | **Design** |
| `Strg+L` | **Live** |
| `Strg+T` | **Patch** |
| `Strg+,` | **Verbindungen** |
| `Strg+Umschalt+M` | **MIDI und Tasten** |
| `Strg+Umschalt+L` | Neues Fenster mit Live-Seite |
| `Strg+I` | Assistent ein- oder ausblenden |
| `Strg+W` | Dieses Fenster schließen |
| `Strg+F` oder `F11` | Vollbild an oder aus |
| `Strg+Q` | Beenden |

### Bearbeiten

| Tasten | Was sie tun |
|---|---|
| `Strg+Z` | Rückgängig |
| `Strg+Umschalt+Z` | Wiederholen |
| `Strg+C` | Werte einer Lampe kopieren |
| `Strg+V` | Werte bei den ausgewählten Lampen einfügen |
| `Strg+E` | Seite bearbeiten an oder aus |
| `Strg+N` | Neuer Button |
| `Strg+Umschalt+D` | Duplizieren |
| `Entf` | Ausgewähltes löschen, in Patch und beim Bearbeiten einer Seite |
| Pfeiltasten | Ausgewähltes verschieben, in Patch und beim Bearbeiten einer Seite |

### Lampen auswählen und einstellen

| Tasten | Was sie tun |
|---|---|
| `Strg+A` | Alle Lampen auswählen |
| `Strg+Umschalt+A` | Alle Lampen dieses Typs auswählen |
| `Esc` | Keine auswählen |
| Buchstaben und Ziffern | Lampen nach Namen auswählen, in Design und Patch |
| Pfeiltasten | Zur nächsten Lampe in dieser Richtung, in Design |
| `Strg+Tab`, `Strg+Umschalt+Tab` | Nächste oder vorherige Lampe nach Namen |
| `Strg+P` | Als Preset speichern |
| `Strg+G` | Lampen gruppieren |
| `Strg+Umschalt+G` | Gruppe auflösen |
| `Strg+Rücktaste` | Von Hand gesetzte Werte zurücksetzen |
| `Strg+B` | Ausprobieren, ohne die Lampen |

### Spielen im Tab Live

| Tasten | Was sie tun |
|---|---|
| `Leertaste` | Nächster Cue in der Liste, oder den ausgesuchten Button drücken |
| `Umschalt+Leertaste` | Vorheriger Cue in der Liste |
| Pfeiltasten | Einen Button aussuchen |
| `+` und `-` | Den ausgesuchten Fader bewegen, mit `Alt` in kleinen Schritten |
| Ziffern | Einen Wert für einen Fader oder Regler eingeben |
| `Eingabe` | Die Regler durchgehen |
| `T` | Tempo tippen |
| `B` | Blackout an oder aus |
| `Esc` | Button oder Regler loslassen |

## Begriffe

| Begriff | Was er bedeutet |
|---|---|
| Adresse | Die Nummer des ersten Kanals, auf den eine Lampe hört |
| Art-Net, sACN | Zwei Wege, DMX über ein Netzwerk zu senden |
| Cue | Ein oder mehrere Presets mit Blendzeiten, gestartet mit einem Button oder aus einer Liste |
| Cueliste | Cues in fester Reihenfolge |
| DMX | Die Sprache zwischen Computer und Bühnenlampen |
| Dienst | Beim Assistenten: die Firma oder das Programm, dessen KI antwortet |
| Effekt | Ein Look, der sich von selbst bewegt oder verändert |
| Endwiderstand (Terminator) | Ein Stecker für das Ende der DMX-Kette |
| GDTF | Eine Datei, die ein Lampenmodell beschreibt, oft vom Hersteller |
| Gobo | Ein Muster im Strahl |
| Interface | Das Kästchen zwischen Computer und DMX-Kabel |
| Kanal | Eine der 512 Zahlen in einem Universum |
| Lauflicht | Licht, das von Lampe zu Lampe läuft |
| Master | Der Fader, der alles dimmt |
| MIDI | Die Sprache von Musik-Controllern und Keyboards |
| Modus | Wie viele Kanäle eine Lampe benutzt und wofür |
| Moving Head | Eine Lampe, die ihren Strahl in alle Richtungen drehen kann |
| MVR | Eine Datei mit einem Bühnenplan und seinen Lampen |
| Pan, Tilt | Einen Moving Head zur Seite drehen, und nach oben und unten neigen |
| PAR | Ein schlichter, runder Scheinwerfer |
| Patch | Die Liste der Lampen mit ihren Adressen |
| Preset | Ein gespeicherter Look oder ein Teil davon |
| Timecode | Die genaue Zeit in einem Song oder Film, gesendet an andere Programme |
| Traverse | Das Metallgerüst, an dem die Lampen hängen |
| Universum | Ein Satz von 512 Kanälen |
