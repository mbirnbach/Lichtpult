# What is missing compared with Lightkey

Checked chapter by chapter against the Lightkey 6 user guide in December 2026. What is not
listed here is in Lichtwerk, or was judged to belong to macOS alone. Order: most useful at a
real show first.

## At a show

- [x] Fading by hand from one cue of a list to the next (`xfade`)
- [x] Keyboard shortcuts for cues, also while held
- [x] Coming back after a restart: which cues, sliders and master were on; cues that go on at
  the start
- [x] Groups of cues in a list, also inside each other
- [x] Cues that are lit for half a second when the show closes
- [x] Operating buttons, faders and the list of the Live page with the keyboard
- [x] Moving the sliders of cues and typing exact values with the keyboard
- [x] Locking with a password, also down to the Live page only; buttons that need unlocking
- [x] Unlocking with Touch ID or Apple Watch (Touch ID tried on a real Mac, the watch not yet)
- [x] Full screen
- [x] Live pages and the preview in windows of their own, several pages playing at once; the
  windows come back with the show
- [x] Several Live pages side by side in one window, up to four
- [x] Importing Lightkey's own keyboard shortcuts

## Making looks

- [x] Fanning: spreading a value over the selected lights or their LEDs (the result is kept, not
  the spread itself, so opening it again starts from the outer lights)
- [x] Copying values from one light to others, also to other types
- [x] Copying effects from one light to others (as a new preset, since our effects live in presets)
- [x] Favourite colours, imported too
- [x] Setting single LEDs, rings or halves of a light by hand, picked on screen or by number
- [x] Groups of lights, imported too; selecting all of one type, in one area or with arrow keys
- [x] Selecting lights by typing their name, or one after the other in the order of names
- [x] Default values per light: set, take over, go back to the original
- [x] Movement speed, and every way a shutter can flash
- [x] Frost pulses, and how fast shutter pulses and random strobe go; all 13 ways to flash or pulse are imported
- [x] Gobos and prisms that swing to and fro, on every light that turns them both ways
- [x] All 14 built-in movement paths (and 14 of our own)
- [x] Fade curves of sequences and steps, and for single lights or properties
- [x] Importing the fade curves of sequences, and gobos and prisms that swing or hold an angle
- [x] Effect templates; searching the palette, finding the cues that use a preset and presets in no cue
- [x] Taking presets from another show, with other lights
- [x] Importing effect templates (seen in a file for curve effects only)

## Lights

- [x] Effect programs and other settings of a light's own, from the library, GDTF files or by hand
- [x] Lamps on and off, by hand, at the start and when quitting; resets and other commands
- [x] Importing Lightkey's own custom properties, also from presets (checked with two lasers of its
  library; resets and other commands have not been seen in a file)
- [x] Taking lights out of use without deleting them; printing the patch
- [x] Importing which lights are out of use
- [x] Gobo and colour wheels, prisms and several heads in hand-made types; changing and copying types
- [x] Philips Hue: linking bridges, adding lights, replacing one by another, whole rooms at once, and
  entertainment areas for fast changes, which Lightkey does not have (only tried with a simulated bridge)
- [x] Moving Hue lights to another room of the bridge (only tried with a simulated bridge)

## Connections

- [x] Open DMX USB, Eurolite PRO MK2, DMXking with two outputs, ESP Net, OLA (written from public
  sources, not yet tried with real devices)
- [ ] The original Eurolite USB-DMX512-PRO where it does not show up as a serial port; Stage-Profi
- [x] DMX input over Art-Net, sACN, ESP Net and USB, as buttons and faders of a lighting desk; its
  assignments are imported (not yet tried with a real desk)
- [x] Announcing OS2L on Windows and Linux too (own mDNS; tested on this computer only, not with VirtualDJ)
- [x] MIDI: shift button, new Live Triggers, imported bindings for faders, wheels and sliders
- [x] MIDI: several sets of controls to switch between, faders and buttons for hue, colour wheels and gobos, feedback with chosen notes and colours, leaving a cue out of the clips
- [x] MIDI: saving a set of controls as a file for other shows
- [x] Control log: all MIDI, OSC, OS2L and DMX input with what came of it and a button that shows
  the assignment, also for what Lichtwerk sends back to controllers
- [x] DMX monitor: a universe that goes out or comes in, or the selected lights by name
- [x] OSC over TCP, `skip`, lamps, commands and custom properties
- [x] OSC: `pause`, `resume` and `togglePaused` for lists on hidden pages

## Beyond Lightkey

In Lichtwerk only: Linux and Windows as targets (not yet tested there), AI assistants that know
where each light is, GDTF and MVR files (read, written and updated), the Open Fixture Library, MIDI clock and sliders for
modifiers in one row. RDM would belong here too: Lightkey's guide does not mention it.
