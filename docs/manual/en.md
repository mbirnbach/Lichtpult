# Lichtpult user manual

## Welcome

Lichtpult is a free program for controlling stage lights from a computer. You see your stage on the screen, with every light where it really hangs. Click a light, choose a colour, save it, and put it on a button. During the show, you press the buttons.

It runs on Linux, macOS and Windows. It suits four lights in a rehearsal room as well as a hall with many moving heads.

### What you need

- **A computer** with a 64-bit Linux system, macOS 11 or later, or Windows 10 or later.
- **Lights** that can be controlled with DMX, or Philips Hue lamps.
- **A way from the computer to the lights.** This is usually a small USB box, called a USB DMX interface. Larger systems often use the network instead.
- **DMX cables**, and power for the lights.

You can prepare a whole show without any lights connected. The picture on the screen shows what they would do.

### How to read this manual

If you are new to stage lighting, read [The basics of light](#the-basics-of-light) and then follow [Your first show in ten minutes](#your-first-show-in-ten-minutes). After that, look things up when you need them. If you know DMX already, skip the basics.

Words in **bold** are written like this on the screen. **File > Open…** means: open the menu **File**, then choose **Open…**. Keys look like this: `Ctrl+S`. On a Mac, press Cmd instead of Ctrl. "Right-click" means a click with the right mouse button. On a Mac trackpad, click with two fingers.

> **Careful:** Lichtpult is still young. Most of the lights and interfaces it can talk to have not been tried with it yet. Set everything up and test it well before your event, not on the evening itself.

## The basics of light

### DMX

DMX is the language that stage lights understand. The computer sends a long list of numbers to all lights, many times a second. The list has 512 places, and each place is called a **channel**. Each channel holds a number from 0 to 255.

A light listens only to its own channels. One channel may set the brightness, the next one how much red there is. The light reads its numbers and does what they say.

### Address and mode

Each light needs to know where its part of the list begins. This is its **address**. You set it on the light itself, usually on a small display with buttons, or with tiny switches on older lights.

Many lights can be set to use few or many channels. These settings are called **modes**. A mode with more channels gives you more control. A mode with fewer channels saves space. You also choose the mode on the light itself.

> **Careful:** The address and the mode in Lichtpult must be the same as on the light. If they are not, the light stays dark or does strange things.

### A small example

You have two LED spotlights. Both are set to a mode with four channels: brightness, red, green and blue.

| Light | Address | Channels it uses |
|---|---|---|
| Left | 1 | 1 brightness, 2 red, 3 green, 4 blue |
| Right | 5 | 5 brightness, 6 red, 7 green, 8 blue |

To make the right light green, channels 5 and 7 must go up. You do not have to work this out. You click the right light and choose green, and Lichtpult sends the correct numbers.

If you give both lights address 1, they both do the same. That can be useful, but then you cannot control them one by one.

### Universe

One list of 512 channels is called a **universe**. A small show needs only one. If you have many lights, or LED strips with many channels, you need a second universe. It needs a second DMX output with its own cable.

### The cable chain

Lights are connected one after the other:

1. A cable goes from the DMX interface to the socket **DMX IN** on the first light.
2. The next cable goes from **DMX OUT** on the first light to **DMX IN** on the second light.
3. Go on like this to the last light.
4. Put a **terminator** into **DMX OUT** on the last light. This is a plug with a small resistor inside. It stops the signal from bouncing back along the cable.

The order of the lights in the chain does not matter. Only the address counts.

- Use DMX cables. Microphone cables have the same plugs and often work over short distances, but they can cause flicker.
- Do not split the cable with a Y-shaped adapter. If you need several branches, use a DMX splitter.
- Do not connect more than 32 lights to one chain without a splitter.

> **Careful:** Lights that hang above people need a safety cable as well as their clamp. Ask someone who knows how to do it if you are not sure.

## Installing

Download the file for your computer from the Lichtpult download page. If you use a rented notebook, Lichtpult may be installed already.

### Linux

There are three versions. If you use Ubuntu, Mint or Debian, take the first one.

**Deb package**, for Ubuntu 24.04, Mint 22, Debian 13 and later: Double-click the `.deb` file and choose to install it. It also sets up access to USB DMX interfaces. Lichtpult is then in your list of programs.

**AppImage**, for other Linux systems: This is a single file that needs no installation. Right-click it, open its properties and allow it to run as a program. Then double-click it.

**Flatpak**: Double-click the `.flatpak` file if your system opens such files. Or open a terminal in the folder of the file and type this, with the name of your file:

```
flatpak install --user Lichtpult.flatpak
```

### USB access for AppImage and Flatpak

Linux does not let every program use USB interfaces. The deb package takes care of this. With the AppImage or the Flatpak you do it yourself, once for each computer. You need the password of an administrator.

1. Download the file `70-lichtpult.rules` too. It is with the other downloads.
2. Open a terminal in the folder of this file.
3. Type this line and press Enter:

```
sudo cp 70-lichtpult.rules /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=tty --action=change
```

Then unplug the interface and plug it in again.

### macOS

1. Open the `.dmg` file.
2. Drag Lichtpult onto the folder **Applications**.
3. Open Lichtpult from your applications. The first time, the Mac asks if you want to open a program from the internet. Confirm it.

The same file works on Macs with Apple silicon and with Intel processors.

### Windows

There are two versions:

- **Installer:** Open the file that ends in `-setup.exe` and follow the steps.
- **Portable version:** Unpack the file that ends in `-portable.zip`, for example onto a USB stick, and open `Lichtpult.exe`. It keeps its settings in the folder `Data` next to it, so leave this folder where it is.

Windows may warn you about an unknown publisher. If you downloaded the file from the Lichtpult download page, click **More info** and then **Run anyway**.

### Language

Lichtpult speaks English and German. It uses the language of your computer. To change it, open **View** and choose **English** or **Deutsch**. **Language of this computer** goes back to the automatic choice.

## Your first show in ten minutes

This walk-through goes from an empty window to a button that switches a look on. You need lights only for the last step.

### 1. Start Lichtpult

At the first start, Lichtpult offers to download ready-made lights. There are more than 650 models from many makers. Click **Download lights**. It takes a few seconds, and after that you do not need the internet. If you have no internet now, click **Not now**. You can do it later with **Lights > Get more lights…**.

![The start screen with the buttons Open a show and Add lights](pictures/en/start.webp)

### 2. Add your lights

1. Click **Add lights**. The tab **Patch** opens.
2. Type the maker or model of your light into **Find a light type**. For this exercise you can also take **LED PAR** from the list **Generic**.
3. Click your light in the list.
4. On the right, choose the mode your light is set to. For the exercise, take **Dimmer, RGB (4 channels)**.
5. Under **How many**, enter 4.
6. Click **Add 4 lights**.

Lichtpult finds a free address for each light. The map in the middle shows which channels they use.

![The Patch tab with a light type chosen and the form for four new lights](pictures/en/add-lights.webp)

### 3. Put them in their places

The upper part of the window shows your stage. The bottom edge is the audience. Click an empty spot so that no light is selected. Then drag each light to where it hangs.

### 4. Make a look

1. Click the tab **Design**.
2. Drag a frame around all four lights on the stage. Their names light up. They are selected now.
3. Drag the fader **Dimmer** up. The lights go on.
4. Click a colour in the colour wheel.

The stage shows the result at once.

### 5. Save it as a preset

1. Click the symbol **Save as preset** at the top, or press `Ctrl+P`.
2. Type a name, such as "Blue".
3. Click **Save preset**.

The preset appears in the palette on the right. It is on now, which you can see from its white background. Click it to switch it off.

Make a second preset with another colour in the same way, and switch it off too.

### 6. Put it on a button

1. Click the tab **Live**.
2. Click **Add a page**. You can now arrange the page.
3. Drag your first preset from the palette onto the page. It becomes a button.
4. Drag the second preset onto an empty spot beside it. It becomes a button too.
5. Drag this button until it touches the first one.
6. Click **Done**.

### 7. Play it

Click the first button. The lights on the stage go on. Click the second one. The colour changes, because [buttons that touch replace each other](#buttons-that-touch). Click the second one again to switch it off.

Now press `Ctrl+S` to save the show.

### 8. Connect the lights

Do this step when you have the lights in front of you.

1. On each light, set the mode and the address that Lichtpult shows in the **Patch** tab. Click a light on the stage to see its address.
2. Connect the lights with DMX cables and switch them on.
3. Plug in your USB interface.
4. Click **Connections** at the top. It is the symbol with the plug.
5. Under **DMX output**, click **USB**.
6. Choose your interface from the list.
7. Check the kind of interface below it. The text underneath tells you which one is right.
8. Click **Connect**.

Press a button on your page. The real lights should now do what you see on the screen. If they do not, look at [When something does not work](#when-something-does-not-work).

![The Connections window with a USB interface chosen](pictures/en/connections.webp)

> **Tip:** Nothing is sent to your lights until you connect an output. You can try out everything in Lichtpult without breaking anything.

## The window

![The whole window with a show open: stage, page with buttons and palette](pictures/en/window.webp)

### At the top

On the left are the menus, the name of the show and the outputs in use. "(not saved)" behind the name means that you have changes to save. On a Mac, the menus are at the top of the screen as usual.

In the middle you see short messages and how many lights are set by hand. The buttons on the right, from left to right:

| Button | What it does |
|---|---|
| **Save as preset** | Keeps what you set by hand |
| **Clear** | Drops what you set by hand and gives the lights back to the cues |
| **Try out** | Leaves the real lights as they are while you change things on the screen |
| **Freeze** | Holds the light as it is |
| **Blackout** | Dims everything to zero |
| **Connections** | Shows where the light goes and what controls it |
| **Assistant** | Shows or hides the chat with an AI |
| **Palette** | Shows or hides the palette |
| **Lock** | Protects the show from changes |

Some of them are only symbols. Leave the mouse on one for a moment to see its name.

### The stage

The large picture is your stage. You see each light with its colour, its brightness and the direction of its beam.

- Click a light to select it. Click an empty spot to select none.
- Hold `Shift` and click to select more lights.
- Drag a frame around lights to select all of them.
- If a light belongs to a group, one click selects the whole group. A double-click selects only this light.

### The tabs

Below the stage are three tabs:

- **Design** is for changing lights by hand.
- **Live** has the pages with your buttons, for playing the show.
- **Patch** is for adding lights, setting addresses and arranging the stage.

When you open an effect or a sequence, a fourth tab with its name appears. **Done** closes it.

You can drag the edge between the stage and the tabs to make one of them larger.

### The palette

The palette on the right holds your presets. Click a preset to switch it on or off. Right-click it for everything else you can do with it.

**Find a preset** searches by name. **Unused** shows only presets that are in no cue and no sequence.

### The master and the tempo

The fader **Master** on the left dims the whole show. Leave it at the top as a rule, and pull it down when you want less light everywhere.

Below it is the tempo in beats per minute (bpm). Tap it in time with the music to set the tempo, or press `T` in the Live tab. To change it a little, put the mouse on it and scroll.

### Undo and save

`Ctrl+Z` takes back a change to your show, and `Ctrl+Shift+Z` brings it back. You can go back up to 50 steps.

`Ctrl+S` saves the show as a file. Give a copy to someone else, or put it on a USB stick. Light types you use are part of the file.

## Lights and stage

### The patch

The list of your lights with their addresses is called the **patch**. The map in the Patch tab shows all 512 channels of a universe. Point at a channel to see which light uses it.

![The Patch tab with several lights selected and the map of channels](pictures/en/patch.webp)

Click a light to change it on the right. You can set its name, mode, universe and address, and more:

- **Height**: how high it hangs above the floor.
- **Reverse pan**: for a moving head that turns the wrong way.
- **Ignore the master fader**: for lights that should stay on, or for a fog machine.
- **Change type**: when another light hangs there now. Places, presets and effects stay as far as the new light can do them.

If you select several lights, **Line up** puts them in a row with even gaps. **Turn left** and **Turn right** turn them. The arrow keys move them in small steps.

### Getting more lights

**Lights > Get more lights…** downloads the newest list of ready-made lights. It comes from the Open Fixture Library, a free project by volunteers. Your own lights and shows stay as they are.

If your light is not in the list, there are three ways:

1. Look at the website of the maker for a **GDTF file**. Click **Import light types** in the Patch tab and choose it, or drop the file on the window.
2. Take a light from **Generic** with the same channels in the same order. For simple spotlights this is often enough.
3. Describe the light yourself, as follows.

### Describing your own light

You need the manual of your light. Look for the table with the channels, and for the part about the mode you want to use.

1. Click **Describe your own** in the Patch tab.
2. Enter a name.
3. Choose **One lamp**, **Several heads or LEDs** or **LED strip**.
4. Click **Add channel** for each line in the table, and choose what this channel does. Keep the order of the manual.
5. For a colour wheel or gobo wheel, add the values too: from which number to which number, and what the light shows there.
6. Click **Use this light**.

The light is then in your list, for this show and all others. Right-click it in the list to change it, copy it or remove it.

### Drawing the stage

Trusses, risers and people on the plan help you to find the right light quickly.

1. In the Patch tab, click an empty spot so that nothing is selected.
2. Click **Add to the stage** and choose something, such as **Truss**, **Drums**, **Person** or **Audience**. **Picture** puts your own image on the plan.
3. Drag it to its place.
4. Pull the white dots to change its size and to turn it.

You can also right-click the plan and choose **Add here**.

![Trusses, drums and people on the stage plan, with one of them selected](pictures/en/stage-things.webp)

### Plans from other programs

Programs for planning stages, such as Vectorworks, Capture or grandMA3, can save **MVR files**. Open one with **File > Open…**, or drop it on the window. The lights are then in their places, with their types and addresses, and so are trusses and other parts of the stage. It opens as a new show.

If the plan changes later, choose **File > Update from a newer stage plan…**. Lichtpult lists what is different. Tick what you want and click **Update show**. Your presets and cues stay.

**File > Write a stage plan for other programs…** makes an MVR file from your show.

### Philips Hue

Hue lamps can be part of the show too. Set them up in the Hue app first. The computer and the Hue Bridge must be in the same network.

1. Choose **Lights > Philips Hue lights…**.
2. Click **Find it**, and then **Link** next to your bridge.
3. Press the round button on top of the bridge.
4. Click **Add** next to each lamp you want.
5. Drag the lamps to their places in the Patch tab.

**Blink** shows you which lamp is which. Hue lamps are slow, so do not use fast effects with them. They get faster in an entertainment area. You make one in the Hue app and choose it under **Fast changes for**.

### A light is broken or missing

Select the light in the Patch tab and click **Take out of use**, or tick **Out of use** if it is a single light. It stays dark, but keeps its place and its presets. Click **Use again** or remove the tick when it is back.

### A list to print

**File > Print the list of lights…** makes a PDF with the address of every light. Take it with you when you hang the lights and set their addresses.

## Making looks

### Setting lights by hand

Click the tab **Design** and select one or more lights. You see a card for each thing they can do. A simple spotlight has **Dimmer** and **Colour**. A moving head has more.

![The Design tab with eight moving heads selected and the cards for brightness, colour, position and beam](pictures/en/design.webp)

| Card | What it is for |
|---|---|
| **Dimmer** | Brightness |
| **Colour** | The colour wheel, or the fixed colours of the light |
| **White and more** | Warm or cold white, amber, UV and other extra LEDs |
| **Position** | Where a moving head points |
| **Beam** | Zoom, focus, strobe, fog and the like |

What you set by hand is stronger than all presets and cues. The top of the window tells you how many lights are set by hand. **Clear** lets go of them, and so does `Ctrl+Backspace`.

> **Tip:** If a light does not follow your buttons, look at the top of the window. Often it is still set by hand.

### Colour

Click or drag in the colour wheel. **Lightness** makes the colour darker. Below it are your favourite colours. Click **+** to keep the colour you have now. Right-click a favourite to remove it.

Some moving heads have a wheel with fixed colours instead of LEDs. Then you see these colours and can click one.

### Position

Drag the dot in the card **Position**. The beams on the stage follow. If several lights are selected, they all point the same way. To give each one its own direction, see [Spreading values](#spreading-values).

### Gobos and prisms

A **gobo** is a small plate that puts a pattern into the beam. If your light has gobos, you see them as little pictures. Click one to use it. Then you can let it turn, set its angle or make it shake. A **prism** splits the beam into several, and works the same way.

The pictures are sketches made from the names of the gobos. The real pattern can look different.

### Several lights

If you use lights together often, make them a group. Select them and press `Ctrl+G`, or choose **Groups > Group selected lights**. From then on, one click selects all of them.

You can also select lights by typing. In Design and Patch, type the beginning of a name:

- `mh` selects all lights whose names begin with MH.
- `mh2` selects only MH2.

**Copy** takes what one light does. Select other lights and click **Paste** to give it to them. This also works between different models, as far as they can do the same things. Effects come along as a new preset.

### Spreading values

With **Spread**, the first light gets one value, the last light another, and those in between get steps from one to the other.

1. Select at least two lights in the Design tab.
2. Click **Spread**.
3. Choose what to spread, such as the colour.
4. Set the values for **First** and **Last**.

This gives you a colour gradient, or a fan of beams. **Outside to middle** makes both sides the same.

### Single LEDs

Some lights have several LEDs or heads that you can set one by one. Select such lights and click **Single LEDs**. Now you see them up close. Click LEDs, or drag over them, and set only those. Press `Esc` to go back to whole lights.

### Presets

A preset remembers what you set by hand. It can hold everything or only one thing. For example, one preset holds a colour and another one a position. You can then use them together.

Small presets are easier to use again. A good start is a few presets for colours, a few for positions and a few for brightness.

- To save one, press `Ctrl+P`.
- To change one, set the lights by hand, right-click the preset and choose **Update with values set by hand**.
- To see which cues use it, right-click it and choose **Where it is used**.

If a preset changes, all buttons that use it change too.

### Default values

A default is what a light does when nothing else tells it anything. For example, a moving head can point to the middle of the stage. Set the light, click the title of the card, such as **Position**, and choose **Use as default**.

### Effects

An effect brings movement into the light.

1. Select the lights. If none are selected, the effect uses all of them.
2. Click **New effect** in the palette.
3. Click one. It runs at once.

![The list of ready-made effects for brightness, colour and movement](pictures/en/effect.webp)

| Kind | Effects |
|---|---|
| **Brightness** | **Wave**, **Breathe**, **Beat flash**, **Running light**, **Back and forth**, **Twinkle**, **My own curve** |
| **Colour** | **Rainbow**, **Colour fade**, **Colour chase**, **Drops**, **Fire** |
| **Movement** | **Circle**, **Figure eight**, **Sweep**, **Nod**, **My own path** |

An effect is a preset, so it is in the palette now. In its tab you can change it:

- **Speed**: in seconds with **By time**, or in step with the music with **On the beat**.
- **Lights**: which lights take part, and in which order it runs over them.
- **Offset, first to last**: how far the lights are apart. At 0 % all of them do the same.
- **Look**: colours, size and other things, depending on the effect.

A light also needs brightness. If you see no effect, tick **Turn the lights on**, or switch on a preset with brightness.

**Add another effect** puts a second one into the same preset, such as a colour chase on top of a circle. **Save as template** keeps an effect with its settings, so that you can use it for other lights in this show.

### Drawing your own curves and paths

**My own curve** lets you draw how the brightness goes up and down. **My own path** lets you draw where the beams go. You can change the shape of many other effects too.

- Drag a point to move it.
- Drag the line to add a point.
- Double-click a point to remove it.
- **Ready-made** has shapes to start from.

![The drawing of a brightness curve with its points](pictures/en/curve.webp)

### Sequences

A sequence plays presets one after the other. Use it for a chase, or for a slow change between several colours.

1. Click **New sequence** in the palette.
2. Drag presets from the palette into the list of steps.
3. Set how long each step holds, and how long the fade to the next one takes. **On the beat** follows the music instead.
4. Choose the order: forwards, backwards, there and back, or random.

You can also set lights by hand and click **Add what is set by hand**. Each step can have times of its own. If you remove the tick at **Repeat until stopped**, the sequence stops after as many rounds as you say.

![A sequence with three steps, its times and its order](pictures/en/sequence.webp)

### Programs and commands

Many lights have programs of their own, such as a built-in colour change. If Lichtpult knows them, you find them under **Programs and settings** in the Design tab. The stage on the screen cannot show them, because only the light knows what they look like.

Choose a program from the list. Some have a slider below, for example for their speed. **Off** ends the program. You can save a program in a preset, just like a colour.

In some lights, other channels change their job while a program runs. The dimmer may set the speed of the program then, for example. If Lichtpult knows this about your light, it takes care of it. With these lights, **Blackout** also ends the program, so that they really go dark.

**Commands** has things like a reset. Choose one and click **Send**.

Some older moving heads have a lamp that must be switched on. **Lights > Lamps on** and **Lights > Lamps off** do this. Under **Connections**, you can choose that it happens by itself when the lights are connected and when Lichtpult quits.

### Presets from another show

**File > Take presets from another show…** opens another show, even one with different lights. Tick the presets you want, and choose which of your lights takes the part of which other light.

## Playing the show

### Pages, buttons and cues

In the tab **Live**, you play the show from **pages**. A page has buttons, faders and, if you like, a list of cues. You can make one page for each band, for example.

Behind each button is a **cue**. A cue is one or more presets, together with their fade times. So one button can switch on a colour, a position and an effect together.

### Building a page

Click **Edit page**. The page now shows a grid, and you can change everything on it.

- Drag a preset from the palette onto the page to make a button.
- Drag a preset onto a button to add it to that cue.
- Drag a button to move it, and pull its corner to change its size.
- **New button** makes a button from everything that is on now: presets from the palette and values set by hand.
- **New frame** draws a frame with a title around buttons, so that the page stays tidy.
- **New page** makes another page.

Click a button to change it on the right. Click **Done** when you are finished.

![A page being edited, with the settings of one button on the right](pictures/en/edit-page.webp)

The most useful settings of a button:

| Setting | What it does |
|---|---|
| **Fade in**, **Fade out** | How long the light takes to come and to go |
| **Button**, **Fader** | A fader lets you set the brightness of the cue as you like |
| **On only while held** | The light is on as long as you press, good for flashes |
| **Priority** | If two cues want the same light, the higher number wins |
| **Goes on when the show opens** | For a basic light that should always be there |
| **Lit briefly when the show closes** | Moving heads stay where this cue puts them, before all goes dark |
| **Not while Lichtpult is locked** | For buttons that not everybody should press |

### Buttons that touch

Buttons that touch replace each other. If you switch one on, the other one goes off, with a smooth fade. Put your colours side by side, and only one of them can be on.

Buttons with a gap between them do not affect each other. They can be on together.

Tick **Always keep one of them on** if the last one should not be switched off by a second click.

### Sliders for a running cue

A cue can have sliders, for example for its speed, its brightness or its hue. In **Edit page**, click the button, then **Add slider**. The slider appears below the page. A frame can have sliders for all its buttons, and a page can have sliders for all cues in its list.

Click the number above a slider to put it back to its start.

### The list of cues

For a play or a concert with a fixed order, use a **cuelist**. You go through it step by step with one key.

1. Click **Edit page**.
2. Click **New list cue** for each step, or drag presets into the list.
3. Give each cue a name, such as "Scene 2, evening".
4. Set the time under **Fade**.
5. Click **Done**.

![A page with a list of cues and the buttons Back, Go, Pause and Stop](pictures/en/cuelist.webp)

**Go** starts the next cue, and **Back** goes one step back. In the Live tab, the Space key does the same as **Go**.

- **Move on by itself** lets a cue go on after a time you set under **Hold**.
- **Skip this cue** leaves one out without deleting it.
- **Pause** stops the clock of the list. **Resume** goes on.
- With the slider under the buttons, you can fade to the next cue by hand.

If the list is long, select several cues and click **Put in a group**. The group has a name, and you can close it. The cues play in the same order as before.

### Fades

The small curve next to a fade time sets how the light fades: evenly, slowly at first, in steps, or the way you draw it. If you point to several lights in there, some of them can fade differently.

### Blackout, Freeze and Try out

**Blackout** dims everything to zero. Click it again and the light comes back. In the Live tab you can press `B`.

**Freeze** holds the light as it is, whatever you do. This helps when you want to change buttons without anyone seeing it.

**Try out** is for preparing the next look during the show. The real lights stay as they are, and only the picture on the screen changes. Then click **Show on lights** to use what you made, or **Drop changes** to forget it.

### Playing from the keyboard

In the Live tab, `Space` goes to the next cue in the list. The arrow keys pick a button, and `Space` then presses it. `Esc` lets go of it.

If you picked a fader, type a value: `5` is 50 %, `55` is 55 %, and `05` is 5 %. All keys are under [Keyboard shortcuts](#keyboard-shortcuts).

You can also give a key to any cue. See [Keys for cues](#keys-for-cues).

### More than one page or screen

**View > New window with a Live page** opens another page in a window of its own, for example on a second screen. All pages you can see play at the same time. Pages in no window rest until you show them again.

**View > Two Live pages side by side** splits the window. You can have up to four.

**View > Preview in a window of its own** shows the stage there. **View > Full screen on or off** uses the whole screen.

### Locking

Click **Lock** at the top so that nobody changes the show by accident. The buttons still work. You can set a password, or leave it empty. **Allow only the Live page** also hides the Design tab and the palette. This is good when guests or younger pupils press the buttons.

To unlock, click the same symbol again. **File > Remove the password** does away with the password for good. If you forget the password, quit Lichtpult and delete the file `lock.json` in its settings folder:

- Linux: `.local/share/Lichtpult` in your home folder. It is hidden, and `Ctrl+H` shows hidden folders in most file managers. The Flatpak keeps its settings in a folder of its own, under `.var/app/app.lichtpult.Lichtpult`.
- macOS: `Library/Application Support/Lichtpult` in your home folder.
- Windows: `%APPDATA%\Lichtpult`, or the folder `Data` of the portable version.

The lock protects against slips and curious hands. It does not stop someone who can use your account.

### After a restart

If the computer stops in the middle of a show, open the show again. Lichtpult asks if it should bring back what was on. Click **Bring it back**. **Always** does this each time without asking. **View > Always bring back what was on, yes or no** changes this later.

## Controllers, music and other programs

### A MIDI controller

A MIDI controller is a box with buttons, faders or knobs. Plug it in, and Lichtpult finds it by itself.

1. Right-click a cue, a page, the master or a button like **Blackout**.
2. Choose **Assign MIDI or key**.
3. Press the button or move the fader on your controller.

Buttons with lights and faders with motors follow the show, if your controller has them.

**File > MIDI and keys** lists all your assignments. **Add** offers jobs that have no button in the window, such as **Next page**, **Tap the beat** or faders for the selected lights. **Options** next to an assignment is for special cases, such as a fader that works upside down.

![The window MIDI and keys with several assignments](pictures/en/midi.webp)

### Keys for cues

You can use the keys of the computer in the same way. Choose **Assign MIDI or key** and press a key. In **MIDI and keys** you can set how it works: **On and off**, **While held**, **On only** or **Off only**.

Keys with Ctrl or Cmd, the arrow keys, `Esc`, `Tab`, `Delete` and `Backspace` have jobs already and cannot be used.

### A Shift button

A Shift button gives every other button a second job. In **MIDI and keys**, choose **Add > Shift button** and press the button you want to use. From now on, hold it while you assign a control. That control now does one thing alone and another one with Shift.

### Coloured buttons

Some controllers, such as a Launchpad, have buttons in many colours. Click **Options** next to the assignment and tick **Own colours for this button**. Then choose the number for on and for off. The manual of the controller lists which number is which colour.

### Control sets

With control sets, the same buttons can do something else for another song or another person. Click **Control sets** in **MIDI and keys** and choose **New control set**. Choose the set you want from the list. A button can also switch to the next set.

**Save as a file…** keeps a set for another show or another computer.

### Ableton Link

Ableton Link shares the tempo between music programs in the same network. Many programs and apps have it.

1. Start the music program and switch on Link there. In Ableton Live, click **Link** at the top left.
2. In Lichtpult, open **Connections** and tick **Follow Ableton Link**.

All effects and sequences that run **On the beat** now follow the music. With **Start and stop the cuelist with the music**, the cuelist on show also starts and stops with the song. In Ableton Live, switch on **Start Stop Sync** for this.

### Tempo from a MIDI clock

Drum machines, keyboards and many music programs can send their tempo as MIDI clock. Open **File > MIDI and keys** and tick **Take the tempo from MIDI clock**. Everything that runs **On the beat** then follows this device.

### Songs and films with time code

Time code tells other programs where a song or film is, down to a fraction of a second. If your music or video program can send MIDI time code, a cuelist can follow it. Look for "MTC" in its MIDI settings. Ableton Live cannot send it, so use clips there.

1. In the other program, send MIDI time code to **Lichtpult Input**. On Windows, use a virtual MIDI cable, a small extra program.
2. In Lichtpult, open **File > MIDI and keys** and tick **Let cuelists follow MIDI time code**. While the song plays, you see its time there.
3. Click **Edit page**, choose a cue in the list and tick **At time code**.
4. Type the time, such as 0:01:23.5. Or play the song and click **Now** at the right moment.

When the song gets to that time, the cue goes on. If you jump to another place in the song, Lichtpult goes to the cue that belongs there. If the song stops, the light stays as it is. You can still use **Go** in between: the next cue with a time takes over again.

### Clips for Ableton Live

Lichtpult can make a clip for each cue. You put these clips into your Live set, and the lights follow the song.

1. In **MIDI and keys**, click **Make clips**.
2. In Ableton Live, find them in the User Library, in the folder **Lichtpult**.
3. Drag them into your set.
4. Send their track to **Lichtpult Input**, channel 16.

A cue stays on as long as its clip plays. After you add cues, click **Update clips**.

On Windows, you also need a program that makes a virtual MIDI cable.

### VirtualDJ

1. In Lichtpult, open **Connections** and tick **Let VirtualDJ set the beat and switch cues**.
2. In the settings of VirtualDJ, search for `os2l` and choose **Yes**.

The effects now follow the beat of the music. To switch a cue from a pad, give the pad this action, with the name of your cue: `os2l_button 'Blue'`.

### A lighting desk

The faders and buttons of a lighting desk can control your cues. Connect the desk over the network or with a USB interface that can receive DMX. In **Connections**, choose the way under **DMX input**, set the universe and click **Listen**. Then right-click a cue, choose **Assign MIDI or key** and move something on the desk.

### OSC

Programs that speak OSC can control Lichtpult, but only if they run on the same computer. The address for a cue looks like this, with the names of your page and your cue:

```
/live/Main_Page/cue/Red_Backlight/activate
```

You find the port under **Connections**, at **Remote control**.

### The assistant

![The assistant beside the stage, asking before it switches on a cue](pictures/en/assistant.webp)

The assistant is a chat with an AI beside your stage. It can see where your lights hang and what they can do. Ask it for "a warm light on the singer", or ask what a cue does. You do not need it for anything: without a service, Lichtpult sends nothing to any AI.

To open it, click **Assistant** at the top right. The first time, you choose who answers:

- **With a key of your own:** Claude, ChatGPT, Gemini, Mistral, OpenRouter or **Another service**. You get the key on the website of the service. Most charge for what you use, separately from a subscription to their chat app. Paste the key and click **Connect**.
- **On this computer:** the free programs Ollama and LM Studio. Nothing leaves the computer, but it has to be a strong one. Choose a model that can use tools, and give it a large context in the settings of the program, 32,000 or more. Otherwise it forgets half of what it needs.
- **With an assistant you use already:** Claude Code, Codex and others. They use their own login and are made for programmers. Some can also read files on your computer.

What you write goes to the service you choose, together with what the assistant looks up in your show, such as the names of lights and cues. At school or at work, ask first whether you may use it.

If you select lights first, you can say "these lights". Press Enter to send, and Shift+Enter for a new line.

**When it asks:**

At the top of the chat you choose how much it may do:

| Choice | What it means |
|---|---|
| **Ask before every change** | Nothing changes without your yes. This is how it starts |
| **Ask only when it matters** | It asks before it deletes something or changes something for all lights |
| **Never ask** | Everything it does is on the lights at once. Better not during a show |

**Allow** does this one thing, and **Don't allow** leaves it. **Allow all** counts until the answer is finished. **Stop answer** ends it at once. You can undo changes to the show like your own.

**Another model or service:**

Above that is the list of models. Larger ones are often better, but slower and more expensive. At the end of the list, **Change service…** adds another service. **Disconnect** removes one there, together with its key.

**New chat** forgets what was said and starts again. Do this when you begin with something else: a long chat costs more, and the answers get worse.

An AI makes mistakes. Use **Try out** if you want to see its ideas before the audience does.

Your key is kept with the passwords of the computer, not in the show. On Linux this needs the program `secret-tool`, from the package `libsecret-tools`. Without it, Lichtpult asks for the key again after each start. While Lichtpult is locked, the assistant is closed.

### AI programs outside Lichtpult

An AI assistant outside Lichtpult can also work with the open show, if it can use MCP. This is a common way for assistants to work with programs. The address for it is under **Connections**, at **Remote control**. It does not ask in Lichtpult before it changes something.

Remove the tick at **AI may change the lights** if no AI should change anything. This also counts for the assistant in Lichtpult.

## Coming from Lightkey

Open your Lightkey project with **File > Open…**, or drop it on the window. Lights, places, the stage, presets, sequences, cues, cuelists, MIDI controls and keyboard shortcuts come along. Lichtpult saves the show as a file of its own. Your Lightkey project is never changed.

If something works differently or is not possible yet, the symbol **Import notes** appears at the top. Read these notes before you use the show.

Then check these things:

1. Connect the outputs again under **Connections**.
2. Try each page with the real lights.
3. Move each fader and knob on your controller once.

These things are new:

- Lichtpult also runs on Linux and Windows.
- It reads GDTF files from makers, and reads and writes stage plans as MVR files.
- An assistant in the window helps with the show, if you connect an AI service. Other AI programs can work with the open show too.

These things are missing at the moment: the Stage-Profi interface, and RDM for setting up lights from the computer.

## When something does not work

### The first things to check

Most problems have one of four causes: the power, the cable, the address or the mode. Check these first. Then try one light alone, with a short cable straight from the interface.

### Common problems

| What you see | Possible cause | What to do |
|---|---|---|
| All lights stay dark, on the screen too | Blackout is on, or the master is down | Switch off **Blackout** and pull **Master** up |
| All lights stay dark, but the screen shows light | No output is connected, or **Freeze** or **Try out** is on | Look at the top left, below the name of the show. If it says **No output**, open **Connections**. Switch off **Freeze** and **Try out** |
| One light stays dark | Wrong address, or no signal | Compare the address on the light with the Patch tab. Check the cable. Look if the light is out of use |
| A light has a colour, but stays dark | It has no brightness | Pull up its **Dimmer**, or add a preset with brightness to the cue |
| The colours are wrong, or the light flashes or turns by itself | Wrong mode | Set the same mode on the light and in the Patch tab |
| All lights after a certain one do nothing | A broken cable, or the light before them has no power | Change the cable, and check the light where the problem starts |
| Lights flicker or jump | No terminator, a bad cable, or a simple USB cable on a busy computer | Put a terminator on the last light. Change cables. Close other programs, or use an interface with a processor of its own |
| A moving head goes the wrong way | It hangs the other way round | Use **Turn left** and **Turn right** in the Patch tab, or tick **Reverse pan** there |
| The assistant does not answer | No internet, a wrong key, or no credit left at the service | Read the message in the chat. Check the key under **Change service…**, and your account on the website of the service |
| A light ignores a button | It is set by hand, or a cue with a higher priority is on | Click **Clear**, then look at **Priority** |

### The USB interface is not found

- Unplug it and plug it in again. Then close the window **Connections** and open it again.
- Try another USB socket or another cable. Some USB cables only charge.
- On Linux with the AppImage or Flatpak, set up [USB access](#usb-access-for-appimage-and-flatpak). Without it, the interface is not found or cannot be opened.
- Quit other programs for lights. Only one program can use the interface.

### The interface is connected, but nothing happens

Many interfaces look the same to the computer. So Lichtpult can only guess which kind you have, and the guess can be wrong. Disconnect it, choose another kind and connect it again.

| Your interface | Choose |
|---|---|
| Enttec DMX USB Pro, DMXking with one output | **DMX USB Pro and compatibles** |
| DMXking with two outputs | **DMXking with two outputs** |
| Enttec Open DMX USB and cheap cables | **Open DMX and simple cables** |
| Eurolite USB-DMX512 PRO, also the MK2 and the cable | **Eurolite USB-DMX512 PRO** |

> **Careful:** The Eurolite MK2 is easily taken for a simple cable. If you have a black Eurolite box and the lights stay dark, choose **Eurolite USB-DMX512 PRO**.

### Lights over the network do nothing

- The computer and the network box must be in the same network. Check the address of the box under **Connections**.
- Art-Net boxes count universes in different ways. Some begin with 0 and some with 1. If nothing arrives, try the next number on the box.
- A firewall on the computer can block the signal.

### See what goes out

**View > DMX monitor** shows the number on every channel. Point at a channel to see which light it belongs to. **Only the selected lights** shows your selected lights by name.

If the numbers change there but the light does nothing, the problem is between the computer and the light. If the numbers do not change, the problem is in the show.

### See what comes in

If a controller or another program does not do what you expect, open **View > Control log**. It lists every message that comes in, and what Lichtpult did with it. If nothing appears when you press a button, the message does not reach Lichtpult. If you see "nothing is assigned to this", assign it. **Show** takes you to the assignment.

![The control log with messages from a controller](pictures/en/control-log.webp)

## Keyboard shortcuts

On a Mac, press Cmd instead of Ctrl. Only `Ctrl+Tab` is the same on all computers.

### Show and window

| Keys | What they do |
|---|---|
| `Ctrl+Shift+N` | New show |
| `Ctrl+O` | Open a show |
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` | Save as another file |
| `Ctrl+D` | **Design** |
| `Ctrl+L` | **Live** |
| `Ctrl+T` | **Patch** |
| `Ctrl+,` | **Connections** |
| `Ctrl+Shift+M` | **MIDI and keys** |
| `Ctrl+Shift+L` | New window with a Live page |
| `Ctrl+I` | Show or hide the assistant |
| `Ctrl+W` | Close this window |
| `Ctrl+F`, or `F11` | Full screen on or off |
| `Ctrl+Q` | Quit |

### Editing

| Keys | What they do |
|---|---|
| `Ctrl+Z` | Undo |
| `Ctrl+Shift+Z` | Redo |
| `Ctrl+C` | Copy the values of a light |
| `Ctrl+V` | Paste them to the selected lights |
| `Ctrl+E` | Edit page on or off |
| `Ctrl+N` | New button |
| `Ctrl+Shift+D` | Duplicate |
| `Delete` | Delete what is selected, in Patch and while you edit a page |
| Arrow keys | Move what is selected, in Patch and while you edit a page |

### Lights

| Keys | What they do |
|---|---|
| `Ctrl+A` | Select all lights |
| `Ctrl+Shift+A` | Select all lights of this type |
| `Esc` | Select none |
| Letters and digits | Select lights by name, in Design and Patch |
| Arrow keys | Go to the next light in this direction, in Design |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Next or previous light by name |
| `Ctrl+P` | Save as preset |
| `Ctrl+G` | Group lights |
| `Ctrl+Shift+G` | Ungroup lights |
| `Ctrl+Backspace` | Clear values set by hand |
| `Ctrl+B` | Try out without the lights |

### Playing, in the Live tab

| Keys | What they do |
|---|---|
| `Space` | Next cue in the list, or press the button you picked |
| `Shift+Space` | Previous cue in the list |
| Arrow keys | Pick a button |
| `+` and `-` | Move the fader you picked. With `Alt`, in small steps |
| Digits | Type a value for a fader or slider |
| `Enter` | Go through the sliders |
| `T` | Tap the tempo |
| `B` | Blackout on or off |
| `Esc` | Let go of the button or slider |

## Words

| Word | What it means |
|---|---|
| Address | The number of the first channel a light listens to |
| Art-Net, sACN | Two ways to send DMX over a network |
| Channel | One of the 512 numbers in a universe |
| Chase | Light that runs from lamp to lamp |
| Cue | One or more presets with fade times, played with a button or from a list |
| Cuelist | Cues in a fixed order |
| DMX | The language between the computer and stage lights |
| Effect | A look that moves or changes by itself |
| GDTF | A file that describes a model of light, often made by its maker |
| Gobo | A pattern in the beam |
| Interface | The box between the computer and the DMX cable |
| Master | The fader that dims everything |
| MIDI | The language of music controllers and keyboards |
| Mode | How many channels a light uses, and for what |
| Moving head | A light that can turn its beam in all directions |
| MVR | A file with a stage plan and its lights |
| Pan, tilt | Turning a moving head sideways, and up and down |
| PAR | A simple round spotlight |
| Patch | The list of lights with their addresses |
| Preset | A saved look, or a part of one |
| Service | In the assistant: the company or program whose AI answers |
| Terminator | A plug for the end of the DMX chain |
| Time code | The exact time in a song or film, sent to other programs |
| Truss | The metal frame that lights hang on |
| Universe | A set of 512 channels |
