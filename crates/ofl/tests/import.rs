//! Light types written for these tests, in the format of the library.

use lichtpult_core::{patch::NewLights, *};
use lichtpult_ofl::{import, is_light_type, read};
use std::{io::Write, sync::Arc};

fn par() -> String {
    r##"{
      "$schema": "https://example.org/fixture.json", "name": "Test Par", "manufacturerKey": "acme-lights", "categories": ["Color Changer"],
      "availableChannels": {
        "Dimmer": { "capability": { "type": "Intensity" } },
        "Red": { "capability": { "type": "ColorIntensity", "color": "Red" } },
        "Green": { "capability": { "type": "ColorIntensity", "color": "Green" } },
        "Blue": { "capability": { "type": "ColorIntensity", "color": "Blue" } },
        "Warm": { "capability": { "type": "ColorIntensity", "color": "Warm White" } },
        "Shutter": { "capabilities": [
          { "dmxRange": [0, 9], "type": "ShutterStrobe", "shutterEffect": "Closed" },
          { "dmxRange": [10, 19], "type": "ShutterStrobe", "shutterEffect": "Open" },
          { "dmxRange": [20, 200], "type": "ShutterStrobe", "shutterEffect": "Strobe", "speedStart": "1Hz", "speedEnd": "20Hz" },
          { "dmxRange": [201, 255], "type": "ShutterStrobe", "shutterEffect": "Strobe", "soundControlled": true } ] },
        "Program": { "defaultValue": 5, "capabilities": [
          { "dmxRange": [0, 9], "type": "NoFunction", "switchChannels": { "Extra": "Warm" } },
          { "dmxRange": [10, 255], "type": "Effect", "effectName": "Auto", "switchChannels": { "Extra": "Speed" } } ] },
        "Speed": { "capability": { "type": "EffectSpeed", "speedStart": "slow", "speedEnd": "fast" } }
      },
      "modes": [
        { "name": "8-channel", "channels": ["Dimmer", "Red", "Green", "Blue", "Shutter", "Program", "Extra", null] },
        { "name": "4-channel", "channels": ["Red", "Green", "Blue", "Speed"] }
      ] }"##.into()
}

const HEAD: &str = include_str!("files/spot.json");

const MATRIX: &str = include_str!("files/panel.json");

/// One light of this type at address 1, with these values, to DMX.
fn dmx(p: &Profile, mode: usize, set: &[(Prop, Value)]) -> Vec<u8> {
    let mut s = Show::default();
    let id = s.add_lights(NewLights { profile: p.clone(), mode, name: "L".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    let n = p.modes[mode].footprint as usize;
    let mut e = Engine::new(Arc::new(s));
    e.overrides.insert(id, FixtureLook { all: set.iter().cloned().collect(), ..Default::default() });
    e.tick(0.0)[&1][..n].to_vec()
}

#[test]
fn gobos_and_prisms_turn() {
    let p = import(include_bytes!("files/turner.json"), None).unwrap();
    assert!(!p.comments.as_deref().unwrap_or("").contains("Not controllable"), "{:?}", p.comments);
    let other = |s: &str| Prop::Other(s.into());
    let base = [(Prop::Gobo(1), state("2 Star")), (other("prismType1"), state("3-facet"))];
    let with = |more: &[(Prop, Value)]| dmx(&p, 0, &[&base[..], more].concat());
    // At rest nothing turns, with or without a gobo in the beam.
    assert_eq!(dmx(&p, 0, &[]), [49, 191, 49, 4, 128]);
    assert_eq!(with(&[]), [49, 191, 177, 132, 128]);
    let gobo = |mode: &str, k: &str, v: f64| with(&[(other("goboRotationMode2"), state(mode)), (other(k), Value::Num(v))])[1];
    assert_eq!(gobo("rotatingCW", "goboRotationSpeed2", 2.0), 128);
    assert_eq!(gobo("rotatingCCW", "goboRotationSpeed2", 2.0), 255);
    assert_eq!(gobo("indexed", "goboAngle2", 180.0), 63);
    let prism = |mode: &str, v: f64| with(&[(other("prismRotationMode1"), state(mode)), (other("prismRotationSpeed1"), Value::Num(v))])[4];
    assert_eq!((prism("rotatingCCW", 1.0), prism("rotatingCW", 1.0), prism("stopped", 0.0)), (0, 255, 128));
}

fn state(s: &str) -> Value {
    Value::State(s.into())
}

#[test]
fn par_with_a_shutter() {
    let p = import(par().as_bytes(), None).unwrap();
    assert_eq!((p.manufacturer.as_str(), p.name.as_str(), p.mode_label(0).as_str()), ("Acme Lights", "Test Par", "8-channel"));
    assert_eq!(p.id, import(par().as_bytes(), None).unwrap().id, "the same file gives the same type");
    // Dark but ready: shutter open, program off at its default.
    assert_eq!(dmx(&p, 0, &[]), [0, 255, 255, 255, 14, 5, 0, 0]);
    let on = [(Prop::Dimmer, Value::Num(1.0)), (Prop::Color, Value::Rgb([1.0, 0.0, 0.0])), (Prop::WarmWhite, Value::Num(1.0))];
    assert_eq!(dmx(&p, 0, &on), [255, 255, 0, 0, 14, 5, 255, 0], "the changing channel is warm white while the program is off");
    let strobe = [(Prop::Shutter, state("strobe")), (Prop::StrobeSpeed, Value::Num(20.0))];
    assert_eq!(dmx(&p, 0, &strobe)[4], 200);
    assert_eq!(dmx(&p, 0, &[(Prop::Shutter, state("closed"))])[4], 4);
    // Without a dimmer the colours dim.
    assert_eq!(dmx(&p, 1, &[(Prop::Dimmer, Value::Num(0.5))]), [127, 127, 127, 0]);
    // The program can be chosen, and the changing channel is then its speed.
    assert_eq!(p.comments, None);
    assert_eq!(dmx(&p, 0, &[on[2].clone(), (extra::choice("Program"), state("Auto")), (extra::choice("Speed"), Value::Num(0.0))])[5..7], [132, 0]);
}

#[test]
fn moving_head_with_wheels() {
    let p = import(HEAD.as_bytes(), Some("acme")).unwrap();
    assert_eq!((p.manufacturer.as_str(), p.pan_range, p.tilt_range), ("Acme", 530.0, 280.0));
    let d = dmx(&p, 0, &[(Prop::Pan, Value::Num(0.0)), (Prop::Tilt, Value::Num(140.0)), (Prop::Dimmer, Value::Num(1.0))]);
    assert_eq!(d[..4], [127, 255, 255, 255]);
    assert_eq!((d[4], d[5]), (4, 49), "wheels rest open");
    assert_eq!((d[7], d[8]), (127, 0), "full is the end of the dimming half, not the strobe above it");
    let look = |prop, v| dmx(&p, 0, &[(prop, v)]);
    assert_eq!(look(Prop::ColorWheel(0), state("#0000ff"))[4], 34);
    assert_eq!(look(Prop::ColorWheel(0), state("#ff0000/#0000ff"))[4], 24);
    assert_eq!(look(Prop::Gobo(0), state("2 Stars"))[5], 149);
    assert_eq!(look(Prop::Gobo(0), state("Gobo 3"))[5], 227);
    assert_eq!((look(Prop::Zoom, Value::Num(8.0))[6], look(Prop::Zoom, Value::Num(40.0))[6]), (255, 0), "this zoom runs from wide to narrow");
}

#[test]
fn matrix_of_leds() {
    let p = import(MATRIX.as_bytes(), None).unwrap();
    let beams = |m: usize| p.modes[m].channels.iter().map(|c| c.beams.clone()).collect::<Vec<_>>();
    let one = |v: &[u16]| v.iter().map(|b| vec![*b]).collect::<Vec<_>>();
    assert_eq!(p.modes.iter().map(|m| m.footprint).collect::<Vec<_>>(), [13, 12, 3]);
    assert_eq!(beams(0)[1..], one(&[0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]));
    assert_eq!(beams(1)[..6], one(&[0, 3, 1, 4, 2, 5]), "down first, then across");
    assert_eq!(beams(2), [vec![0, 3], vec![1, 2, 4, 5], vec![0, 1, 2]]);
    let mut s = Show::default();
    s.add_lights(NewLights { profile: p, mode: 0, name: String::new(), count: 2, pixels: 1, universe: 1, address: 0 }).unwrap();
    assert_eq!(s.fixtures[0].columns, 3);
}

#[test]
fn files_and_zips() {
    assert!(is_light_type(MATRIX.as_bytes()));
    assert!(!is_light_type(&serde_json::to_vec(&Show::default()).unwrap()));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    for (name, text) in [("manufacturers.json", r#"{"acme-lights":{"name":"ACME"},"other":{"name":"The Other"}}"#), ("acme-lights/par.json", &par()),
        ("other/spot.json", HEAD), ("other/broken.json", r#"{"name":"Broken","modes":[],"availableChannels":{}}"#), ("readme.txt", "hello")] {
        zip.start_file(name, o).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let found = read(&zip.finish().unwrap().into_inner()).unwrap();
    assert_eq!(found.types.iter().map(|p| (p.manufacturer.as_str(), p.name.as_str())).collect::<Vec<_>>(), [("ACME", "Test Par"), ("The Other", "Test Spot")]);
    assert_eq!(found.problems.len(), 1);
    assert!(read(b"PK\x03\x04 not really").is_err());
}

/// Files may be damaged or hostile; that must never stop the lights.
#[test]
fn bent_files_do_not_crash() {
    for text in [par().as_str(), HEAD, MATRIX] {
        for (from, to) in [("255", "99999999999"), ("[0,", "[70000,"), ("\"slotNumber\": 2", "\"slotNumber\": -1e300"), ("3, 2, 1", "0, 900, 900"), ("deg", ""),
            ("\"Extra\": \"Warm\"", "\"Extra\": \"Extra\""), ("\"type\"", "\"kind\""), ("\"slots\": [", "\"slots\": [], \"x\": ["), ("8bit", "0bit"), ("=1", "é")] {
            if let Ok(p) = import(text.replace(from, to).as_bytes(), None) {
                for m in 0..p.modes.len() {
                    dmx(&p, m, &[(Prop::Dimmer, Value::Num(1.0)), (Prop::Gobo(0), state("2 Stars"))]);
                }
            }
        }
        for cut in (0..text.len()).step_by(37).filter(|i| text.is_char_boundary(*i)) {
            assert!(import(&text.as_bytes()[..cut], None).is_err());
        }
    }
}

#[test]
fn switches_and_fixed_steps_are_not_faders() {
    let one = |caps: &str| import(format!(r#"{{"name":"L","modes":[{{"name":"M","channels":["A"]}}],"availableChannels":{{"A":{{"capabilities":[{caps}]}}}}}}"#).as_bytes(), None).unwrap();
    let step = |from: u8, to: u8, b: &str| format!(r#"{{"dmxRange":[{from},{to}],"type":"Intensity","brightness":"{b}"}}"#);
    let switch = one(&[step(0, 127, "off"), step(128, 255, "bright")].join(","));
    assert_eq!((dmx(&switch, 0, &[]), dmx(&switch, 0, &[(Prop::Dimmer, Value::Num(1.0))])), (vec![0], vec![255]));
    let shows = one(&[step(0, 99, "off"), r#"{"dmxRange":[100,255],"type":"Effect","effectName":"Show"}"#.into()].join(","));
    assert!(!shows.lights_up(0));
    assert_eq!(dmx(&shows, 0, &[(Prop::Dimmer, Value::Num(1.0))]), [0]);
}

/// A GDTF file with this description.
fn gdtf(xml: &str) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("thumbnail.png", o).unwrap();
    z.write_all(b"x").unwrap();
    z.start_file("description.xml", o).unwrap();
    z.write_all(xml.as_bytes()).unwrap();
    z.finish().unwrap().into_inner()
}

#[test]
fn gdtf_moving_head() {
    let file = gdtf(include_str!("files/beam.xml"));
    let found = read(&file).unwrap();
    let p = &found.types[0];
    assert_eq!((found.types.len(), p.manufacturer.as_str(), p.name.as_str(), p.pan_range, p.tilt_range), (1, "Acme", "Test Beam 7", 540.0, 260.0));
    assert_eq!((p.modes.len(), p.modes[0].footprint, p.id), (1, 16, read(&file).unwrap().types[0].id));
    let about = p.comments.as_deref().unwrap();
    assert!(!about.contains("Not controllable") && about.contains("\"Empty\" is left out"), "{about}");
    let n = Value::Num;
    let set = |more: &[(Prop, Value)]| dmx(p, 0, &[&[(Prop::Tilt, n(0.0)), (Prop::Dimmer, n(1.0))], more].concat());
    // Shutter open, wheels open, zoom at the end of its channel, lamp control at its default.
    assert_eq!(set(&[]), [127, 255, 127, 255, 23, 255, 255, 4, 4, 128, 31, 255, 7, 0, 0, 0]);
    let d = set(&[(Prop::Shutter, state("strobe")), (Prop::StrobeSpeed, n(20.0)), (Prop::ColorWheel(0), state("#0000ff")), (Prop::Zoom, n(4.0)), (Prop::Color, Value::Rgb([0.0, 1.0, 1.0])), (Prop::Frost, n(1.0))]);
    assert_eq!([d[4], d[7], d[11], d[13], d[15]], [199, 24, 255, 255, 255]);
    assert_eq!(set(&[(Prop::Shutter, state("closed"))])[4], 7);
    // The gobo turns once it is in, though the file says so only for then.
    let other = |s: &str| Prop::Other(s.into());
    let gobo = |mode: &str, k: &str, v: f64| set(&[(Prop::Gobo(0), state("2 Dots")), (other("goboRotationMode1"), state(mode)), (other(k), n(v))])[8..10].to_vec();
    assert_eq!(gobo("indexed", "goboAngle1", 360.0), [14, 127]);
    assert_eq!(gobo("rotatingCW", "goboRotationSpeed1", 2.0), [14, 130]);
    assert_eq!(gobo("rotatingCCW", "goboRotationSpeed1", 2.0), [14, 255]);
    assert_eq!(set(&[(other("prismType1"), state("8-facet"))])[10], 159);
}

#[test]
fn gdtf_pixels() {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, xml) in [("Acme@Panel.gdtf", include_str!("files/panel.xml")), ("Acme@Broken.gdtf", "<GDTF/>")] {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&gdtf(xml)).unwrap();
    }
    // Several in one zip file, as in an MVR file.
    let found = read(&z.finish().unwrap().into_inner()).unwrap();
    assert_eq!((found.types.len(), found.problems.len()), (1, 1));
    let p = &found.types[0];
    // Two LEDs that share their channels are one; the strobe has an address
    // of its own and comes last.
    assert_eq!((p.columns, p.modes[0].footprint), (4, 26));
    assert!(p.comments.as_deref().unwrap().contains("start addresses of their own"));
    let mut s = Show::default();
    let id = s.add_lights(NewLights { profile: p.clone(), mode: 0, name: "L".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    assert_eq!(s.beam_count(&s.fixtures[0]), 8);
    let mut e = Engine::new(Arc::new(s));
    let red = |c: [f64; 3]| [(Prop::Color, Value::Rgb(c))].into();
    e.overrides.insert(id, FixtureLook { all: [(Prop::Dimmer, Value::Num(1.0)), (Prop::Color, Value::Rgb([0.0; 3]))].into(), beams: [(5, red([1.0, 0.0, 0.0]))].into() });
    let d = e.tick(0.0)[&1];
    let on: Vec<usize> = (0..26).filter(|i| d[*i] > 0).collect();
    assert_eq!(on, [0, 1 + 5 * 3], "second row, second from the left");
}

#[test]
fn bent_gdtf_files_do_not_crash() {
    for xml in [include_str!("files/beam.xml"), include_str!("files/panel.xml")] {
        let words: Vec<(usize, &str)> = xml.match_indices('"').collect::<Vec<_>>().chunks(2).filter(|c| c.len() == 2).map(|c| (c[0].0 + 1, &xml[c[0].0 + 1..c[1].0])).collect();
        for (at, word) in &words {
            for new in ["", "-1", "99999999999", "0/9", "None", "Pixel", "Base", "Gobo1Pos", "nan", "{1}"] {
                let bent = format!("{}{new}{}", &xml[..*at], &xml[at + word.len()..]);
                if let Ok(f) = read(&gdtf(&bent)) {
                    f.types.iter().for_each(|p| assert!(p.modes.iter().all(|m| m.footprint <= 512)));
                }
            }
        }
    }
    // A part that contains itself.
    let ring = include_str!("files/panel.xml").replace(r#"<Beam Name="LED B"/>"#, r#"<GeometryReference Name="Again" Geometry="Pixel"/>"#);
    let _ = read(&gdtf(&ring));
}

#[test]
fn gobos_shake_and_wheels_spin() {
    let p = import(include_bytes!("files/shaker.json"), None).unwrap();
    let other = |s: &str| Prop::Other(s.into());
    let n = Value::Num;
    let set = |v: &[(Prop, Value)]| dmx(&p, 0, v)[1..5].to_vec();
    assert_eq!(set(&[]), [4, 4, 4, 4]);
    // The wheel of colours, from fast to slow one way and back.
    let spin = |way: &str, v: f64| set(&[(Prop::ColorWheel(0), state(way)), (other("rainbowSpeed1"), n(v))])[0];
    assert_eq!((spin("rainbowCW", 1.0), spin("rainbowCCW", 1.0)), (100, 255));
    assert!(spin("rainbowCW", 0.1) > 180);

    let shake = |g: &str, hz: f64| set(&[(Prop::Gobo(0), state(g)), (other("goboShakeMode1"), state("shaking")), (other("goboShakeSpeed1"), n(hz))])[1];
    assert_eq!((shake("2 Star", 5.0), shake("2 Star", 2.5), shake("3 Dots", 10.0)), (50, 40, 80));
    assert_eq!(shake("open", 5.0), 4, "nothing to shake");
    assert_eq!(set(&[(Prop::Gobo(0), state("2 Star")), (other("goboShakeMode1"), state("stopped"))])[1], 14);
    assert_eq!(set(&[(Prop::Gobo(0), state("cycleCW")), (other("goboCycleSpeed1"), n(1.0))])[1], 255);
    assert_eq!(set(&[(Prop::Gobo(0), state("cycleCW"))])[1], 227, "no speed: the middle");

    // Shaking and turning share a channel here.
    let two = |more: &[(Prop, Value)]| set(&[&[(Prop::Gobo(1), state("2 Cone"))], more].concat())[2..].to_vec();
    assert_eq!(two(&[]), [14, 4]);
    assert_eq!(two(&[(other("goboShakeMode2"), state("shaking")), (other("goboShakeSpeed2"), n(10.0))]), [14, 210]);
    assert_eq!(two(&[(other("goboRotationMode2"), state("rotatingCW")), (other("goboRotationSpeed2"), n(2.0))]), [14, 109]);
}

#[test]
fn gdtf_wheels_spin_and_shake() {
    let xml = include_str!("files/beam.xml").replacen(r#"<ChannelFunction Name="Gobo1WheelSpin f200_1""#,
        r#"<ChannelFunction Name="Shake" Attribute="Gobo1SelectShake" DMXFrom="100/1" PhysicalFrom="1" PhysicalTo="4" Wheel="Gobos"><ChannelSet Name="Dots" DMXFrom="100/1" WheelSlotIndex="2"/><ChannelSet Name="Cone" DMXFrom="150/1" WheelSlotIndex="3"/></ChannelFunction><ChannelFunction Name="Gobo1WheelSpin f200_1""#, 1);
    let p = &read(&gdtf(&xml)).unwrap().types[0];
    let other = |s: &str| Prop::Other(s.into());
    let gobo = |v: &[(Prop, Value)]| dmx(p, 0, v)[8];
    assert_eq!(gobo(&[]), 4);
    let shake = |g: &str| gobo(&[(Prop::Gobo(0), state(g)), (other("goboShakeMode1"), state("shaking")), (other("goboShakeSpeed1"), Value::Num(4.0))]);
    assert_eq!((shake("2 Dots"), shake("3 Cone")), (149, 199));
    let spin = |way: &str| gobo(&[(Prop::Gobo(0), state(way)), (other("goboCycleSpeed1"), Value::Num(1.0))]);
    assert_eq!((spin("cycleCCW"), spin("cycleCW")), (200, 255));
}

#[test]
fn color_temperature_channels() {
    let white = |cap: &str| format!(r##"{{ "$schema": "https://example.org/fixture.json", "name": "White", "manufacturerKey": "acme", "categories": ["Dimmer"],
        "availableChannels": {{ "Dimmer": {{ "capability": {{ "type": "Intensity" }} }}, "CT": {{ "capability": {{ "type": "ColorTemperature", {cap} }} }} }},
        "modes": [{{ "name": "2", "channels": ["Dimmer", "CT"] }}] }}"##);
    let light = |cap: &str| import(white(cap).as_bytes(), None).unwrap();
    let at = |p: &Profile, k: f64| dmx(p, 0, &[(Prop::ColorTemperature, Value::Num(k))])[1];
    let p = light(r#""colorTemperatureStart": "2700K", "colorTemperatureEnd": "6500K""#);
    assert_eq!([2000.0, 2700.0, 4600.0, 6500.0].map(|k| at(&p, k)), [0, 0, 127, 255]);
    // Some go from cold to warm.
    let p = light(r#""colorTemperatureStart": "8000K", "colorTemperatureEnd": "2500K""#);
    assert_eq!([8000.0, 2500.0].map(|k| at(&p, k)), [0, 255]);
    let p = light(r#""colorTemperatureStart": "warm", "colorTemperatureEnd": "cold""#);
    assert!(at(&p, 2700.0) == 0 && at(&p, 8000.0) == 255);

    let xml = r#"<GDTF><FixtureType Name="W" Manufacturer="A"><Geometries><Geometry Name="B"/></Geometries><DMXModes><DMXMode Name="m" Geometry="B"><DMXChannels>
        <DMXChannel Offset="1" Geometry="B"><LogicalChannel Attribute="CTC"><ChannelFunction Name="c" Attribute="CTC" DMXFrom="0/1" PhysicalFrom="2800" PhysicalTo="6800"/></LogicalChannel></DMXChannel>
        </DMXChannels></DMXMode></DMXModes></FixtureType></GDTF>"#;
    let p = read(&gdtf(xml)).unwrap().types.remove(0);
    assert_eq!(dmx(&p, 0, &[(Prop::ColorTemperature, Value::Num(6800.0))])[0], 255);
}

#[test]
fn programs_speeds_and_commands() {
    use lichtpult_core::extra::{amount, choice, LAMP_OFF, LAMP_ON};
    let text = r##"{"name":"Party","modes":[{"name":"M","channels":["Dimmer","Strobe","Program","Extra","Move","Control","Pan"]}],"availableChannels":{
        "Dimmer":{"capability":{"type":"Intensity"}},
        "Strobe":{"capabilities":[{"dmxRange":[0,9],"type":"ShutterStrobe","shutterEffect":"Open"},{"dmxRange":[10,200],"type":"ShutterStrobe","shutterEffect":"Strobe","speedStart":"slow","speedEnd":"fast"},
            {"dmxRange":[201,255],"type":"ShutterStrobe","shutterEffect":"Strobe","soundControlled":true}]},
        "Program":{"capabilities":[{"dmxRange":[0,9],"type":"NoFunction","switchChannels":{"Extra":"Nothing"}},{"dmxRange":[10,99],"type":"Effect","effectPreset":"ColorFade","switchChannels":{"Extra":"Speed"}},
            {"dmxRange":[100,199],"type":"Effect","effectName":"Show","speedStart":"fast","speedEnd":"slow","switchChannels":{"Extra":"Speed"}},{"dmxRange":[200,255],"type":"Effect","effectName":"Show","soundControlled":true,"switchChannels":{"Extra":"Speed"}}]},
        "Nothing":{"capability":{"type":"NoFunction"}},
        "Speed":{"capability":{"type":"EffectSpeed","speedStart":"slow","speedEnd":"fast"}},
        "Move":{"capability":{"type":"PanTiltSpeed","speedStart":"slow","speedEnd":"fast"}},
        "Control":{"defaultValue":1,"capabilities":[{"dmxRange":[0,99],"type":"NoFunction"},{"dmxRange":[100,109],"type":"Maintenance","comment":"Lamp On","hold":"1500ms"},{"dmxRange":[110,119],"type":"Maintenance","comment":"lamp off"},
            {"dmxRange":[120,129],"type":"Maintenance","comment":"Reset all"},{"dmxRange":[130,139],"type":"Maintenance","comment":"Halogen lamp simulation on"}]},
        "Pan":{"capability":{"type":"Pan","angleStart":"0deg","angleEnd":"540deg"}}}}"##;
    let p = import(text.as_bytes(), None).unwrap();
    assert!(p.comments.is_none(), "{:?}", p.comments);
    let n = Value::Num;
    let set = |more: &[(Prop, Value)]| dmx(&p, 0, more);
    assert_eq!(set(&[]), [0, 4, 0, 0, 255, 1, 127], "heads are as fast as they can");
    assert_eq!(set(&[(choice("Program"), state("Color fade")), (choice("Speed"), n(1.0))])[2..4], [54, 255]);
    let show = |v: f64| set(&[(choice("Program"), state("Show")), (amount("Program"), n(v))])[2];
    assert_eq!((show(0.0), show(1.0)), (199, 100), "more is faster");
    assert_eq!(set(&[(choice("Program"), state("Show, to sound"))])[2], 227);
    // The strobe that listens is beside the usual one on the same channel.
    assert_eq!(set(&[(choice("Strobe"), state("Strobe, to sound"))])[1], 228);
    assert_eq!(set(&[(Prop::Shutter, state("strobe")), (Prop::StrobeSpeed, n(25.0)), (choice("Strobe"), state("off"))])[1], 200);
    assert_eq!(set(&[(choice("Control"), state("Halogen lamp simulation on"))])[5], 134);

    let mut s = Show::default();
    s.add_lights(NewLights { profile: p.clone(), mode: 0, name: "L".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap();
    assert_eq!(s.commands(&s.fixtures[0]), [(LAMP_ON.to_string(), 1.5), (LAMP_OFF.to_string(), 5.0), ("Reset all".to_string(), 5.0)]);
}

#[test]
fn pulses_of_frost_and_shutter() {
    let text = r##"{"name":"Beam","modes":[{"name":"M","channels":["Dimmer","Strobe","Frost","Filter"]}],"availableChannels":{
        "Dimmer":{"capability":{"type":"Intensity"}},
        "Strobe":{"capabilities":[{"dmxRange":[0,9],"type":"ShutterStrobe","shutterEffect":"Open"},
            {"dmxRange":[10,49],"type":"ShutterStrobe","shutterEffect":"RampUp","speedStart":"1Hz","speedEnd":"5Hz"},
            {"dmxRange":[50,99],"type":"ShutterStrobe","shutterEffect":"RampUp","randomTiming":true,"speedStart":"fast","speedEnd":"slow"},
            {"dmxRange":[100,149],"type":"ShutterStrobe","shutterEffect":"Burst","speedStart":"slow","speedEnd":"fast"},
            {"dmxRange":[150,255],"type":"ShutterStrobe","shutterEffect":"Lightning","speedStart":"slow","speedEnd":"fast"}]},
        "Frost":{"capabilities":[{"dmxRange":[0,99],"type":"Frost","frostIntensityStart":"0%","frostIntensityEnd":"100%"},
            {"dmxRange":[100,179],"type":"FrostEffect","effectName":"Pulse closing","speedStart":"fast","speedEnd":"slow"},
            {"dmxRange":[180,255],"type":"FrostEffect","effectName":"Pulse opening","speedStart":"slow","speedEnd":"fast"}]}}}"##;
    let p = import(text.as_bytes(), None).unwrap();
    let speed = |way: &str, v: f64| dmx(&p, 0, &[(Prop::Shutter, state(way)), (Prop::Other("shutterPulseSpeed".into()), Value::Num(v)), (Prop::StrobeSpeed, Value::Num(v))])[1];
    assert_eq!((speed("pulseOpening", 1.0), speed("pulseOpening", 5.0)), (10, 49));
    assert_eq!((speed("randomPulseOpening", 0.0), speed("randomPulseOpening", 1.0)), (99, 50));
    assert_eq!((speed("burstPulse", 10.0), speed("lightningStrobe", 0.0), speed("lightningStrobe", 1.0)), (149, 150, 255));
    let frost = |way: &str, v: f64| dmx(&p, 0, &[(Prop::Frost, Value::Num(1.0)), (Prop::Other("frostState".into()), state(way)), (Prop::Other("frostPulseSpeed".into()), Value::Num(v))])[2];
    assert_eq!((frost("linear", 1.0), frost("pulseDecreasing", 1.0), frost("pulseDecreasing", 10.0), frost("pulseIncreasing", 10.0)), (99, 179, 100, 255));

    // The same after a GDTF file.
    let mut s = Show::default();
    s.add_lights(NewLights { profile: p.clone(), mode: 0, name: "L".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap();
    let (back, _) = lichtpult_ofl::stage("S", &lichtpult_ofl::mvr(&s).unwrap().0).unwrap();
    let ways = |s: &Show, n: usize| -> Vec<_> {
        let c = &s.mode(&s.fixtures[0]).unwrap().1.channels;
        let mut v: Vec<_> = c.iter().filter(|c| c.offset == n as u16).flat_map(|c| &c.ranges).map(|r| (r.from.min(r.to), r.state.clone())).collect();
        v.sort();
        v
    };
    assert_eq!((ways(&s, 1), ways(&s, 2)), (ways(&back, 1), ways(&back, 2)));
}

/// While a program runs, the dimmer can be its speed.
#[test]
fn programs_give_channels_another_job() {
    let text = r##"{"name":"Party","modes":[{"name":"M","channels":["Program","Level"]}],"availableChannels":{
        "Program":{"capabilities":[{"dmxRange":[0,9],"type":"NoFunction","switchChannels":{"Level":"Dimmer"}},{"dmxRange":[10,255],"type":"Effect","effectName":"Show","switchChannels":{"Level":"Speed"}}]},
        "Dimmer":{"capability":{"type":"Intensity"}},"Speed":{"capability":{"type":"EffectSpeed","speedStart":"slow","speedEnd":"fast"}}}}"##;
    let p = import(text.as_bytes(), None).unwrap();
    assert_eq!(p.comments, None);
    let full = (Prop::Dimmer, Value::Num(1.0));
    let show = (extra::choice("Program"), state("Show"));
    let speed = |v| (extra::choice("Speed"), Value::Num(v));
    assert_eq!(dmx(&p, 0, &[full.clone(), speed(0.0)]), [0, 255]);
    assert_eq!(dmx(&p, 0, &[full.clone(), show.clone(), speed(0.0)]), [132, 0]);
    assert_eq!(dmx(&p, 0, &[show.clone(), speed(1.0)]), [132, 255]);
    // Nobody set the speed, and the dimmer has no say in it.
    assert_eq!(dmx(&p, 0, &[full.clone(), show.clone()]), [132, 0]);

    // Nothing but the end of the program makes it dark.
    let mut s = Show::default();
    let id = s.add_lights(NewLights { profile: p.clone(), mode: 0, name: "L".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    let mut e = Engine::new(Arc::new(s));
    e.overrides.insert(id, FixtureLook { all: [full, show, speed(1.0)].into(), ..Default::default() });
    e.tick(0.0);
    e.blackout = true;
    e.tick(1.0);
    assert_eq!(e.tick(10.0)[&1][..2], [0, 0]);

    // A type of one's own made from it keeps all that.
    let own = lichtpult_core::own::Own::read(&p, 0).unwrap();
    assert_eq!(own.build().unwrap().modes[0].channels, p.modes[0].channels);
}

/// A wheel works, but only with the values that leave other channels as they are.
#[test]
fn wheels_that_others_depend_on_work() {
    let text = r##"{"name":"Spot","modes":[{"name":"M","channels":["Gobo Wheel","Turn"]}],
        "wheels":{"Gobo Wheel":{"slots":[{"type":"Open"},{"type":"Gobo","name":"Star"},{"type":"Gobo","name":"Dots"}]}},"availableChannels":{
        "Gobo Wheel":{"capabilities":[{"dmxRange":[0,9],"type":"WheelSlot","slotNumber":1,"switchChannels":{"Turn":"Angle"}},
            {"dmxRange":[10,19],"type":"WheelSlot","slotNumber":2,"switchChannels":{"Turn":"Spin"}},{"dmxRange":[20,29],"type":"WheelSlot","slotNumber":2,"switchChannels":{"Turn":"Angle"}},
            {"dmxRange":[30,39],"type":"WheelSlot","slotNumber":3,"switchChannels":{"Turn":"Angle"}}]},
        "Angle":{"capability":{"type":"WheelSlotRotation","wheel":"Gobo Wheel","angleStart":"0deg","angleEnd":"360deg"}},
        "Spin":{"capability":{"type":"WheelSlotRotation","wheel":"Gobo Wheel","speedStart":"slow CW","speedEnd":"fast CW"}}}}"##;
    let p = import(text.as_bytes(), None).unwrap();
    let set = [(Prop::Gobo(0), state("2 Star")), (Prop::Other("goboRotationMode1".into()), state("indexed")), (Prop::Other("goboAngle1".into()), Value::Num(180.0))];
    assert_eq!(dmx(&p, 0, &set), [24, 127]);
}
