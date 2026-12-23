# Lightkey project format

Notes from reading files saved by Lightkey 6.0.2 and its public user guide. The
application itself was not decompiled or modified.

A `.lightkeyproj` is a binary property list in `NSKeyedArchiver` layout: a flat
`$objects` table with entries that reference each other by index.

## Confirmed by the files

- Addresses and channel offsets start at 0.
- DMX range bounds are pairs of signed bytes, so `-1` is 255.
- Packed colours are `0xRRRRGGGGBBBB`.
- Pan, tilt and home angles are radians.
- Preset values live in `fpStore`, a second property list inside the archive.
  `fixtureContainer` holds fixture values, `segmentContainers` one entry per beam group.
- Whole-fixture values can appear in the first segment with the others empty.
- Buttons in a frame are listed twice: in the frame and on the page.
- Fixture profiles are embedded, so projects open without a fixture library.
- For flexible profiles (LED strips) the channel layout repeats per pixel.

## Measured from Lightkey's output

Lightkey 6.0.2 sent Art-Net to this machine while cues and property overrides were
triggered over its documented OSC interface. Measured on one moving head and two
blinders. 13 cues of the demo project were compared.

- Universe 1 goes out as Art-Net port address 1 (not 0).
- A 16-bit value is `value * 65535`, truncated. Without a fine channel the high byte is sent.
- Selectable ranges (wheels, open, closed) use the middle of the range, truncated.
- `LXLampCapability` has one range for on and one for off; a sample has 0 to 127 on, 128 to 255 off.
- A capability with a `customName` (class `LXCustomCapability`) is a setting of the light's own.
  Each of its ranges has a `name`; `continuous` makes it a slider. We take `default` for the range
  it rests in (only ever seen as false).
- Presets store such a value as `custom--<profile>--<mode>--<channel>`: the number of the range
  and, from 0 to 1, how much of it. The mode counts from 0; the channel is its place in the light.
- Pan and tilt: `0.5 + angle / range`. Unset, pan is 0° and tilt is 90°. After a cue
  ends, the head stays where it was.
- Idle defaults: dimmer 0, shutter closed, colour and gobo open, focus 50 %, iris open,
  zoom at the top of its range.
- Shutter modes: 0 closed, 1 open, 2 strobe, 3 pulse opening, 4 pulse closing,
  5 pulse alternating, 6 burst, 9 synchronized strobe, 10 random strobe, 19 random synchronized,
  20 lightning, 23 to 26 random pulses in the order of 3 to 6. Other numbers up to 30 have no button.
- Frost modes: 0 linear, 1 pulse increasing, 2 pulse decreasing, 10 off, 11 on; others up to 9 have
  no button. We take the numbers of `frostState` in presets to be the same; no project at hand has one.
- Scales when the profile gives none: strobe 0-20 Hz, pulse 1-10 Hz, gobo and prism
  rotation 0-2 rev/s, endless pan 0-1 rev/s, gobo and prism angle 0-360°. Random strobe,
  lightning and random pulses take 0-1. Frost pulses are taken as 1-10 Hz too, which is a guess.
- Not measured yet: gobo shake and turning wheels. A gobo channel lists each gobo again with
  `shaking` true; `mode` 3 turns the whole wheel. Without a speed in the profile we take
  0-10 shakes and 0-1 turns per second. How a preset stores `goboShakeMode` is a guess.
- A preset lists a property in `definedFeatures` but leaves the value out when it is zero,
  closed, open or centred.
- Presets of one cue that set the same dimmer are averaged. An open shutter in one of them
  beat a closed one in another (seen in one cue, so the rule may be a different one).
- Only the dimmer fades in from nothing; position, colour and the rest apply at once.
- `smoothesFixtureMovements` is a curve through all steps. With
  `usesConstantFixtureMovementVelocity` it is timed like a smooth movement path (below).
- With `clusterRequiresSelection` the active button of a group cannot be switched off.

## Effects

Stored in `fpStore` under `effects`; parameters are another nested archive.

- `effectClass` 3000 is a curve: `wrappedCurve0` (pan or the level) and `wrappedCurve1`
  (tilt), control points 0-1 over the whole range, segments `curved` or `straight`.
- 2000 is a movement path. `movementPathIdentifier` names a built-in path or one of the
  project's `movementPaths`, whose `interpolationMethod` is 0 line, 1 smooth, 2 points.
- Smooth paths are cubic splines with non-uniform Catmull-Rom tangents. Each segment lasts
  in proportion to the square root of the distance *before* it, and the first segment
  assumes its predecessor was as long as itself. Matches recordings to about 0.1°.
- A timed effect starts with its cue. With `beatControlled` it follows the beat grid, one
  round per beat unless `beatMultiplier` (24ths) says otherwise.
- `shift0`, `shift1` and `phasing` delay each fixture by that share of a round per place.
- `pixelOrder.type`: 65536 left to right, 65537 the reverse, 65538 bottom to top, 65539 top
  to bottom. 0x20400 by name, 0x30400 by address; with 0x800 instead of 0x400 they run
  backwards, pixels included. Names sort by number (L8 before L10). 524288 lists the places
  in `orderedPixelRefs`, 524289 draws a new order at each start.
- With `pixelOrderGranularity` 1 every group of beams that can change by itself is a pixel,
  else the whole fixture is. Pixels in the same place share a number.
- `options` 256 runs from the centre, 512 to the centre, both sides sharing numbers. With 3
  added (seen in movement effects) places count from the middle (0.5, 1.5, …) and
  `mirrorPan` flips the left side. `blockSize` groups neighbours, `repeatInterval` starts
  the numbers over.
- `extent` names the fixtures: `all`, or `specific` ranges of beam groups.
- An effect replaces the preset's own value for that property. Several on one property add
  up; colours use the "screen" blend (manual, not measured).
- 3000 on `Color`: three curves in the `colorModel` (0 is HSB), each with its own shift.
  Without a stored duration a round takes 10 s.
- 6000 is a standing gradient; `stops` maps places in the order to values, linear in RGB.

### Patterns (`effectClass` 1000)

`values` are the samples; in all but the chase the first one is the background and the rest
take turns. `duration` is one round (8 s if missing), `phase` a share of it. `i` is the
pixel's place, `n` the number of places. Recorded on a strip of 8 pixels and reproduced
frame by frame, except where noted.

| `pattern` | Rule |
| --- | --- |
| 1000 chase (or missing) | A round shows all samples. Pixel `i` lags by `chaseShift`/`chaseStepsPerValue` of a sample, and starts `chaseDelay` later. A new sample blends in over `chaseSmoothness` of its time along a cosine. |
| 1050 scanner | A round is there and back, in whole pixels, `n - length` steps each way; the colour changes at every turn. |
| 1070 yo-yo | Lit pixels are `round(n * x^(1 + 4 * steepness))`, rising until `yoYoCenter`, then falling. |
| 1100 fill | A round is `n(n+1)/2` equal steps: drops run to the far end and pile up. |
| 3000 rain | A round moves the streaks by length + distance, entering at place 0. `rainSmoothness` is the share of the streak that fades, along a quarter cosine. |
| 3005 meteor | As rain; the trail loses a fixed share at random moments (0.64, 0.8 and 0.9 are kept at `meteorTrail` 0.2, 0.5 and 0.9). |
| 5000 snakes | 25.9 pixels/s at `snakesSpeed` 0.25, 39.9 at 0.5. |
| 4000 fire, 4500 jellyfish | Random; ours only look alike. |

- The fringe of scanner and snakes: brightness is sin(90° * (r - d) / (r * smoothness)),
  `d` pixels from the middle, with r = floor(length / 2) + 1.
- On the beat, one beat (times `beatMultiplier`/24) moves the chase by one pixel, whatever
  its shift, turns the scanner, launches a streak or runs one yo-yo. Colours count beats of the grid,
  not from the start of the cue. Rain stays dark until the first beat.

Built-in paths are only named in a project. Copies made in Lightkey hold their points, so we
know all 14: 010, 011, 020, 022, 040, 042, 044, 060, 065, 070, 080, 085, 086 and 300 (see
`built_in_paths`). The first is the default; an effect that uses it has no
`movementPathIdentifier`. That it is called 010 is our guess.

## MIDI bindings

`MIDIBindingsCategory.configurations` holds sets of bindings, each with a `trigger` and an
`action`. Live Triggers, the clips for Ableton Live, are a set of their own on channel 16.

- `commandType` is the status byte; `channel` counts from 0. `endpointName` is empty for any
  input. For control changes only `controllerValue` triggers.
- Live Triggers use control 1 with value 1 to 5 for start/stop, pause, next, previous and all
  cues off, program changes for pages, and notes for cues.
- Pages reuse the same notes, so a note only reaches the page on show.
- `activationBehavior` 0 toggles, 1 (buttons) is on while the note is held, 2 (cuelists) switches
  on only, 3 off only.
- `triggerType` 0 is a button, 1 a fader or knob, 2 a wheel. `shift` means the Shift button is
  held; `onOff` a button that sends on and off in turn. Faders have `inverted` and `fourteenBit`
  (two controls, 32 apart) and ignore `controllerValue`. `wheelSensitivity` is the share of the
  whole range per step, 0.01 if left alone.
- `feedbackType` 0 is the usual feedback, 1 none, 2 note on and off, 3 note on for both states,
  4 a control change, 5 a program change, 6 a system message. The numbers are in
  `activeFeedbackNote`, `…Velocity`, `…ControllerNumber`, `…ControllerValue`, `…ProgramNumber` and
  `…SysExData`, and the same with `inactive` in front. They use the channel of the button.
- `currentConfiguration` is the set in use. `SelectConfiguration` names another one with
  `categoryID` (`LXMIDIBindingsCategory`) and `configurationUUID`, or a placeholder for the next or
  previous one.
- `ChangeFixtureProperty` moves a slider of the lights, such as `hue`, `saturation` or `brightness`.
  On a button it has an `option`: a number from 0 (Lightkey shows `color0` with 2 as "colour 3"), or
  `nextGobo` and `previousGobo`. Without `fixtureUUIDs` it means the selected lights. That the
  number counts the slots of the wheel as we do is an assumption; numbers for prisms and shutters
  are reported on import.
- `action.params.type` names the action. "All", "next" and "previous" are placeholders instead of
  a UUID, such as `LXAllCuesPlaceholderObject` or `LXNextLivePagePlaceholderObject`.
  `PreviousNextCue` has `direction` 1 for next. `Reset…Modifier` has `resetMode` 1 for the start
  value and leaves it out for the neutral one. `groupUUID` is a frame.
- `keyBindingsCategory` has the same shape. Its triggers have a `shortcut` with
  `charactersIgnoringModifiers`, the Mac's `keyCode` and `modifierFlags` (bit 17 Shift, 18 Ctrl,
  19 Alt, 20 Cmd).

This was seen in a project made for it, with one binding of each kind.

`DMXBindingsCategory` has the same shape as well, with a choice of configuration of its own. Its
triggers have a `universeIndex`, a `channel` that counts from 0, and `$0`, two bytes with a sign
(-1 is 255): the range of a fader, or twice the value that counts for a button. `triggerType` 1 is
a fader and can be `inverted`. A universe with `direction` 0 is an input.

## Cuelists

- `loops` starts the list again after its last cue; `ticked` false skips a cue.
- `holdDuration` -1 means the cue stays. Sequences with a fixed number of rounds end the cue
  too, whichever comes first.

## Known differences

- Fire, jellyfish, noise and the crumbling of meteor trails are random, so they look alike
  but never match pixel by pixel. Their speed and size were matched by eye or not at all.
- Defaults of snakes, fire and jellyfish that a file leaves out are guesses.
- The sparkle pattern is reported on import; no file at hand uses it.
- Beams of round lamps: the first beam of each ring is taken to be at the top, clockwise.

Follow the manual but were not measured: pan and tilt offsets, `mirrorTilt`, colour curves in
RGB or CMY, `scannerOvershoot` (the name is a guess).

The free edition only sends whole fixtures that fit into the first 24 channels.

## Fade curves

A cue's `fadeInConfigurationData` and `fadeOutConfigurationData` are nested plists: `items`, each with
`criteria` (`features`, `fixtureIDs`; both empty means everything) and a `curve` of `controlPoints` and
`segmentTypes`, as in curve effects. Fade-in curves go from 0 to 1, fade-out curves from 1 to 0. How
Lightkey bends the first and last curved segment was not measured; we let them go on in their direction.

Sequences, their steps and the cues of a cuelist have a single `fadeConfigurationData` in the same form.
That a cuelist's cue follows it from cue to cue is inferred: Lightkey keeps it when saving, but its
effect was not measured.

The names of the features are those of the presets: `Intensity`, `Color`, `PanTilt`, `Shutter`, `Focus`,
`Zoom`, `Iris`, `Frost`, `Speed` (of movements), and with a wheel number from 0 `ColorWheel0`,
`GoboWheel0` and `PrismWheel0`. One unknown name and Lightkey drops all curves of the item's owner.

These names, and those of the next three sections, were found by writing them into a copy of a project
and looking at what Lightkey 6 shows and saves again.

## Effect templates

The top-level `effectTemplates` lists `LXEffectTemplate`s: `name`, `feature`, `effectClass`, `parameters`,
`pixelOrder` (or null) and `pixelOrderGranularity`. They are like the effects in presets, except that
`effectClass` is the name of a class (`LXCurveEffect` for 3000), `parameters` is a plain dictionary, and the
`LXPixelOrder` calls its `repeatInterval` `repeat`. The class names of the other kinds of effect have not
been seen; the import goes by words in them and reports what it cannot place.

## Lights out of use

A stage item has `disabled` when its light is out of use, and `virtualBeamsHidden` when its beam is not
drawn. Lights in the Fixture Storage are the items of the top-level `fixtureStorageStage` (read from its
structure; no file at hand has a light in there). They are imported as out of use.

## Gobos and prisms that turn

`goboRotationMode0` and `prismRotationMode0` in presets: 0 stands still, 1 turns clockwise, 2 the other
way, 3 swings to and fro, 10 holds the angle in `goboAngle0` or `prismAngle0`, in degrees; the range of a
light's channel is one full turn. In profiles, the ranges of `LXGoboRotationCapability` (`mode` 5) and
`LXPrismRotationCapability` (`mode` 1) have a `direction`: 0 clockwise, 1 the other way, 2 to and fro.
`LXGoboShakeCapability` shakes whatever gobo is in.

## Drawings on the stage

`LXStage.items` also holds the drawings, from back to front, each with `center`, `unrotatedSize` and
`angleCCW` (read as degrees, always 0 so far).

- `SplineCanvasItem`: `splineKnots` are the points of a line.
- `ArcCanvasItem`: `startAngle` and `endAngle` in degrees, counter-clockwise from the right. The size
  holds only the quarters of the ellipse the arc touches, so an arch is as high as half of it.
- `strokeColor` and `fillColor` are `NSColor`s: `NSWhite` or `NSRGB` hold the numbers as text. They have
  an opacity each (`strokeOpacity`, `fillOpacity`), and `opacity` is for the whole.
- `strokeType` 1 is a truss, 0 a plain line; `strokeWidth` is its width.
- `LXTextCanvasItem`: the words are in `contents.NSString`.
- `ImageCanvasItem`: `imageData` is a PNG or a JPEG 2000 file. The import turns the latter into
  PNG (`picture.rs`). Some have colours that are multiplied with their opacity already: type 2 in
  the `cdef` list of the file. They are divided by it again, or soft edges would be too dark.
- Rectangles and ovals have not been seen in a file yet; the import goes by the class name.

## Inferred, still to be checked against real output

- `beatMultiplier` counts 24ths of a beat.
- What `panInverted` does.
- `direction` 0 on a universe means input.
- Segments are ordered by their first beam.
- White emitters follow the smallest of R, G and B.
- Unit of a stage item's `angle` (always 0 so far).

## Not decoded yet

Commands such as resets: none has been seen in a file, so the import looks for a few likely names.
What a colour filter channel (`LXColorFilterCapability`, only seen with `mode` 0 over its whole range)
means; the import makes it a slider that rests at 0.

## Modifiers

Cues, frames and cuelists have `metaModifiers`, a dictionary from key to value. Seen so far:
`speed`, `beatMultiplier` (24ths, so 24 is neutral), `fadeTime`, `intensity`, `hue`. The other
names are assumed to be those of the OSC addresses. `metaModifierDefaults` was always empty, so
units of start values other than these are a guess. `activeSpeedModifiers` lists what the speed
acts on, for example `sequenceSpeed` and `effectSpeed`.

Presets store `colorTemperature` in Kelvin, `greenSaturation` and `xfadeToColor` (1 is the full
colour). No project at hand has a light with such a channel; `LXColorTemperatureCapability` and
the like are assumed names.

## Groups and favourite colours

`LXStage.groups` lists `LXCanvasItemGroup`s, whose `members` are the stage items. They have no
names; the import makes them from the names of the lights.

The top-level `colorFavorites` lists dictionaries with `componentColor` (packed like other
colours), `warmWhite`, `coolWhite`, `amber`, `lime`, `ultraviolet`, `colorTemperature` (0 when
unused), `greenSaturation` and `xfadeToColor`.

## Cues at the start

`activateAtStartup`, `activateAtShutdown` and `requiresUnlockedApp` on `LXCue` are flags. In a
cuelist, an entry of `childNodes` without a `cue` is taken for a group with a `name`; no project at
hand has one.
