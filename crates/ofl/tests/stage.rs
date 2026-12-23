//! A stage written for these tests, as other programs export it.

use lichtpult_core::stage::Thing;
use lichtpult_ofl::stage;
use std::io::Write;

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, data) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// A box of this size in millimetres, standing on its place, as a 3DS file.
fn three_ds([w, d, h]: [f32; 3]) -> Vec<u8> {
    let chunk = |id: u16, body: Vec<u8>| [&id.to_le_bytes()[..], &(body.len() as u32 + 6).to_le_bytes(), &body].concat();
    let points: Vec<u8> = (0..8).flat_map(|i| [(i & 1) as f32 * w - w / 2.0, (i >> 1 & 1) as f32 * d - d / 2.0, (i >> 2) as f32 * h]).flat_map(f32::to_le_bytes).collect();
    let mesh = chunk(0x4100, chunk(0x4110, [&8u16.to_le_bytes()[..], &points].concat()));
    chunk(0x4d4d, chunk(0x3d3d, chunk(0x4000, [b"Box\0".to_vec(), mesh].concat())))
}

/// 2 m wide, 0.1 m deep and 1 m high, in metres with y up.
fn glb() -> Vec<u8> {
    let j = r#"{"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"scale":[2,1,1],"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"accessors":[{"min":[-0.5,0,-0.05],"max":[0.5,1,0.05]}]}"#;
    [b"glTF\x02\0\0\0\0\0\0\0", &(j.len() as u32).to_le_bytes()[..], b"JSON", j.as_bytes()].concat()
}

const DOWN: &str = "{1,0,0}{0,1,0}{0,0,1}";
/// Half a turn round x: on the floor, looking up.
const FLOOR: &str = "{1,0,0}{0,-1,0}{0,0,-1}";
/// A quarter turn to the left.
const LEFT: &str = "{0,1,0}{-1,0,0}{0,0,1}";

fn light(name: &str, id: &str, turn: &str, at: &str, spec: &str, mode: &str, addresses: &str) -> String {
    format!(r#"<Fixture name="{name}" uuid="{name}{id}"><Matrix>{turn}{{{at}}}</Matrix><GDTFSpec>{spec}</GDTFSpec><GDTFMode>{mode}</GDTFMode><Addresses>{addresses}</Addresses><FixtureID>{id}</FixtureID></Fixture>"#)
}

fn rig() -> String {
    let at = |b: u8, a: &str| format!(r#"<Address break="{b}">{a}</Address>"#);
    let (beam, panel) = ("Acme@Beam.gdtf", "Acme@Panel");
    let group: String = [
        r#"<Truss name="Front truss" uuid="t"><Matrix>{1,0,0}{0,1,0}{0,0,1}{0,0,0}</Matrix><Geometries><Symbol symdef="s1"><Matrix>{1,0,0}{0,1,0}{0,0,1}{0,0,0}</Matrix></Symbol></Geometries></Truss>"#.to_string(),
        light("Spot", "101", DOWN, "-2000,0,-300", beam, "Standard", &at(0, "1")),
        light("Spot", "102", LEFT, "2000,0,-300", beam, "Standard", &at(0, "2.17")),
    ].concat();
    let loose: String = [
        light("Floor", "1", FLOOR, "0,-1000,0", beam, "Standard", &at(0, "1025")),
        light("Panel", "7", LEFT, "0,4000,1000", panel, "Pixels", &[at(0, "101"), at(1, "400")].concat()),
        light("Panel", "8", DOWN, "0,4000,3000", panel, "Gone", &[at(0, "201"), at(1, "226")].concat()),
        light("Mystery", "9", DOWN, "4000,4000,3000", "nothing.gdtf", "", ""),
        r#"<VideoScreen name="LED wall" uuid="v"><Matrix>{1,0,0}{0,1,0}{0,0,1}{0,5000,1000}</Matrix><Geometries><Geometry3D fileName="wall.glb"/></Geometries></VideoScreen>"#.into(),
        r#"<SceneObject name="Main stage" uuid="d"><Matrix>{1,0,0}{0,1,0}{0,0,1}{0,2000,0}</Matrix><Geometries><Geometry3D fileName="deck.3ds"/></Geometries></SceneObject>"#.into(),
        r#"<SceneObject name="Cable" uuid="c"><Geometries><Geometry3D fileName="missing.3ds"/></Geometries></SceneObject>"#.into(),
    ].concat();
    format!(r#"<?xml version="1.0"?><GeneralSceneDescription verMajor="1" verMinor="6"><Scene>
        <AUXData><Symdef name="Truss" uuid="s1"><ChildList><Geometry3D fileName="truss.3ds"/></ChildList></Symdef></AUXData>
        <Layers><Layer name="Rig" uuid="l"><ChildList>
          <GroupObject name="Bridge" uuid="g"><Matrix>{{1,0,0}}{{0,1,0}}{{0,0,1}}{{1000,0,5000}}</Matrix><ChildList>{group}</ChildList></GroupObject>{loose}
        </ChildList></Layer></Layers></Scene></GeneralSceneDescription>"#)
}

fn file(xml: &str) -> Vec<u8> {
    let gdtf = |xml: &str| zip(&[("description.xml", xml.as_bytes())]);
    zip(&[
        ("GeneralSceneDescription.xml", xml.as_bytes()),
        ("Acme@Beam.gdtf", &gdtf(include_str!("files/beam.xml"))), ("Acme@Panel.gdtf", &gdtf(include_str!("files/panel.xml"))),
        ("truss.3ds", &three_ds([6000.0, 300.0, 300.0])), ("deck.3ds", &three_ds([8000.0, 4000.0, 600.0])), ("wall.glb", &glb()),
    ])
}

#[test]
fn a_whole_stage() {
    let (s, notes) = stage("Tour", &file(&rig())).unwrap();
    // For looking at it in the window.
    if let Some(dir) = std::env::var_os("LICHTPULT_SHOTS") {
        std::fs::write(std::path::Path::new(&dir).join("test.mvr"), file(&rig())).unwrap();
    }
    let f = |n: &str| s.fixtures.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("{n}"));
    let p = |n: &str| f(n).placement.clone().unwrap();
    assert_eq!((s.name.as_str(), s.fixtures.len(), s.profiles.len()), ("Tour", 6, 3));
    let at = |n: &str| (f(n).universe, f(n).address);
    assert_eq!([at("Spot 101"), at("Spot 102"), at("Floor"), at("Panel 7"), at("Panel 8")], [(1, 0), (2, 16), (3, 0), (1, 100), (1, 200)]);

    // The group moves what is in it. 25 units are a metre.
    assert_eq!((p("Spot 101").x, p("Spot 101").y, p("Spot 101").height_m), (-25.0, 0.0, Some(4.7)));
    // Tilt goes towards the y axis. This file counts pan backwards.
    assert_eq!((p("Spot 101").home_deg, p("Spot 101").pan_inverted), (90.0, true));
    assert_eq!(p("Spot 102").home_deg, 180.0);
    assert_eq!((p("Floor").home_deg, p("Floor").pan_inverted), (-90.0, false), "upside down");
    assert_eq!((p("Panel 7").rotation_deg, p("Panel 8").rotation_deg, f("Panel 7").columns), (90.0, 0.0, 4));
    // One above the other, so next to each other here; the higher one first.
    assert!(p("Panel 8").x < 0.0 && p("Panel 7").x > 0.0 && p("Panel 8").height_m == Some(3.0));

    let o = |k: Thing| s.stage.iter().find(|o| o.kind == k).unwrap();
    let truss = o(Thing::Truss);
    assert_eq!((truss.name.as_str(), truss.x, truss.y, truss.size, truss.height_m), ("Front truss", 25.0, 0.0, (150.0, 7.5), Some(5.15)));
    assert_eq!(s.truss_of(f("Spot 101")).map(|t| t.name.as_str()), Some("Front truss"));
    assert_eq!((o(Thing::Screen).size, o(Thing::Screen).y, o(Thing::Screen).height_m), ((50.0, 2.5), 125.0, Some(2.0)));
    assert_eq!((o(Thing::Stage).size, o(Thing::Stage).height_m, s.stage.len()), ((200.0, 100.0), Some(0.6), 3));

    let notes = notes.join("\n");
    for part in ["simple dimmers for now: Mystery.", "first one: Panel 8.", "got a free one: Mystery.", "to follow it: Panel 7.", "side by side: Panel 8, Panel 7.", "1 stage parts are left out"] {
        assert!(notes.contains(part), "{part} is not in\n{notes}");
    }
    assert!(!notes.contains("overlap"), "{notes}");
}

#[test]
fn a_tight_rig_gets_a_larger_plan() {
    let row: String = (0..10).map(|i| light("Par", &(i + 1).to_string(), DOWN, &format!("{},0,3000", i * 250), "Acme@Panel", "Pixels", &format!("<Address>{}</Address>", i * 30 + 1))).collect();
    let xml = format!("<GeneralSceneDescription><Scene><Layers><Layer><ChildList>{row}</ChildList></Layer></Layers></Scene></GeneralSceneDescription>");
    let (s, notes) = stage("Row", &file(&xml)).unwrap();
    let x: Vec<f64> = s.fixtures.iter().map(|f| f.placement.as_ref().unwrap().x.round()).collect();
    assert_eq!((x[1], x[9], notes.len()), (11.0, 99.0, 0), "{notes:?}");
}

#[test]
fn bent_stages_do_not_crash() {
    let xml = rig();
    let words: Vec<&str> = xml.split(['>', '<', '"']).filter(|w| !w.trim().is_empty() && w.len() < 60).collect();
    let mut last = "";
    for w in words {
        if w == last {
            continue;
        }
        last = w;
        for new in ["", "-1", "99999999999", "{nan,1,0}{0,1}", "s1", "Acme@Beam"] {
            let _ = stage("x", &file(&xml.replacen(w, new, 1)));
        }
    }
    let whole = file(&xml);
    for cut in (0..whole.len()).step_by(997) {
        let _ = stage("x", &whole[..cut]);
    }
    // A symbol made of itself.
    let _ = stage("x", &file(&xml.replace(r#"<Geometry3D fileName="truss.3ds"/>"#, &r#"<Symbol symdef="s1"/>"#.repeat(9))));
    assert!(stage("x", &file("<GeneralSceneDescription><Scene/></GeneralSceneDescription>")).is_err());
}
