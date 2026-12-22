<h1>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
  <img src="assets/logo-light.svg" alt="Lichtwerk" height="72">
</picture>
</h1>

Open lighting control for Linux, macOS and Windows. Easy enough for a rehearsal
room, controllable by hand, by other software and by AI.

**Status: early.** It opens Lightkey projects or starts from your own lights, and lets you
build presets and cues. It has not been tested on real lights.

## The app

```
cargo run --release -p lichtwerk-app
```

On macOS, `packaging/macos.sh` builds `target/Lichtwerk.app`.

**First start:** Lichtwerk offers to download ready-made lights, more than 650 models from many
makers (about 3 MB, from the free [Open Fixture Library](https://open-fixture-library.org)). You
can also do this later with Lights > Get more lights, which updates them too.

**With your own lights:** choose "Add lights". In the Patch tab, type the maker or model and pick
the mode your light is set to; it gets the next free DMX address. The map shows all 512 channels
and who has them. Drag the lights in the preview to where they hang. If your light is missing,
"Describe your own" builds it from the channel list in its manual: also what each value of a colour
or gobo wheel does, and lights with several heads. An AI assistant can enter it for you from the
manual. Right-click a type to change it later or to copy it. "Import light types" takes
GDTF files, which many makers offer on their websites, Open Fixture Library files, Lightkey projects
and other shows. They stay in your library for every show.

**Your stage:** in the Patch tab, "Add to the stage" draws trusses, risers, drums, people, the
audience, text labels or your own picture behind the lights. Drag things where they belong and pull
the white dots to resize and turn them; a right-click on the plan adds something right there. AI
assistants see the same stage: which truss a light hangs on, and what is next to it.

**With a stage plan:** programs like Vectorworks, Capture, grandMA3 or Depence export MVR files. Open one
or drop it on the window, and the lights hang where they were planned, with their types, addresses
and heights, along with trusses, screens and stage parts. It opens as a new show.
When the plan changes later, "File > Update from a newer stage plan" lists what is different: new
lights, other addresses, types, places and names. Tick what you want; your presets and cues stay.
"Write a stage plan for other programs" makes an MVR file of your show, with its light types.

**With a Lightkey project:** open a `.lightkeyproj` file or drop it on the window.

Click cues in the Live view, or select lights in the preview to set them by hand. "Save as preset" keeps what you set;
right-click a preset to update it.

Moving heads with gobos show them as small pictures in the Design tab. Click one to put it in the
beam, then let it turn or set its angle; prisms work the same way. The pictures are our own
sketches, made from the names of the gobos, so the real pattern can look different.

Drag a preset from the palette onto the page to make a button, or onto a button to add it
to that cue. "Edit page" lets you move, resize and frame buttons and change a cue's name,
contents and fades. Buttons that touch replace each other. Everything can be undone.

**Several lights at once:** "Spread" goes from one value at the first light to another at the last,
for colour gradients or a fan of beams. Copy and paste give one light's look to others, even of
another type. Lights you often use together can be a group: one click selects all of it, a double
click a single light. "+" below the colours keeps one as a favourite.

**Single LEDs and defaults:** "Single LEDs" shows the selected strips, panels or multi-part lights
up close, so you can click or drag over LEDs and set only those. Click the title of a card, such as
"Dimmer", to make what you set the default: what the light does when nothing else tells it anything.

**Finding things quickly:** in Design and Patch, type the start of a light's name to select it: `mh`
takes all moving heads, `mh2` just that one, `p1` both PL1 and PR1. The field above the palette finds
presets; "Unused" shows those in no cue. Right-click a preset for "Where it is used".

**Effects again and again:** copy and paste also take the effects of a light along, as a new preset of
its own. "Save as template" keeps an effect with all its settings for other lights.

**Presets from another show:** File, "Take presets from another show" opens a Lichtwerk or Lightkey
file, even one with quite different lights. Tick what you want and check which of your lights takes
whose part. Colours, movements, effects and sequences come along, as far as your lights can do them.

**A light is broken or missing:** right-click it and choose "Take out of use". It stays dark but keeps
its place and its presets. File, "Print the list of lights" makes a PDF with every address, to take
along while you hang and set the lights.

**Playing from the keyboard:** in the Live view, Space goes to the next cue of the list and
Shift+Space back. Arrow keys pick a button instead, Space presses it, plus and minus move a fader,
and Esc lets go of it. On a fader, type a value: `5` is 50 %, `55` is 55 %, `05` is 5 %. Return goes
through the sliders of the button you picked, up and down move one, and you can type its value too.
Cmd+F (Ctrl+F) or F11 fills the screen.

**With a second screen:** View > "New window with a Live page" (Cmd+Shift+L) opens another page, and
"Preview in a window of its own" shows the stage there. Every open window plays its page, so the
cues of all of them give light together. Pages in no window rest until you show them again. The
windows open again in the same place with the show.

**Locking:** "Lock" at the top keeps a show safe from slips and other people's hands, with or without
a password. Cues still play. It can also hide everything but the Live view. If you forget the
password, delete `lock.json` beside the settings of Lichtwerk: the lock is no protection against
someone who can use your account.

**Effects:** "New effect" in the palette lists waves, rainbows, chases, fire, circles and more. Pick
one and it runs at once on the selected lights, or on all of them. Then set its speed (in seconds
or on the beat), the order of the lights, colours and size.

**Drawing:** "My own curve" and "My own path" are for drawing by hand, and most other brightness
and movement effects can be redrawn too. Drag a point to move it, drag the line to add one, and
double-click a point to remove it. "Ready-made" has shapes to start from.

**Fades:** the small curve next to a fade time sets how it fades: evenly, slowly at first, in
steps, flickering or as you draw it. Cues, cuelists and sequences have it.

**Sequences:** "New sequence" plays presets one after the other. Drag presets into its list of
steps, or set lights by hand and choose "Add what is set by hand". Right-click any preset to edit,
duplicate or delete it, imported ones too.

A cue in a cuelist can move on by itself after a hold time, or once its sequences have
finished. Tick "Move on by itself" in the cue's settings.

Shows are saved as Lichtwerk files (`.json`), and the
Lightkey project is never changed. Nothing is sent to your lights until
you add an output under Connections.

## MIDI

Right-click a cue, preset, page, the master or a button like Blackout, choose "Assign MIDI
control" and press a button or move a fader on your controller. Lit buttons and motor
faders follow the show. File > MIDI lists all assignments, and can take the tempo from
MIDI clock. "Add" there has jobs without a button in the window: next page, next cue in a frame,
half or double tempo, choosing lights and more. "Faders for the selected lights" has hue,
saturation, zoom and all else they can do; "Buttons for the selected lights" takes the next gobo or
a certain colour of a colour wheel.

**Coloured buttons:** under "Options" next to an assignment, tick "Own colours for this button" and
choose what the controller gets while it is on and while it is off. Launchpad, APC and others have a
colour for each velocity; their manual has the list.

**Control sets:** with "Control sets" in the same window, the same buttons and faders can do
something else for another song or another person. Choose the set in the list, or give a button the
job "Next control set". A Shift button and buttons that change the set work in all of them, and so
does everything with "In every control set" ticked under "Options".

"Control sets > Save as a file…" keeps the set in use for another show. There, cues, presets and lights
are found by their names; what the other show does not have is left out.

**When something does not react:** View > Control log shows each message from MIDI, OSC, VirtualDJ and a
lighting desk, and what it did or why nothing happened. "Show" goes to its assignment. View > DMX monitor shows what goes out to the
lights, channel by channel; point at a channel to see which light it belongs to.

**A Shift button:** choose Add > "Shift button" and press the one on your controller. Hold it while
you assign a control, and that control gets a second job. "Options" next to each assignment is for
faders that are upside down or send fine steps (14 bit), endless knobs, and buttons that send
on and off in turn.

**Ableton Link:** tick "Follow Ableton Link" under Connections, and effects and sequences on the
beat follow Ableton Live and other programs with Link in the same network. In Live, click Link at
the top left. Start the music first: in Link, whoever joins takes over the tempo already there.
Lichtwerk never changes the tempo while another program takes part. Tick "Start and stop the
cuelist with the music" as well, and "Start Stop Sync" in Live's Link settings, and the cuelist of
the page on show starts and stops with the song.

**VirtualDJ:** tick "Let VirtualDJ set the beat and switch cues" under Connections. In VirtualDJ's
settings, search for `os2l` and choose Yes. Give a pad the action `os2l_button 'name of the cue'`,
or `os2l_button 'name of the page' 'name of the cue'`. Pads light up while their cue is on.

**Sending MIDI:** right-click a cue, preset or page and choose "Send MIDI with this". Notes,
controls, program changes and system messages go to a MIDI device, or to other programs through the
port "Lichtwerk Output".

**Ableton Live:** Lichtwerk appears as the MIDI port "Lichtwerk Input" (macOS and Linux;
on Windows you need a virtual MIDI cable). Click "Make clips" in File > MIDI, and Live's User
Library gets a clip for every cue, page and cuelist action. Drag them into your set and send their
track to that port, channel 16. A button's cue stays on as long as its clip plays. Right-click
a cue and choose "Make no clip for Ableton" to leave it out. After adding
cues, click "Update clips"; clips already in your set stay right. Live Triggers in a Lightkey
project are imported, so an existing set should work the same way.

## Programs and lamps

Many lights have programs of their own. Select such a light in Design, and "Programs and settings"
lists them. They go into presets like a colour does. The preview cannot show them, because only the
light knows what they look like.

"Commands" beside it is for a reset and the like: choose one, then click Send. Lamps that have to be
lit, such as in older moving heads, go on when you connect the lights. Lights > Lamps off switches
them off, and under Connections you can have that done whenever you quit.

## Remote control

Other programs on the same computer can control the open show:

- **OSC** on port 21600, with the addresses from the Lightkey user guide, for example
  `/live/Main_Page/cue/Red_Backlight/activate`.
- **AI assistants** over MCP. They see where each light hangs, what it can do and what
  it does right now, and can preview a cue before using it. They can also patch lights and build effects, sequences and cues; undo takes that
  back like your own edits. For Claude Code:
  `claude mcp add --transport http lichtwerk http://127.0.0.1:21680/mcp`

## Command line

Building needs Rust, CMake, a C++ compiler and libclang, the last three for Ableton Link.

```
cargo build
target/debug/lichtwerk get-lights                      # download the light library
target/debug/lichtwerk add-lights maker.gdtf             # add light types from files
target/debug/lichtwerk inspect show.lightkeyproj        # patch, positions, cues, warnings
target/debug/lichtwerk convert show.lightkeyproj show.json
target/debug/lichtwerk convert show.json show.mvr       # stage plan for other programs
target/debug/lichtwerk update show.json plan.mvr new.json   # take over a newer stage plan
target/debug/lichtwerk lights show.json lights.pdf       # list of lights to print
target/debug/lichtwerk ports                            # find a USB interface
target/debug/lichtwerk play show.lightkeyproj --cue "001 Intro"                  # print DMX
target/debug/lichtwerk play show.lightkeyproj --cue "001 Intro" --artnet 10.0.0.5
target/debug/lichtwerk serve show.lightkeyproj --artnet 10.0.0.5     # no window, OSC and AI
```

`play` and `serve` send nothing unless you name an output, and black out when they finish.

| Works | Not yet |
|---|---|
| Lightkey import: patch, fixture data, positions, presets, sequences, cues, cuelists, fade curves, effect templates, lights out of use | Custom properties are untested (no sample file yet) |
| Priorities, crossfades, sequences on time or beat, master, freeze, trying changes out without the lights | |
| Sliders for speed, brightness, hue, position and more of a running cue, frame or cuelist | |
| Colour temperature, green, warm and cool white, amber, lime and UV | |
| Movement, colour, dimmer and pattern effects down to single LEDs, gobo and prism rotation, swinging and shaking gobos, spinning colour and gobo wheels, endless pan/tilt, split wheel colours | The other 11 of Lightkey's built-in movement paths |
| Light groups, spreading values over lights, copying between lights, favourite colours, single LEDs by hand, default values, effects copied and kept as templates, presets taken from another show, lights out of use, a printed list of lights | |
| Art-Net, sACN, ESP Net, OLA, Enttec DMX USB Pro and compatibles, Open DMX USB and simple cables, Eurolite USB-DMX512 PRO (USB, ESP Net and OLA not yet tried with real devices); DMX input from a lighting desk (Art-Net, sACN, ESP Net, USB); Philips Hue (only tried with a simulated bridge so far) | RDM |
| Desktop app: preview, live pages, palette, manual control, saving presets and shows, drawing effect curves, movement paths and fades, editing effects, sequences, cues, cuelists and pages, undo | |
| Stage plan: trusses, risers, instruments, people, labels, pictures, imported from Lightkey and MVR files too | JPEG 2000 pictures and the original colours of Lightkey drawings |
| Patching: light types from GDTF files and the Open Fixture Library, generic ones and your own with wheels, gobos and several heads, addresses, places on the stage, changing the type of lights in a finished show, taking over newer MVR files, writing MVR files | Effect channels of imported types |
| Cuelists by hand, by hold time or with a crossfade slider, pause, repeat, groups of cues | |
| Keys of the computer for cues, presets, pages and more, also from Lightkey projects | |
| Going on where a show was left after a restart, cues for the start and the end of a show | |
| Locking with a password, full screen, playing from the keyboard, Live pages and preview in windows of their own, up to four Live pages side by side | |
| MIDI controllers with feedback and a Shift button, several sets of controls, also as files for other shows, sending MIDI, MIDI clock, Ableton Link, VirtualDJ (OS2L), clips for Ableton Live, Lightkey's Live Triggers | MIDI time code |
| DMX monitor and a log of everything controllers and other programs send, with what it did | |
| OSC for cues, sliders, presets, single lights, output and beat, over UDP and TCP; AI over MCP | |

The full list of what Lightkey does and Lichtwerk does not is in
[docs/lightkey-parity.md](docs/lightkey-parity.md).

Tests: `cargo test`. To include your own projects:
`LIGHTKEY_PROJECTS=/path/to/folder cargo test`.

See [docs/architecture.md](docs/architecture.md) and [docs/lightkey-format.md](docs/lightkey-format.md).

Lichtwerk is not affiliated with Lightkey or Monospace GmbH.

## License

Lichtwerk is free software under the GNU General Public License, version 3 or later
([LICENSE](LICENSE)). You may use, change and pass it on; if you pass on a changed version, its
source has to be available under the same terms. It comes without any warranty.

Ableton Link is a library by Ableton AG under the GPL, version 2 or later.

The wordmark is set in [Manrope](https://github.com/googlefonts/manrope) Bold, under the SIL Open
Font License ([assets/Manrope-OFL.txt](assets/Manrope-OFL.txt)).
