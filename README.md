<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
  <img src="assets/logo-light.svg" alt="Lichtpult" height="80">
</picture>
</p>

<p align="center"><b>Stage lighting that shows you what you get.</b><br>
Free and open, for Linux, macOS and Windows.</p>

<p align="center"><a href="README.de.md">Deutsch</a></p>

![Clicking through the looks of a show: the lights on the stage plan change with every click](docs/pictures/live.webp)

Lichtpult controls stage lights over DMX. You see your stage on the screen, with every light where it
really hangs and what it does right now. Click a light, pick a colour, save it, put it on a button.
That works for four lights in a rehearsal room and for a hall full of moving heads.

> [!NOTE]
> **Lichtpult is still young.** You can [download it](#download) and try it out, but it has not been
> tested on real lights yet. Please do not rely on it for an event.

## What you can do with it

### Point at a light and change it

Choose lights on the stage, turn the colour wheel, drag the beam to where it should go. The picture
changes as you move, so you can prepare a whole show at home, without a single light plugged in.

![Choosing eight moving heads, turning their colour and moving their beams](docs/pictures/colour.webp)

### Bring movement in

Waves, rainbows, chases, fire, circles: pick an effect and it runs at once on the lights you chose. Set
the speed in seconds or on the beat, or draw your own curves and paths.

### Set up your lights in minutes

Pick your model from a free library of more than 650 lights and drag it to its place. Lichtpult finds the
next free address and shows who has which channel. Not in there? Describe it from the table in its
manual, or import a GDTF file from its maker.

![The Patch tab: lights on the stage plan and the map of their DMX addresses](docs/pictures/patch.webp)

### Play along with the music

Put your looks on buttons and faders, or in a list you step through. Use the keyboard, a MIDI
controller with lit buttons, Ableton Live, VirtualDJ or a lighting desk. Effects follow the beat. A list
can also follow the time code of a song or film, so that each cue comes at the right second.

### Ask an AI

A chat beside the stage knows where each light hangs and what stands next to it, so you can ask for
*"a warm light on the singer, and the back truss slowly turning blue"*. Connect Claude, ChatGPT, Gemini,
Mistral or a model on your own computer. It asks before it changes something, and undo takes changes to
the show back. Without a service nothing is sent to any AI. Other AI programs can connect over MCP.

![The assistant beside the stage: asked for a cue for the chorus, it wants a yes before switching it on](docs/manual/pictures/en/assistant.webp)

### Keep your Lightkey shows

Open a Lightkey project and carry on: lights, stage, presets, sequences, cues and MIDI controls come
along. The project itself is never changed.

## What you need

- **A computer** with Linux, macOS 11 or later, or Windows 10 or later
- **A way to the lights:** a USB interface (Enttec, DMXking, Eurolite, Open DMX), or the network with
  Art-Net or sACN
- **Lights** with DMX, or Philips Hue

Most of these connections still wait for their first test with a real device.
[What works, and what does not yet](docs/features.md) says which.

## Download

All files are on the [releases page](https://github.com/mbirnbach/Lichtpult/releases):

| System | File |
|---|---|
| Ubuntu 24.04, Mint 22, Debian 13 or later | `.deb` |
| Other Linux systems | `.AppImage` or `.flatpak`, and `70-lichtpult.rules` for USB interfaces |
| macOS | `.dmg`, for Intel and Apple silicon |
| Windows | `-setup.exe`, or `-portable.zip` to run it without installing |

Windows warns about an unknown publisher: choose "More info", then "Run anyway". The manual goes through
[installing](docs/manual/en.md#installing) and [your first show](docs/manual/en.md#your-first-show-in-ten-minutes)
step by step.

Nothing is sent to your lights until you add them under Connections.

## Build it yourself

You need [Rust](https://rustup.rs), CMake, a C++ compiler and libclang. Then:

```bash
cargo run --release -p lichtpult-app
```

On Ubuntu, Mint and Debian, this gets everything but Rust:

```bash
sudo apt install build-essential cmake clang libclang-dev pkg-config libasound2-dev libudev-dev libfontconfig-dev libxkbcommon-dev libwayland-dev
```

## Read on

- **To use it:** [manual](docs/manual/en.md), also [as a PDF to print](site/src/static/manual/lichtpult-manual.pdf); [reference of every function](docs/guide.md), [what works](docs/features.md)
- **Coming from Lightkey:** [comparison, point by point](docs/lightkey-parity.md)
- **To work on it:** [how it is built](docs/architecture.md), [the Lightkey format](docs/lightkey-format.md),
  [packages and releases](packaging/README.md), [translations](crates/app/lang/README.md)

`cargo test` runs the tests. With `LIGHTKEY_PROJECTS=/path/to/folder`, they also open your own projects.

## Help out

Tried Lichtpult with real lights? [Tell us how it went](https://github.com/mbirnbach/Lichtpult/issues/new?template=hardware.yml),
that helps most right now. [Contributing](CONTRIBUTING.md) explains how to report problems, improve texts or
change the code.

## License

Lichtpult is free software under the [GNU General Public License](LICENSE), version 3 or later. You may
use, change and pass it on; if you pass on a changed version, its source has to be available under the
same terms. It comes without any warranty.

It contains Ableton Link by Ableton AG (GPL, version 2 or later) and the typeface
[Manrope](https://github.com/googlefonts/manrope) ([SIL Open Font License](assets/Manrope-OFL.txt)).
Lichtpult is not affiliated with Lightkey or Monospace GmbH.
