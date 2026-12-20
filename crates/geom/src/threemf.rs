//! A 3MF project in Bambu Studio's layout (which OrcaSlicer reads too): each distinct part is one
//! object with an instance per copy, and Metadata/model_settings.config puts the instances on
//! named plates. Plates sit side by side in the slicer's world the way Bambu Studio lays them out,
//! so each instance is placed inside its plate.

use std::fmt::Write;

use crate::{Mesh, PrintSummary};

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

/// The part's mesh as a 3MF object, centred on its bounding box's middle (as Bambu Studio
/// writes them); returns the model file and that middle.
fn object_model(id: usize, m: &Mesh) -> (String, [f64; 3]) {
    let (lo, hi) = m.bounds();
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let mut s = String::with_capacity(m.pos.len() * 64 + m.tri.len() * 48 + 1024);
    s.push_str(r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021" xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06" requiredextensions="p">
 <metadata name="BambuStudio:3mfVersion">1</metadata>
 <resources>
"#);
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
    s.push_str("    </triangles>\n   </mesh>\n  </object>\n </resources>\n <build/>\n</model>\n");
    (s, c)
}

/// Row-major 3 × 4 transform as 3MF writes it: a quarter turn about z when rotated, then a move.
fn transform(rot: bool, t: [f64; 3]) -> String {
    let r = if rot { "0 1 0 -1 0 0 0 0 1" } else { "1 0 0 0 1 0 0 0 1" };
    format!("{r} {} {} {}", t[0] as f32, t[1] as f32, t[2] as f32)
}

/// The project's files: meshes[k] is summary.parts[k]'s mesh.
pub fn three_mf_files(summary: &PrintSummary, meshes: &[Mesh], title: &str) -> Vec<(String, Vec<u8>)> {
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

    // Each part: a mesh object (odd id) in its own file, wrapped by a component object (even id)
    // that the build instances.
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
    );
    let mut resources = String::new();
    let mut settings = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let mut lift = Vec::new();
    for (k, (part, m)) in summary.parts.iter().zip(meshes).enumerate() {
        let (mesh_id, obj_id) = (2 * k + 1, 2 * k + 2);
        let path = format!("/3D/Objects/object_{}.model", k + 1);
        let (model, c) = object_model(mesh_id, m);
        let (lo, _) = m.bounds();
        let z = c[2] - lo[2];
        lift.push(z);
        files.push((path[1..].to_string(), model.into_bytes()));
        let _ = writeln!(
            rels,
            r#" <Relationship Target="{path}" Id="rel-{}" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>"#,
            k + 1
        );
        let _ = write!(
            resources,
            r#"  <object id="{obj_id}" p:UUID="{}" type="model">
   <components>
    <component p:path="{path}" objectid="{mesh_id}" p:UUID="{}" transform="{}"/>
   </components>
  </object>
"#,
            uuid(1, obj_id),
            uuid(3, obj_id),
            transform(false, [0.0, 0.0, z])
        );
        let name = esc(&part.name);
        let _ = write!(
            settings,
            r#"  <object id="{obj_id}">
    <metadata key="name" value="{name}"/>
    <metadata key="extruder" value="1"/>
    <part id="{mesh_id}" subtype="normal_part">
      <metadata key="name" value="{name}"/>
      <metadata key="matrix" value="1 0 0 0 0 1 0 0 0 0 1 {} 0 0 0 1"/>
      <metadata key="source_file" value="{name}.stl"/>
      <mesh_stat edges_fixed="0" degenerate_facets="0" facets_removed="0" facets_reversed="0" backwards_edges="0"/>
    </part>
  </object>
"#,
            z as f32
        );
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
            let obj_id = 2 * it.part + 2;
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
    files
}

/// Bambu Studio and OrcaSlicer read plates only from projects that name a Bambu Studio version.
const APPLICATION: &str = "GridPlanner";

/// The project as 3MF bytes.
pub fn three_mf(summary: &PrintSummary, meshes: &[Mesh], title: &str) -> Vec<u8> {
    crate::zip(&three_mf_files(summary, meshes, title))
}
