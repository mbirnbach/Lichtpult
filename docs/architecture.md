# Architecture

One engine owns the show and the output. Everything else is a client of it: the
UI, MIDI, OSC, Ableton and AI all issue the same commands. The engine has its own
thread, so a slow window does not disturb the output.

```
 desktop app   MIDI   OSC   AI (MCP)   Ableton Link
        \        |     |     /
         crates/live                 running show, one set of commands
                |
         crates/core                 show model, playback, rendering
                |
         crates/output               Art-Net, sACN, ESP Net, OLA, USB
         crates/hue                  Philips Hue
```

| Crate | Job |
|---|---|
| `core` | Show model, engine, value-to-DMX rendering. No I/O, no clock. |
| `lightkey` | Reads `.lightkeyproj` into the show model. |
| `ofl` | Reads light types of the Open Fixture Library and GDTF files, and stage plans in MVR files. Writes MVR files with GDTF light types, and compares a show with a newer plan. |
| `output` | DMX protocols. |
| `hue` | Philips Hue Bridges in the local network: finding, linking, sending. |
| `live` | Runs the engine at 40 frames/s on its own thread. Commands, MIDI, OSC, MCP. |
| `chat` | The chat with an AI: services, programs, keys, and asking the operator first. |
| `link` | Ableton Link, with Ableton's library (GPL). |
| `app` | The desktop app, `lichtpult-app`. |
| `cli` | `lichtpult` command, including `serve` for running without a window. |

## Decisions

- **Rust.** Steady timing without a garbage collector, one codebase on all three platforms.
- **Logical values, not DMX.** Looks store degrees, 0..1, RGB and Hz. Only `render.rs`
  knows channel ranges, so shows survive a fixture swap, and an AI can say "tilt 45°".
- **Native protocols, no OLA daemon.** Nothing extra to install, and it works on Windows.
- **Precedence.** Defaults, then cues by page, frame and cue priority (newest wins a
  tie), then manual overrides. This matches the rules in the Lightkey user guide.
- **Attached cues crossfade.** Properties both cues define blend directly, so the light
  does not dip. The rest fade out.
- **Hue lights are lights like any others.** `core/smart.rs` gives them light types and addresses
  in universes above the last real one, which no DMX output gets. So presets, effects and AI need to
  know nothing about them. A bridge takes about ten commands a second, so `hue/plan.rs` always sends
  the most visible change next, with a fade until the light's next turn, and one command for a room
  whose lights should all look the same. An entertainment area gets a stream of 50 pictures a second
  instead. Its encryption (DTLS with a shared key) is written by hand in `hue/dtls.rs`, with the
  ciphers of `ring`, and tested against OpenSSL.
- **Keys of a Hue Bridge stay on this computer**, in `hue.json` that only the user can read, never
  in a show. The bridge's certificate is not checked, since bridges sign theirs themselves.
- **Native UI with egui.** No web view. One codebase draws the same window on macOS,
  Windows and Linux. The layout follows Lightkey, the artwork is our own.
- **Menus.** The system menu bar on macOS, a menu in the window on Windows and Linux. Both
  come from one table in `menu.rs`, which also defines the shortcuts.
- **Edits replace the show.** An edit makes a changed copy and swaps it in between two
  frames, so playback never sees a half-finished change. `Live::edit` is the only way in,
  for the app and AI alike, and keeps the last 50 shows for undo. The functions themselves
  are in `core/edit.rs` and keep the show consistent.
- **Ready-made effects are only a start.** `core/effect.rs` builds an ordinary `Effect` for the
  chosen lights, and gives the few handles both the app and AI use: order, offset, range, area.
  The order is kept beside the places computed from it, so moving a light on the plan does not
  change an effect until its lights or order are set again.
- **GDTF goes through the Open Fixture Library reader.** `gdtf.rs` puts a GDTF file into the terms
  of that library, so one place decides what a channel does. Functions that depend on another
  channel count as they are while that one rests; if nothing happens then, the first case counts.
  LEDs that no channel tells apart become one beam, numbered by where they are.
- **MVR plans keep their scale.** 25 plan units are a metre, more if lights would cover each other.
  The show remembers it as `metre`, and AI assistants then get places in metres too.
- **A newer plan is compared with what we would write.** `update.rs` writes the show as an MVR file,
  reads it back and compares that with the plan, so whatever the format cannot say counts as
  unchanged. Lights are matched by their id in the file, then by name, then by address. Lights move
  by as much as they moved in the plan. Nothing is removed unless someone asks for it.
- **Written light types come back the same.** `tests/there_and_back.rs` sends the whole Open Fixture
  Library through it. Not kept: overlapping sets of beams, commands other than lamp and reset (they
  become settings), pictures of gobos, and black slots on colour wheels.
- **Unmeasured things get usual sizes in MVR files.** Lights and trusses without a height are on the
  floor, and the app says so. Words, lines and pictures are left out.
  Trusses and stage parts become our own things, as large as the box around their 3D model. A head
  points at pan 0 where a positive tilt in the GDTF file takes its beam; this follows from the
  specification and has not been checked against a real rig.
- **A new type keeps the look.** Changing a light's type carries over plain values, so presets go on
  working. Mixed colours turn into the closest one of a colour wheel and back, single LEDs keep their
  part of the light, and values the new type can't use stay in the show for changing back.
- **A maker's file beats the download.** GDTF types have ids of version 8, those of the library
  version 5. The same light from the download does not replace a GDTF one.
- **Ableton Link follows, it does not lead.** While others take part, tempo commands are refused, so
  that a slip at the lights cannot change the music. The Link session is created when it is switched
  on: the older of two sessions wins, and one made at program start pulled the music to our tempo.
- **Link's start and stop only count as changes.** Joining music that plays already starts nothing.
  A start is announced ahead for the next bar, so `playing` looks at its time as well.
- **OS2L is closed until the show asks for it, and then open to this computer only.** Allowing the
  network is a choice of its own, since OS2L has no password. The same goes for the Bonjour entry.
  A button that says "on" twice switches off the second time, as Lightkey's manual describes it;
  a button that says "off" when let go works while pressed. `cmd` is ignored.
- **MIDI is sent from states, not from commands.** `Midi::announce` compares what is on with the
  round before, so it makes no difference who switched it. Opening a show sends nothing.
- **Link is a crate of its own, `crates/link`**, because Ableton's library is under GPL-2.0-or-later.
  `live` only knows the trait `BeatSource`. Building it needs CMake, a C++ compiler and libclang.
- **Curves for some values or lights: the first that fits counts.** A fade cut short keeps where each
  value was, so nothing jumps when a cue is switched off halfway in.
- **Fade curves store progress, from 0 to 1.** Fading out uses the same direction, so Lightkey's
  fade-out curves are turned over on import. In a cuelist the cue being left gives both time and
  curve. `Curve::once` is for fades and `Curve::at` for effects, which join up with the next round.
- **An effect must not run in the dark.** Shutters rest closed, so `Show::tend` in
  `core/preset.rs` opens them for effects on the brightness and lets new lights shine if the
  others did. Call it after changing the effects of a preset.
- **Imported light types are converted once.** `crates/ofl` turns an Open Fixture Library file
  into the same `Profile` everything else uses. Each channel gets one job; channels we cannot
  drive rest at the default the file gives and are named in the comments. The library
  (`live/library.rs`) keeps one file per type in the user's data folder (`LICHTPULT_LIGHTS`
  overrides it). A show carries its own copy, so it never depends on the library.
  `live/download.rs` fetches the whole library in the background, only after a click or
  `get-lights`; nothing else in Lichtpult contacts the internet by itself. To check the import
  against a downloaded copy: `OFL_ZIP=all.zip cargo test -p lichtpult-ofl`.
- **The patch cannot overlap.** `core/patch.rs` refuses channels that are taken. The one
  exception is the same type and mode at the same address: two lights that do the same.
- **Gobos are known by name only.** `app/gobo.rs` draws a sketch from words in the name, or its
  number. Lightkey's gobo pictures are not ours to ship. `view::WHEELS` holds the words for gobo
  and prism wheels that the app and AI share.
- **Raise `EDITION` in `crates/ofl` when imports come out differently.** It is part of a type's id,
  so the next download replaces the old result. Shows keep the type they were made with.
- **The stage is a list of typed things, not a drawing.** `core/stage.rs` knows a truss from a
  drum kit, each with a place, size and optional height, from back to front. The app draws them
  (`app/things.rs`), and the AI view tells which truss a light hangs on and what is near it. Whatever
  fills this list, such as an import or one day a photo, needs nothing else. An unknown kind from
  a newer version opens as a box. Pictures are inside the show file; files over 1 MB
  are shrunk to 1600 pixels when added.
- **A described light is an ordinary light type.** `core/own.rs` turns the channel list from a
  manual into a type and reads it back from one, so there is no second format and any type can
  be copied. Channels it has no words for are kept as they are. Correcting a type keeps its id,
  and presets follow a gobo or colour that got another name at the same DMX values.
- **Generic light types are code.** Their ids never change, so shows that share them agree.
- **A universe that leaves the show is sent dark once.** Otherwise undoing the first light would
  leave its last look on stage.
- **Groups follow the layout.** Buttons that touch replace each other. The import and the
  editor use the same rule, `edit::attached`.
- **Precedence follows Lightkey.** Manual values, then palette presets by activation, then
  cues. Cues of a page that is not shown give no light and return with their page.
  Several pages can be on show: `Session.page` is that of the main window, `Session.also` holds
  those of the others, and each runs its own cuelist. "Next page", crossfading by hand and
  messages that name no page mean the main window.
- **OSC takes Lightkey's documented addresses** on its default port 21600, so existing
  QLab, TouchOSC and Ableton setups work,
  over UDP and TCP. A TCP connection may mark its packets either way: with a length before
  each (OSC 1.0) or as SLIP (OSC 1.1); the first byte tells which.
- **Presets are pulled from a show file, not exported.** `core/take.rs` reads any show or
  Lightkey project, gives each of our lights the part of one over there, and drops what our
  light cannot do. So there is no export format, and the other show needs no preparation.
- **A light out of use sends zeros** on its own channels and is left out of the look, but
  every preset keeps it.
- **Modifiers act on the finished look of a cue**, after its effects and sequences. Speed
  moves a clock of the cue's own ahead or back, so a change never jumps. Live values belong
  to the engine and are not edits; only which sliders exist and where they start is saved.
- **A crossfade by hand is an ordinary crossfade whose progress comes from the slider** instead
  of the clock. Any other action on one of the two cues takes over from where it stands.
  Hardware faders must first come to an end of their travel, so the lights never jump.
- **A spread is a tool, not a thing.** It sets ordinary values by hand and is not stored. Places
  along the lights count, not lights: those above each other get the same value. Lights that
  cannot do it take no place. The window and AI use the same command.
- **A template is an effect with a stand-in for its lights.** The stand-in keeps how many turns there
  were, so `Effect::arrange` fits the timing to any lights. Copying an effect goes the same way.
- **Letters pick lights in Design and Patch.** T (tap) and B (blackout) do their own job there only
  while no light's name starts with them, and always in the Live view.
- **What only one light has goes by the name in its manual** (`core/extra.rs`). A program or setting is
  a value like any other, so presets, fades and undo need nothing extra. The light runs it by itself,
  so nobody can show or guess what it looks like.
- **Commands are sent, not set.** A lamp or a reset is held for as long as the light needs and can
  never be in a preset, or a cue would reset the rig in the middle of a show. A blackout does not
  hold them back. Where a channel rests on "lamp on", lamp off stays until it is switched on again.
- **Lamps go off after everything else has gone dark**, and only when quitting, not when another show
  is opened: a lamp needs minutes before it can be lit again.
- **An LED is what can change by itself.** Beams on the same channels count as one, numbered from 1.
  A value the LEDs share, such as one dimmer for all, goes to the whole light, and the answer says so.
- **Swinging gobos are ours, not the light's.** Hardly any light has a channel for it, so the engine
  tells it to turn half a turn one way, then the other. A light that can do it alone does.
- **Values set for a whole light replace those of its single LEDs**, so what was set last shows.
- **Groups in a cuelist are only names around neighbours.** `Page.cuelist` stays the one order
  that everything plays by; `Page.groups` lists which cues stand together.
- **The end of a show has its own engine** with nothing on but the cues meant for it. After half
  a second it goes to blackout instead of zeros, so moving heads keep their place. Outputs are
  locked before the engine, always in this order.
- **The lock sits in `Live`**, below the window, MIDI, OSC and AI, so none of them gets around it.
- **What was on is written down once a second** if it changed, per show file, in `last.json`
  beside the light library. It is offered when the show is opened again and never comes back
  unasked, unless the user chose "Always". It is not part of the show.
- **Every output has a thread of its own.** `Connection` takes the latest frame and sends it when
  the interface is ready, so a slow one holds up neither the engine nor the others. It opens the
  interface again every two seconds after a failure, and sends what is left before it closes.
  Open DMX cables get their picture again all the time, since they hold nothing themselves.
- **A lighting desk is one more controller.** Its channels are controls like those of MIDI, so all
  that can be assigned works from both. Where the desk stands when it is connected moves nothing;
  only changes count. Inputs share their port with other programs, though what a desk sends to this
  computer alone then reaches only one of them. They ignore our own outputs, and follow one sender per universe. sACN multicast is received on the computer's usual network only.
- **OLA is a choice, never needed.** It is there for people who already use it, over its own
  connection and without its libraries.
- **Blind mode copies the engine.** The copy goes on feeding the outputs, the original takes
  all changes and feeds the preview. Dropping the changes puts the copy back. Blackout,
  freeze and tempo reach both. Edits to the show itself reach the lights at the end.
- **Cuelist timing follows the guide.** The hold time starts when the fade-in is over, and a
  cue's fade time is for leaving it. `follow_cuelist` runs before each frame on the engine's
  thread, for the page on show only.
- **MIDI assignments are part of the show.** One control can have a cue on each page; only
  the page on show listens. The end of a held note always counts, so no light stays on
  because the page changed. What went down with Shift is let go with it, whichever comes up first.
- **Control sets are a name on each assignment** (`Binding::set`); without one it always works. Which
  set is in use is not part of the show, only the first one is. A button that went down in one set
  comes up in it. `Midi::feedback` turns off what has no job in the new set, by `Binding::dark`.
- **Faders for hue and saturation remember the colour they made** (`State::colors`), because white
  has no hue. It counts as long as the light still has that colour. Endless knobs on a wheel remember
  where they aim between two slots (`State::aimed`).
- **A control set in a file carries names** (`Show::write_controls`), as ids differ from show to show.
  Reading looks for the same id first, then the same name, for a cue also on another page.
- **The control log costs nothing while closed** (`live/log.rs`): the text is only made when someone
  looks. It keeps the last 1000 messages. Ticks of a MIDI clock stay out; they would bury all else.
- **MIDI time code picks the last cue whose time has passed** (`live/timecode.rs`, `follow_timecode`).
  `Session::timed` remembers which one that was, so it acts only when that changes and `Go` works in
  between. Eight messages make a time, which is seven quarter frames old when it is complete. Only
  running time counts; full-frame messages (a jump while stopped) are not used.
- **Clips for Ableton Live are notes on channel 16** whose velocity tells them apart once the 128
  notes are used up (`clips.rs`). Which clip has which note is part of the show, so sets stay right.
- **MIDI on macOS needs the main thread.** New devices are only reported to the thread that
  opened MIDI first, while its run loop runs. A window does that; `serve` uses `midi::idle`.
- **AI connects over MCP**, at `http://127.0.0.1:21680/mcp`. It has no password, so it only
  listens on this computer and refuses requests from web pages. The app has a switch that
  lets AI look but not change anything, neither the lights nor the show.
- **The chat uses the same tools**, called directly. It speaks two protocols itself, Claude's Messages API
  and the chat completions of OpenAI and most others, with `ureq` like the rest of the app: one small
  client for all of them, instead of an SDK for each. Programs such as Claude Code speak the Agent Client
  Protocol. They get the tools over MCP too, at an address of their own that contains a random part.
- **Asking happens in the chat, not in the AI.** `mcp::weight` says how much a tool can upset, and the
  thread that wants to use it waits for the operator. What a program wants to do with tools of its own
  always asks, if the program reports it.
- **Keys of services are kept by the system**: keychain, Credential Manager, or `secret-tool` on Linux.
  Where that fails, they are forgotten at the end. They are never written to a file, and never sent over
  plain HTTP to another computer.

## Proposed, not built

- **Fixture library: Open Fixture Library and GDTF.** Lightkey's bundled library, gobos
  and demo projects are not ours to ship.

## Spatial awareness

Imported positions are a flat plan: x, y and the direction at pan 0. Lightkey does not
store height, and whether y means depth or height depends on how the user drew it.
Aiming at a point in the room needs both, so `height_m` is empty until someone
measures it. A short setup step has to collect this; guessing would aim lights wrongly.
