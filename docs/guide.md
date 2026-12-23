# User guide

How to do things in Lichtpult. New here? Read [Start](#start) and try the rest when you need it.

- [Start](#start)
- [Build looks](#build-looks)
- [Play the show](#play-the-show)
- [MIDI, Ableton Live and VirtualDJ](#midi-ableton-live-and-virtualdj)
- [Programs and lamps](#programs-and-lamps)
- [OSC and AI assistants](#osc-and-ai-assistants)
- [Command line](#command-line)

## Start

### First start

Lichtpult offers to download ready-made lights, more than 650 models from many
makers (about 3 MB, from the free [Open Fixture Library](https://open-fixture-library.org)). You
can also do this later with Lights > Get more lights, which updates them too.

### With your own lights

Choose "Add lights". In the Patch tab, type the maker or model and pick
the mode your light is set to; it gets the next free DMX address. The map shows all 512 channels
and who has them. Drag the lights in the preview to where they hang. If your light is missing,
"Describe your own" builds it from the channel list in its manual: also what each value of a colour
or gobo wheel does, and lights with several heads. An AI assistant can enter it for you from the
manual. Right-click a type to change it later or to copy it. "Import light types" takes
GDTF files, which many makers offer on their websites, Open Fixture Library files, Lightkey projects
and other shows. They stay in your library for every show.

### Your stage

In the Patch tab, "Add to the stage" draws trusses, risers, drums, people, the
audience, text labels or your own picture behind the lights. Drag things where they belong and pull
the white dots to resize and turn them; a right-click on the plan adds something right there. AI
assistants see the same stage: which truss a light hangs on, and what is next to it.

### With a stage plan

Programs like Vectorworks, Capture, grandMA3 or Depence export MVR files. Open one
or drop it on the window, and the lights hang where they were planned, with their types, addresses
and heights, along with trusses, screens and stage parts. It opens as a new show.
When the plan changes later, "File > Update from a newer stage plan" lists what is different: new
lights, other addresses, types, places and names. Tick what you want; your presets and cues stay.
"Write a stage plan for other programs" makes an MVR file of your show, with its light types.

### With a Lightkey project

Open a `.lightkeyproj` file or drop it on the window.

### First steps

Click cues in the Live view, or select lights in the preview to set them by hand. "Save as preset" keeps what you set;
right-click a preset to update it.

Moving heads with gobos show them as small pictures in the Design tab. Click one to put it in the
beam, then let it turn or set its angle; prisms work the same way. The pictures are our own
sketches, made from the names of the gobos, so the real pattern can look different.

Drag a preset from the palette onto the page to make a button, or onto a button to add it
to that cue. "Edit page" lets you move, resize and frame buttons and change a cue's name,
contents and fades. Buttons that touch replace each other. Everything can be undone.

## Build looks

### Several lights at once

"Spread" goes from one value at the first light to another at the last,
for colour gradients or a fan of beams. Copy and paste give one light's look to others, even of
another type. Lights you often use together can be a group: one click selects all of it, a double
click a single light. "+" below the colours keeps one as a favourite.

### Single LEDs and defaults

"Single LEDs" shows the selected strips, panels or multi-part lights
up close, so you can click or drag over LEDs and set only those. Click the title of a card, such as
"Dimmer", to make what you set the default: what the light does when nothing else tells it anything.

### Effects

"New effect" in the palette lists waves, rainbows, chases, fire, circles and more. Pick
one and it runs at once on the selected lights, or on all of them. Then set its speed (in seconds
or on the beat), the order of the lights, colours and size.

### Drawing

"My own curve" and "My own path" are for drawing by hand, and most other brightness
and movement effects can be redrawn too. Drag a point to move it, drag the line to add one, and
double-click a point to remove it. "Ready-made" has shapes to start from.

### Fades

The small curve next to a fade time sets how it fades: evenly, slowly at first, in
steps, flickering or as you draw it. Cues, cuelists and sequences have it.

### Sequences

"New sequence" plays presets one after the other. Drag presets into its list of
steps, or set lights by hand and choose "Add what is set by hand". Right-click any preset to edit,
duplicate or delete it, imported ones too.

A cue in a cuelist can move on by itself after a hold time, or once its sequences have
finished. Tick "Move on by itself" in the cue's settings.

### Saving

Shows are saved as Lichtpult files (`.json`), and the
Lightkey project is never changed. Nothing is sent to your lights until
you add an output under Connections.

### Effects again and again

Copy and paste also take the effects of a light along, as a new preset of
its own. "Save as template" keeps an effect with all its settings for other lights.

### Presets from another show

File, "Take presets from another show" opens a Lichtpult or Lightkey
file, even one with quite different lights. Tick what you want and check which of your lights takes
whose part. Colours, movements, effects and sequences come along, as far as your lights can do them.

### Finding things quickly

In Design and Patch, type the start of a light's name to select it: `mh`
takes all moving heads, `mh2` just that one, `p1` both PL1 and PR1. The field above the palette finds
presets; "Unused" shows those in no cue. Right-click a preset for "Where it is used".

## Play the show

### Playing from the keyboard

In the Live view, Space goes to the next cue of the list and
Shift+Space back. Arrow keys pick a button instead, Space presses it, plus and minus move a fader,
and Esc lets go of it. On a fader, type a value: `5` is 50 %, `55` is 55 %, `05` is 5 %. Return goes
through the sliders of the button you picked, up and down move one, and you can type its value too.
Cmd+F (Ctrl+F) or F11 fills the screen.

### With a second screen

View > "New window with a Live page" (Cmd+Shift+L) opens another page, and
"Preview in a window of its own" shows the stage there. Every open window plays its page, so the
cues of all of them give light together. Pages in no window rest until you show them again. The
windows open again in the same place with the show.

### Locking

"Lock" at the top keeps a show safe from slips and other people's hands, with or without
a password. Cues still play. It can also hide everything but the Live view. If you forget the
password, delete `lock.json` beside the settings of Lichtpult: the lock is no protection against
someone who can use your account.

### A light is broken or missing

Right-click it and choose "Take out of use". It stays dark but keeps
its place and its presets. File, "Print the list of lights" makes a PDF with every address, to take
along while you hang and set the lights.

## MIDI, Ableton Live and VirtualDJ

Right-click a cue, preset, page, the master or a button like Blackout, choose "Assign MIDI
or key" and press a button or move a fader on your controller. Lit buttons and motor
faders follow the show. File > MIDI and keys lists all assignments, and can take the tempo from
MIDI clock. Cuelists can follow MIDI time code: tick it there and give the cues a time under
"At time code". "Add" there has jobs without a button in the window: next page, next cue in a frame,
half or double tempo, choosing lights and more. "Faders for the selected lights" has hue,
saturation, zoom and all else they can do; "Buttons for the selected lights" takes the next gobo or
a certain colour of a colour wheel.

### Coloured buttons

Under "Options" next to an assignment, tick "Own colours for this button" and
choose what the controller gets while it is on and while it is off. Launchpad, APC and others have a
colour for each velocity; their manual has the list.

### Control sets

With "Control sets" in the same window, the same buttons and faders can do
something else for another song or another person. Choose the set in the list, or give a button the
job "Next control set". A Shift button and buttons that change the set work in all of them, and so
does everything with "In every control set" ticked under "Options".

"Control sets > Save as a file…" keeps the set in use for another show. There, cues, presets and lights
are found by their names; what the other show does not have is left out.

### When something does not react

View > Control log shows each message from MIDI, OSC, VirtualDJ and a
lighting desk, and what it did or why nothing happened. "Show" goes to its assignment. View > DMX monitor shows what goes out to the
lights, channel by channel; point at a channel to see which light it belongs to.

### A Shift button

Choose Add > "Shift button" and press the one on your controller. Hold it while
you assign a control, and that control gets a second job. "Options" next to each assignment is for
faders that are upside down or send fine steps (14 bit), endless knobs, and buttons that send
on and off in turn.

### Ableton Link

Tick "Follow Ableton Link" under Connections, and effects and sequences on the
beat follow Ableton Live and other programs with Link in the same network. In Live, click Link at
the top left. Start the music first: in Link, whoever joins takes over the tempo already there.
Lichtpult never changes the tempo while another program takes part. Tick "Start and stop the
cuelist with the music" as well, and "Start Stop Sync" in Live's Link settings, and the cuelist of
the page on show starts and stops with the song.

### VirtualDJ

Tick "Let VirtualDJ set the beat and switch cues" under Connections. In VirtualDJ's
settings, search for `os2l` and choose Yes. Give a pad the action `os2l_button 'name of the cue'`,
or `os2l_button 'name of the page' 'name of the cue'`. Pads light up while their cue is on.

### Sending MIDI

Right-click a cue, preset or page and choose "Send MIDI with this". Notes,
controls, program changes and system messages go to a MIDI device, or to other programs through the
port "Lichtpult Output".

### Ableton Live

Lichtpult appears as the MIDI port "Lichtpult Input" (macOS and Linux;
on Windows you need a virtual MIDI cable). Click "Make clips" in File > MIDI and keys, and Live's User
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

## OSC and AI assistants

Other programs on the same computer can control the open show:

- **OSC** on port 21600, with the addresses from the Lightkey user guide, for example
  `/live/Main_Page/cue/Red_Backlight/activate`.
- **AI assistants** over MCP (the chat in the window is described in the [manual](manual/en.md#the-assistant)). They see where each light hangs, what it can do and what
  it does right now, and can preview a cue before using it. They can also patch lights and build effects, sequences and cues; undo takes that
  back like your own edits. For Claude Code:
  `claude mcp add --transport http lichtpult http://127.0.0.1:21680/mcp`

## Command line

```
cargo build
target/debug/lichtpult get-lights                      # download the light library
target/debug/lichtpult add-lights maker.gdtf             # add light types from files
target/debug/lichtpult inspect show.lightkeyproj        # patch, positions, cues, warnings
target/debug/lichtpult convert show.lightkeyproj show.json
target/debug/lichtpult convert show.json show.mvr       # stage plan for other programs
target/debug/lichtpult update show.json plan.mvr new.json   # take over a newer stage plan
target/debug/lichtpult lights show.json lights.pdf       # list of lights to print
target/debug/lichtpult ports                            # find a USB interface
target/debug/lichtpult play show.lightkeyproj --cue "001 Intro"                  # print DMX
target/debug/lichtpult play show.lightkeyproj --cue "001 Intro" --artnet 10.0.0.5
target/debug/lichtpult serve show.lightkeyproj --artnet 10.0.0.5     # no window, OSC and AI
```

`play` and `serve` send nothing unless you name an output, and black out when they finish.
