//! A 3MF project in Bambu Studio's layout (which OrcaSlicer reads too): each distinct part is one
//! object with an instance per copy, and Metadata/model_settings.config puts the instances on
//! named plates. Plates sit side by side in the slicer's world the way Bambu Studio lays them out,
//! so each instance is placed inside its plate.
//!
//! OrcaSlicer and Flash Studio keep those plates only for a project that names its settings: without
//! Metadata/project_settings.config they take the shapes and drop them round the first plate. So it
//! names the printer's own profiles, for the printers whose names are known.

use std::fmt::Write;

use gridplanner_core::{FILAMENT_COLOURS, FILAMENTS, Material, Printer};

use crate::{Body, Mesh, PrintSummary};

/// Bambu Studio's gap between plates, as a share of the plate's size.
const PLATE_GAP: f64 = 0.2;

/// Plate columns as Bambu Studio arranges n plates: the rounded-up square root.
fn columns(n: usize) -> usize {
    let v = (n as f64).sqrt();
    let r = v.round();
    if v > r { r as usize + 1 } else { (r as usize).max(1) }
}

/// Where plate i's front-left corner sits in the slicer's world, mm.
pub fn plate_origin(i: usize, n: usize, bed: [f64; 2]) -> [f64; 2] {
    let cols = columns(n);
    let (row, col) = (i / cols, i % cols);
    [col as f64 * bed[0] * (1.0 + PLATE_GAP), -(row as f64) * bed[1] * (1.0 + PLATE_GAP)]
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn uuid(kind: u32, n: usize) -> String {
    format!("{kind:08x}-6772-4964-8000-{n:012x}")
}

/// A part's bodies as 3MF objects numbered from `id` in one file, about its middle `c`.
fn object_model(id: usize, bodies: &[&Mesh], c: [f64; 3]) -> String {
    let size: usize = bodies.iter().map(|m| m.pos.len() * 64 + m.tri.len() * 48 + 1024).sum();
    let mut s = String::with_capacity(size);
    s.push_str(r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021" xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06" requiredextensions="p">
 <metadata name="BambuStudio:3mfVersion">1</metadata>
 <resources>
"#);
    for (id, m) in (id..).zip(bodies) {
        let _ = writeln!(s, r#"  <object id="{id}" p:UUID="{}" type="model">"#, uuid(2, id));
        s.push_str("   <mesh>\n    <vertices>\n");
        for p in &m.pos {
            let _ = writeln!(
                s,
                r#"     <vertex x="{}" y="{}" z="{}"/>"#,
                (p[0] - c[0]) as f32,
                (p[1] - c[1]) as f32,
                (p[2] - c[2]) as f32
            );
        }
        s.push_str("    </vertices>\n    <triangles>\n");
        for t in &m.tri {
            let _ = writeln!(s, r#"     <triangle v1="{}" v2="{}" v3="{}"/>"#, t[0], t[1], t[2]);
        }
        s.push_str("    </triangles>\n   </mesh>\n  </object>\n");
    }
    s.push_str(" </resources>\n <build/>\n</model>\n");
    s
}

/// Row-major 3 × 4 transform as 3MF writes it: a quarter turn about z when rotated, then a move.
fn transform(rot: bool, t: [f64; 3]) -> String {
    let r = if rot { "0 1 0 -1 0 0 0 0 1" } else { "1 0 0 0 1 0 0 0 1" };
    format!("{r} {} {} {}", t[0] as f32, t[1] as f32, t[2] as f32)
}

/// The project's files: meshes[k] is summary.parts[k]'s mesh, and bodies[k] that cut up by filament,
/// if it is.
pub fn three_mf_files(
    summary: &PrintSummary,
    meshes: &[Mesh],
    bodies: &[Vec<Body>],
    title: &str,
) -> Vec<(String, Vec<u8>)> {
    let bed = summary.printer.bed();
    let n = summary.plates.len();
    let mut files = Vec::new();
    files.push((
        "[Content_Types].xml".to_string(),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
 <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
 <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
 <Default Extension="config" ContentType="text/xml"/>
</Types>
"#
        .as_bytes()
        .to_vec(),
    ));
    files.push((
        "_rels/.rels".to_string(),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
 <Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>
"#
        .as_bytes()
        .to_vec(),
    ));

    // Each part: a file with a mesh object for each of its bodies, wrapped by a component object that
    // the build instances. In a slicer the bodies are the object's parts, each with its filament.
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
    );
    let mut resources = String::new();
    let mut settings = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let mut obj_ids = Vec::new();
    let mut next_id = 1;
    for (k, (part, m)) in summary.parts.iter().zip(meshes).enumerate() {
        let name = esc(&part.name);
        let cut = bodies.get(k).map_or(&[][..], |b| b);
        let whole = (name.clone(), 1, m);
        let bodies: Vec<(String, u8, &Mesh)> = match cut {
            [] => vec![whole],
            _ => cut.iter().map(|b| (esc(&b.name), b.filament, &b.mesh)).collect(),
        };
        let (mesh_id, obj_id) = (next_id, next_id + bodies.len());
        next_id = obj_id + 1;
        obj_ids.push(obj_id);
        let path = format!("/3D/Objects/object_{}.model", k + 1);
        // Centred on its bounding box's middle, as Bambu Studio writes them.
        let (lo, hi) = m.bounds();
        let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
        let z = c[2] - lo[2];
        let model = object_model(mesh_id, &bodies.iter().map(|b| b.2).collect::<Vec<_>>(), c);
        files.push((path[1..].to_string(), model.into_bytes()));
        let _ = writeln!(
            rels,
            r#" <Relationship Target="{path}" Id="rel-{}" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>"#,
            k + 1
        );
        let _ = writeln!(
            resources,
            "  <object id=\"{obj_id}\" p:UUID=\"{}\" type=\"model\">\n   <components>",
            uuid(1, obj_id)
        );
        let _ = write!(
            settings,
            r#"  <object id="{obj_id}">
    <metadata key="name" value="{name}"/>
    <metadata key="extruder" value="1"/>
"#
        );
        for (id, (body, filament, _)) in (mesh_id..).zip(&bodies) {
            let _ = writeln!(
                resources,
                r#"    <component p:path="{path}" objectid="{id}" p:UUID="{}" transform="{}"/>"#,
                uuid(3, id),
                transform(false, [0.0, 0.0, z])
            );
            // (A part of one colour takes its object's filament, so that is the one to change.)
            let own = if cut.is_empty() {
                String::new()
            } else {
                format!("      <metadata key=\"extruder\" value=\"{filament}\"/>\n")
            };
            let _ = write!(
                settings,
                r#"    <part id="{id}" subtype="normal_part">
      <metadata key="name" value="{body}"/>
      <metadata key="matrix" value="1 0 0 0 0 1 0 0 0 0 1 {} 0 0 0 1"/>
      <metadata key="source_file" value="{name}.stl"/>
{own}      <mesh_stat edges_fixed="0" degenerate_facets="0" facets_removed="0" facets_reversed="0" backwards_edges="0"/>
    </part>
"#,
                z as f32
            );
        }
        resources.push_str("   </components>\n  </object>\n");
        settings.push_str("  </object>\n");
    }
    rels.push_str("</Relationships>\n");
    files.push(("3D/_rels/3dmodel.model.rels".to_string(), rels.into_bytes()));

    // Build items plate by plate; an object's instances are numbered in build order.
    let mut build = String::new();
    let mut instances = vec![0usize; summary.parts.len()];
    let mut plates_xml = String::new();
    let mut item_n = 0;
    for (i, plate) in summary.plates.iter().enumerate() {
        let o = plate_origin(i, n, bed);
        let _ = write!(
            plates_xml,
            "  <plate>\n    <metadata key=\"plater_id\" value=\"{}\"/>\n    <metadata key=\"plater_name\" value=\"{}\"/>\n    <metadata key=\"locked\" value=\"false\"/>\n",
            i + 1,
            esc(&plate.name)
        );
        for it in &plate.items {
            let obj_id = obj_ids[it.part];
            item_n += 1;
            let _ = writeln!(
                build,
                r#"  <item objectid="{obj_id}" p:UUID="{}" transform="{}" printable="1"/>"#,
                uuid(4, item_n),
                transform(it.rotated, [o[0] + it.centre[0], o[1] + it.centre[1], 0.0])
            );
            let _ = write!(
                plates_xml,
                "    <model_instance>\n      <metadata key=\"object_id\" value=\"{obj_id}\"/>\n      <metadata key=\"instance_id\" value=\"{}\"/>\n      <metadata key=\"identify_id\" value=\"{}\"/>\n    </model_instance>\n",
                instances[it.part],
                1000 + item_n
            );
            instances[it.part] += 1;
        }
        plates_xml.push_str("  </plate>\n");
    }
    settings.push_str(&plates_xml);
    settings.push_str("  <assemble>\n  </assemble>\n</config>\n");

    let mut model = String::new();
    let _ = write!(
        model,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021" xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06" requiredextensions="p">
 <metadata name="Application">{APPLICATION}</metadata>
 <metadata name="BambuStudio:3mfVersion">1</metadata>
 <metadata name="Title">{}</metadata>
 <metadata name="Designer">GridPlanner</metadata>
 <resources>
{resources} </resources>
 <build p:UUID="{}">
{build} </build>
</model>
"#,
        esc(title),
        uuid(5, 0)
    );
    files.push(("3D/3dmodel.model".to_string(), model.into_bytes()));
    files.push(("Metadata/model_settings.config".to_string(), settings.into_bytes()));
    if let Some(p) = project_settings(summary) {
        files.push(("Metadata/project_settings.config".to_string(), p.into_bytes()));
    }
    files
}

/// The names OrcaSlicer and Flash Studio give a printer's 0.4 mm nozzle, its 0.20 mm process and a
/// plain filament of a material: names both slicers have, as one they don't know loads as an empty
/// profile. None for a printer that could be one of several.
fn profiles(printer: &Printer, material: Material) -> Option<[&'static str; 3]> {
    use Material::*;
    match printer {
        Printer::FlashForgeCreator5Pro => Some([
            "Flashforge Creator 5 Pro 0.4 nozzle",
            "0.20mm Standard @FF C5",
            match material {
                Pla => "Generic PLA @FF C5P",
                Petg => "Flashforge HS PETG @FF C5P",
                Abs => "Flashforge ABS Basic @FF C5P",
                Asa => "Flashforge ASA Basic @FF C5P",
            },
        ]),
        Printer::A1Mini => Some([
            "Bambu Lab A1 mini 0.4 nozzle",
            "0.20mm Standard @BBL A1M",
            match material {
                Pla => "Generic PLA @BBL A1M",
                Petg => "Generic PETG @BBL A1M",
                Abs | Asa => return None,
            },
        ]),
        Printer::PrusaMk4 => Some([
            "Prusa MK4 0.4 nozzle",
            "0.20mm Standard @MK4",
            match material {
                Pla => "Prusa Generic PLA @MK4",
                Petg => "Prusa Generic PETG @MK4",
                Abs => "Prusa Generic ABS @MK4",
                Asa => "Prusa Generic ASA @MK4",
            },
        ]),
        Printer::BambuLarge | Printer::Custom { .. } => None,
    }
}

/// Whether a project for this printer opens set to it, on its plates; else a slicer keeps the
/// printer it has, and OrcaSlicer and Flash Studio drop the plates.
pub fn names_printer(printer: &Printer, material: Material) -> bool {
    profiles(printer, material).is_some()
}

/// The project's settings: the slicer's own profiles by name (an empty `different_settings_to_system`
/// says nothing in them is changed), the filaments, and where each plate's prime tower goes.
fn project_settings(summary: &PrintSummary) -> Option<String> {
    let [machine, process, filament] = profiles(&summary.printer, summary.print.material)?;
    let used = summary.plates.iter().flat_map(|p| p.filaments.iter().copied()).max().unwrap_or(1);
    // A Creator 5 Pro always has four loaded.
    let n = if summary.printer == Printer::FlashForgeCreator5Pro { FILAMENTS } else { used } as usize;
    let list = |v: Vec<String>| v.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ");
    let same = |s: &str, n: usize| list(vec![s.to_string(); n]);
    let colours = list(FILAMENT_COLOURS[..n].iter().map(|c| format!("#{c:06X}")).collect());
    // (Where slicers put it themselves, on plates without one.)
    let towers: Vec<[f64; 2]> =
        summary.plates.iter().map(|p| p.tower.map_or([15.0, 220.0], |t| t.position())).collect();
    let at = |k: usize| list(towers.iter().map(|t| format!("{:.3}", t[k])).collect());
    Some(format!(
        r#"{{
    "name": "project_settings",
    "from": "project",
    "printer_technology": "FFF",
    "printer_settings_id": "{machine}",
    "print_settings_id": "{process}",
    "filament_settings_id": [{}],
    "filament_colour": [{colours}],
    "filament_diameter": [{}],
    "different_settings_to_system": [{}],
    "inherits_group": [{}],
    "wipe_tower_x": [{}],
    "wipe_tower_y": [{}]
}}
"#,
        same(filament, n),
        same("1.75", n),
        same("", n + 2),
        same("", n + 2),
        at(0),
        at(1),
    ))
}

/// What wrote it. OrcaSlicer and Flash Studio read our plates by [`project_settings`] whoever that is.
const APPLICATION: &str = "GridPlanner";

/// The project as 3MF bytes.
pub fn three_mf(summary: &PrintSummary, meshes: &[Mesh], bodies: &[Vec<Body>], title: &str) -> Vec<u8> {
    crate::zip(&three_mf_files(summary, meshes, bodies, title))
}
