use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use lichtpult_core::{Engine, Show};
use lichtpult_live::{mcp, osc, BoxedOutput, Live};
use lichtpult_output::{Connection, Device, Inputs, Source, Wire};
use std::{
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

#[derive(Parser)]
#[command(name = "lichtpult", version, about = "Open lighting control")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show what is in a project: patch, positions, cues, import warnings
    Inspect { file: PathBuf },
    /// Convert a Lightkey project or stage plan to Lichtpult JSON, or any show to a stage plan if the output ends in .mvr
    Convert { file: PathBuf, output: PathBuf },
    /// Bring a show up to date with a newer stage plan (MVR). Without an output it only lists what is different
    Update {
        show: PathBuf,
        plan: PathBuf,
        output: Option<PathBuf>,
        /// Also remove what the plan no longer has
        #[arg(long)]
        remove: bool,
    },
    /// Write the list of lights with their addresses as a PDF to print
    Lights { file: PathBuf, output: PathBuf },
    /// List USB serial ports
    Ports,
    /// Look for Philips Hue Bridges in the local network
    FindHue,
    /// Link a Hue Bridge by its address. Someone has to press its button
    LinkHue { address: String },
    /// Print the DMX of a cue (name or id) at given times as JSON, without sending it
    Render {
        file: PathBuf,
        #[arg(long)]
        cue: String,
        #[arg(long, value_delimiter = ',', default_value = "0")]
        at: Vec<f64>,
        /// Fade time; the cue's own if omitted
        #[arg(long)]
        fade: Option<f64>,
    },
    /// Download the Open Fixture Library, so shows can use its light types
    GetLights,
    /// Add light types from files: GDTF, MVR, Open Fixture Library or zip
    AddLights {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Run a show without a window, controlled by OSC and AI. Ends with Ctrl-C
    Serve {
        file: PathBuf,
        #[command(flatten)]
        outputs: Outputs,
        #[command(flatten)]
        inputs: DmxInputs,
        /// Also control the Philips Hue lights of the show, through the bridges linked before
        #[arg(long)]
        hue: bool,
        /// Address for OSC; 0.0.0.0 accepts it from the network
        #[arg(long, default_value = "127.0.0.1")]
        listen: std::net::IpAddr,
        #[arg(long, default_value_t = osc::PORT)]
        osc_port: u16,
        #[arg(long, default_value_t = mcp::PORT)]
        ai_port: u16,
        /// AI may look, but not change anything
        #[arg(long)]
        ai_read_only: bool,
    },
    /// Play cues. Prints DMX unless an output is given
    Play(Play),
}

#[derive(Args)]
struct Play {
    file: PathBuf,
    /// Cue name; repeat to run several at once
    #[arg(long = "cue", required = true)]
    cues: Vec<String>,
    /// Stop after this many seconds
    #[arg(long, default_value_t = 5.0)]
    seconds: f64,
    #[arg(long, default_value_t = 1.0)]
    master: f64,
    #[arg(long, default_value_t = 120.0)]
    bpm: f64,
    #[command(flatten)]
    outputs: Outputs,
}

#[derive(Args)]
struct Outputs {
    /// Send Art-Net to this address
    #[arg(long)]
    artnet: Option<Ipv4Addr>,
    /// Send sACN to this address
    #[arg(long)]
    sacn: Option<Ipv4Addr>,
    /// Send sACN multicast
    #[arg(long, conflicts_with = "sacn")]
    sacn_multicast: bool,
    /// Send ESP Net to this address
    #[arg(long)]
    espnet: Option<Ipv4Addr>,
    /// Send to the Open Lighting Architecture on this computer
    #[arg(long)]
    ola: bool,
    /// Serial port of an Enttec DMX USB Pro compatible interface
    #[arg(long)]
    enttec: Option<String>,
    /// Serial port of an Open DMX interface or a simple cable
    #[arg(long, conflicts_with = "enttec")]
    open_dmx: Option<String>,
    /// Serial port of a Eurolite USB-DMX512 PRO
    #[arg(long, conflicts_with_all = ["enttec", "open_dmx"])]
    eurolite: Option<String>,
    /// Universe sent to the USB interface
    #[arg(long, alias = "enttec-universe", default_value_t = 1)]
    usb_universe: u16,
}

#[derive(Args)]
struct DmxInputs {
    /// Listen to this Art-Net universe; repeat for several
    #[arg(long, value_name = "UNIVERSE")]
    artnet_in: Vec<u16>,
    /// Listen to this sACN universe; repeat for several
    #[arg(long, value_name = "UNIVERSE", value_parser = clap::value_parser!(u16).range(1..=63999))]
    sacn_in: Vec<u16>,
    /// Listen to this ESP Net universe; repeat for several
    #[arg(long, value_name = "UNIVERSE")]
    espnet_in: Vec<u8>,
    /// Listen to a DMX USB Pro compatible interface at this serial port, as universe 1
    #[arg(long, value_name = "PORT")]
    usb_in: Option<String>,
}

impl DmxInputs {
    fn sources(&self) -> Vec<Source> {
        let mut all: Vec<Source> = self.artnet_in.iter().map(|u| Source::ArtNet { universe: *u }).collect();
        all.extend(self.sacn_in.iter().map(|u| Source::Sacn { universe: *u }));
        all.extend(self.espnet_in.iter().map(|u| Source::EspNet { universe: (*u).into() }));
        all.extend(self.usb_in.iter().map(|p| Source::Usb { port: p.clone(), universe: 1 }));
        all
    }
}

impl Outputs {
    fn open(&self, show: &Show) -> Result<Vec<(String, BoxedOutput)>> {
        let mut wires: Vec<Wire> = vec![];
        wires.extend(self.artnet.map(|address| Wire::ArtNet { address }));
        if self.sacn.is_some() || self.sacn_multicast {
            wires.push(Wire::Sacn { address: self.sacn, priority: show.universes.first().map_or(100, |u| u.priority) });
        }
        wires.extend(self.espnet.map(|a| Wire::EspNet { address: Some(a) }));
        if self.ola {
            wires.push(Wire::Ola { address: None });
        }
        for (port, device) in [(&self.enttec, Device::Pro), (&self.open_dmx, Device::Open), (&self.eurolite, Device::Eurolite)] {
            wires.extend(port.as_ref().map(|p| Wire::Usb { port: p.clone(), device, universe: self.usb_universe }));
        }
        wires.iter().map(|w| {
            let c = Connection::start(w);
            c.ready().map_err(|e| anyhow::anyhow!("{}: {e}", w.name()))?;
            Ok((w.name(), Box::new(c) as BoxedOutput))
        }).collect()
    }
}

fn load(path: &Path) -> Result<(Show, Vec<String>)> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    if path.extension().is_some_and(|e| e == "json") {
        return Ok((serde_json::from_slice(&bytes)?, vec![]));
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mvr")) {
        return lichtpult_ofl::stage(&name, &bytes).map_err(|e| anyhow::anyhow!(e));
    }
    let i = lichtpult_lightkey::import(&name, &bytes)?;
    Ok((i.show, i.warnings))
}

fn inspect(show: &Show, warnings: &[String]) {
    println!("{}: {} fixtures, {} universes, {} presets, {} cues\n",
        show.name, show.fixtures.len(), show.universes.len(), show.presets.len(), show.cues.len());
    println!("{:<6} {:<34} {:>8} {:>4}  position", "name", "fixture", "address", "ch");
    for f in &show.fixtures {
        let model = show.profiles.get(&f.profile)
            .map_or("?".into(), |p| format!("{} {}", p.manufacturer, p.name));
        let pos = f.placement.as_ref().map_or("not placed".into(), |p| {
            format!("x {:.0}, y {:.0}, home {:.0}°", p.x, p.y, p.home_deg)
        });
        println!("{:<6} {:<34} {:>8} {:>4}  {}", f.name, model,
            if f.hue.is_some() { "Hue".into() } else { format!("{}.{:03}", f.universe, f.address + 1) }, show.footprint(f), pos);
    }
    for page in &show.pages {
        println!("\nPage \"{}\"", page.name);
        for (kind, ids) in [("buttons", &page.cues), ("cuelist", &page.cuelist)] {
            let names: Vec<_> = ids.iter().filter_map(|i| show.cues.get(i)).map(|c| c.name.as_str()).collect();
            if !names.is_empty() {
                println!("  {kind}: {}", names.join(", "));
            }
        }
    }
    for (title, list) in [("Patch problems", show.patch_problems()), ("Import warnings", warnings.to_vec())] {
        if !list.is_empty() {
            println!("\n{title}:");
            list.iter().for_each(|w| println!("  - {w}"));
        }
    }
}

fn play(a: Play) -> Result<()> {
    let (show, _) = load(&a.file)?;
    let show = Arc::new(show);
    let mut ids = vec![];
    for name in &a.cues {
        let hits: Vec<_> = show.cues.values().filter(|c| c.name.eq_ignore_ascii_case(name)).collect();
        match hits[..] {
            [] => bail!("no cue named \"{name}\"; see `lichtpult inspect`"),
            [c] => ids.push(c.id),
            _ => {
                eprintln!("{} cues are named \"{name}\", using the first", hits.len());
                ids.push(hits[0].id);
            }
        }
    }
    let mut outputs = a.outputs.open(&show)?;

    let mut engine = Engine::new(show);
    engine.master = a.master.clamp(0.0, 1.0);
    engine.bpm = a.bpm;
    ids.iter().for_each(|id| { engine.activate(*id, 0.0, None); });

    let mut told: Vec<Option<String>> = vec![None; outputs.len()];
    let period = Duration::from_millis(25);
    let start = Instant::now();
    let mut next = start;
    let mut printed = -1.0;
    while start.elapsed().as_secs_f64() < a.seconds {
        let now = start.elapsed().as_secs_f64();
        let mut frame = engine.tick(now);
        frame.retain(|u, _| !lichtpult_core::smart::inside(*u));
        for (u, dmx) in &frame {
            for (i, (name, o)) in outputs.iter_mut().enumerate() {
                // They come back by themselves, so a pulled cable is only worth a word.
                let problem = o.send(*u, dmx).err().map(|e| e.to_string());
                if problem != told[i] {
                    eprintln!("{name}: {}", problem.as_deref().unwrap_or("works again"));
                    told[i] = problem;
                }
            }
        }
        if outputs.is_empty() && now - printed >= 0.5 {
            printed = now;
            println!("t={now:.1}s");
            for (u, dmx) in &frame {
                for (row, c) in dmx.chunks(32).enumerate().filter(|(_, c)| c.iter().any(|v| *v > 0)) {
                    let vals: Vec<_> = c.iter().map(|v| format!("{v:3}")).collect();
                    println!("  u{u} {:>3}: {}", row * 32 + 1, vals.join(" "));
                }
            }
        }
        next += period;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    // Leave the rig dark rather than holding the last look.
    for u in engine.show().universes.iter().map(|u| u.number) {
        for (_, o) in &mut outputs {
            let _ = o.send(u, &[0; 512]);
        }
    }
    Ok(())
}

/// The same links as in the app.
fn hue_file() -> Result<PathBuf> {
    let lights = lichtpult_live::library::folder().context("cannot tell where the links to Hue Bridges are kept")?;
    Ok(lights.with_file_name("hue.json"))
}

fn main() -> Result<()> {
    lichtpult_live::library::take_over();
    match Cli::parse().cmd {
        Cmd::FindHue => {
            let all = lichtpult_hue::find::find(Duration::from_secs(3))?;
            if all.is_empty() {
                println!("No Hue Bridge found.");
            }
            for a in all {
                match lichtpult_hue::api::Bridge::about(&a.to_string()) {
                    Ok(b) => println!("{a}  {}", b.name),
                    Err(e) => println!("{a}  {e}"),
                }
            }
        }
        Cmd::LinkHue { address } => {
            use lichtpult_hue::{Job, Step};
            let job = Job::link(address);
            let mut asked = false;
            loop {
                match job.step() {
                    Step::Press(b) if !asked => {
                        println!("Now press the round button on the Hue Bridge ({}).", b.name);
                        asked = true;
                    }
                    Step::Linked(link) => {
                        let file = hue_file()?;
                        let mut links = lichtpult_hue::read_links(&file);
                        links.retain(|l| l.id != link.id);
                        println!("Linked {link:?}");
                        links.push(link);
                        lichtpult_hue::write_links(&file, &links)?;
                        return Ok(());
                    }
                    Step::Failed(e) => bail!(e),
                    _ => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        }
        Cmd::AddLights { files } => {
            let mut library = lichtpult_live::library::Library::open(&lichtpult_live::library::folder().context("cannot tell where to keep the light types")?);
            for f in files {
                let bytes = std::fs::read(&f).with_context(|| format!("cannot read {}", f.display()))?;
                let found = lichtpult_ofl::read(&bytes).map_err(|e| anyhow::anyhow!("{}: {e}", f.display()))?;
                found.problems.iter().for_each(|p| println!("Left out {p}"));
                for p in &found.types {
                    println!("{} {}", p.manufacturer, p.name);
                    for i in 0..p.modes.len() {
                        println!("  {}", p.mode_label(i));
                    }
                    p.comments.iter().for_each(|c| println!("  {c}"));
                }
                let n = library.add(found.types).map_err(|e| anyhow::anyhow!(e))?;
                println!("{n} new in the library");
            }
        }
        Cmd::GetLights => {
            use lichtpult_live::{download, library};
            let dir = library::folder().context("cannot tell where to keep the light types")?;
            let (live, _) = Live::start(Arc::new(Show::default()));
            live.open_library(&dir);
            let d = download::Download::start(live, download::URL);
            loop {
                match d.state() {
                    download::State::Loading(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
                    download::State::Done(n) => {
                        println!("{n} lights are ready in {}", dir.display());
                        return Ok(());
                    }
                    download::State::Failed(e) => bail!(e),
                    download::State::Cancelled => return Ok(()),
                }
            }
        }
        Cmd::Serve { file, outputs, inputs, hue, listen, osc_port, ai_port, ai_read_only } => {
            let (show, _) = load(&file)?;
            let outs = outputs.open(&show)?;
            let (live, thread) = Live::start(Arc::new(show));
            live.share_beat(Box::new(lichtpult_link::Link::default()));
            if let Some(dir) = lichtpult_live::library::folder() {
                live.open_library(&dir);
            }
            if hue {
                let links = lichtpult_hue::read_links(&hue_file()?);
                if links.is_empty() {
                    bail!("no Hue Bridge is linked; see `lichtpult link-hue`");
                }
                links.iter().for_each(|l| println!("Controlling the lights of {l:?}"));
                live.set_bridges(links);
            } else if outs.is_empty() {
                println!("No output given, nothing is sent to lights.");
            }
            for (name, o) in outs {
                println!("Sending to {name}");
                live.add_output(name, o);
            }
            live.startup();
            println!("OSC on {}", osc::serve(live.clone(), (listen, osc_port).into()).context("cannot open the OSC port")?);
            // The AI interface has no password, so it never leaves this computer.
            let ai = mcp::serve(live.clone(), ([127, 0, 0, 1], ai_port).into(), Arc::new(AtomicBool::new(!ai_read_only)))
                .context("cannot open the AI port")?;
            let midi = lichtpult_live::midi::Midi::serve(live.clone());
            let m = midi.clone();
            let mut desks = Inputs::new(Arc::new(move |universe, values: &[u8]| m.dmx(universe, values)));
            desks.set(inputs.sources());
            desks.sources().iter().for_each(|s| println!("Listening to DMX from {}", s.name()));
            // Only listens if the show wants it.
            let _os2l = lichtpult_live::os2l::Os2l::serve(live.clone(), lichtpult_live::os2l::PORT);
            println!("AI (MCP) on http://{ai}/mcp");
            let l = live.clone();
            ctrlc::set_handler(move || l.stop())?;
            // Devices are looked for in the background.
            let mut known = vec![];
            while !thread.is_finished() {
                lichtpult_live::midi::idle(std::time::Duration::from_millis(300));
                let inputs = midi.status().inputs;
                if inputs != known {
                    println!("MIDI inputs: {}", inputs.join(", "));
                    known = inputs;
                }
            }
            thread.join().map_err(|_| anyhow::anyhow!("the engine stopped unexpectedly"))?;
        }
        Cmd::Inspect { file } => {
            let (show, warnings) = load(&file)?;
            inspect(&show, &warnings);
        }
        Cmd::Lights { file, output } => {
            if output.exists() {
                bail!("{} already exists", output.display());
            }
            std::fs::write(&output, load(&file)?.0.patch_sheet())?;
            println!("Wrote {}", output.display());
        }
        Cmd::Convert { file, output } => {
            if output.exists() {
                bail!("{} already exists", output.display());
            }
            let (show, warnings) = load(&file)?;
            if output.extension().is_some_and(|e| e.eq_ignore_ascii_case("mvr")) {
                let (bytes, notes) = lichtpult_ofl::mvr(&show).map_err(|e| anyhow::anyhow!(e))?;
                std::fs::write(&output, bytes)?;
                println!("Wrote {}", output.display());
                notes.iter().for_each(|n| println!("{n}"));
                return Ok(());
            }
            std::fs::write(&output, serde_json::to_vec_pretty(&show)?)?;
            println!("Wrote {} ({} import warnings)", output.display(), warnings.len());
        }
        Cmd::Update { show, plan, output, remove } => {
            use lichtpult_ofl::What;
            if let Some(o) = output.as_ref().filter(|o| o.exists()) {
                bail!("{} already exists", o.display());
            }
            let (mut show, _) = load(&show)?;
            let update = lichtpult_ofl::compare(&show, &std::fs::read(&plan).with_context(|| format!("cannot read {}", plan.display()))?).map_err(|e| anyhow::anyhow!(e))?;
            if update.changes.is_empty() {
                println!("The show is up to date with this plan.");
            }
            for c in &update.changes {
                let what = match c.what {
                    What::New => "New light",
                    What::Address => "Address",
                    What::Type => "Type",
                    What::Place => "Place",
                    What::Name => "Name",
                    What::Stage => "Stage",
                    What::Gone => "Not in the plan",
                    What::GoneStage => "Stage, not in the plan",
                };
                println!("{what}: {}", c.text);
            }
            update.notes.iter().for_each(|n| println!("{n}"));
            if let Some(output) = output {
                let take = What::ALL.into_iter().filter(|w| remove || w.usual()).collect();
                update.apply(&mut show, &take).map_err(|e| anyhow::anyhow!(e))?.iter().for_each(|t| println!("{t}"));
                std::fs::write(&output, serde_json::to_vec_pretty(&show)?)?;
                println!("Wrote {}", output.display());
            }
        }
        Cmd::Ports => {
            let ports = lichtpult_output::serial_ports();
            if ports.is_empty() {
                println!("No USB serial ports found.");
            }
            ports.iter().for_each(|(p, d)| println!("{p}  {d}"));
        }
        Cmd::Render { file, cue, at, fade } => {
            let (show, _) = load(&file)?;
            let id = show.cues.values().find(|c| c.name.eq_ignore_ascii_case(&cue) || c.id.to_string() == cue).map(|c| c.id)
                .with_context(|| format!("no cue named \"{cue}\""))?;
            let mut engine = Engine::new(Arc::new(show));
            engine.activate(id, 0.0, fade);
            for t in at {
                let frame: std::collections::BTreeMap<_, _> =
                    engine.tick(t).into_iter().map(|(u, d)| (u, d.to_vec())).collect();
                println!("{}", serde_json::to_string(&frame)?);
            }
        }
        Cmd::Play(p) => play(p)?,
    }
    Ok(())
}
