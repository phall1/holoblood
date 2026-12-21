use crate::model::{Entity, World};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::process::Command;
mod watch;
use watch::Scene;
pub use watch::stream;

pub const GUIDE: &str = "\
Start or open a named local Baku scene with ba. Run `holo --session ROOM baku NAME`
to import from Baku session NAME into an existing HoloRune session ROOM.
The bridge runs `ba session watch NAME --once --format binary` (Baku 0.7.5).
It reads the current visible triangles and base colors, converting Blender's
Z-up coordinates to Y-up (x, z, -y). Cameras and animation stay in Baku.
For live updates, run `ba session watch NAME --format binary | holo -s ROOM baku NAME --stream`.
Use the same NAME on both sides. Start with a fresh watch; each revision prints
one JSON receipt with the Baku and room revisions and visible mesh count.
Restart the pipe after a skipped revision, truncated packet or cache error.
The last successful commit remains available. Neither mode edits or closes
the Baku scene.";

fn check_session(session: &str) -> Result<()> {
    ensure!(
        session.len() <= 64
            && session
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && session
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "expected a local Baku session name"
    );
    Ok(())
}

pub fn import(world: &mut World, session: &str) -> Result<usize> {
    check_session(session)?;
    let output = Command::new("ba")
        .args(["session", "watch", session, "--once", "--format", "binary"])
        .output()
        .context("could not run ba; install Baku and put ba on PATH")?;
    ensure!(
        output.status.success(),
        "ba session watch {session} failed ({}): {}{}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim(),
        String::from_utf8_lossy(&output.stdout[..output.stdout.len().min(1024)]).trim()
    );
    apply(world, session, &output.stdout).context("invalid Baku scene snapshot")
}

struct Object {
    name: String,
    visible: bool,
    mesh_hash: String,
    matrix_world: [f32; 16],
    material_rgba: [f32; 4],
}

fn take<'a>(input: &mut &'a [u8], size: usize) -> Result<&'a [u8]> {
    let (part, rest) = input
        .split_at_checked(size)
        .context("truncated Baku data")?;
    *input = rest;
    Ok(part)
}

fn apply(world: &mut World, session: &str, mut input: &[u8]) -> Result<usize> {
    let mut scene = Scene::default();
    scene.decode(&mut input)?.context("empty Baku snapshot")?;
    ensure!(input.is_empty(), "unexpected trailing Baku data");
    replace(world, session, &scene)
}

fn instances(session: &str, scene: &Scene) -> Result<BTreeMap<String, Entity>> {
    let source = format!("baku:{session}");
    let mut imported = BTreeMap::new();
    let mut remaining = 500_000usize; // World geometry budget, including repeated instances
    for object in scene.objects.values().filter(|o| o.visible) {
        let mesh = scene.mesh(&object.mesh_hash)?;
        if mesh.indices.is_empty() {
            continue; // wire-only object
        }
        remaining = remaining
            .checked_sub(mesh.indices.len() / 4)
            .context("Baku scene exceeds geometry limit")?;
        let mut hash = DefaultHasher::new();
        (&source, &object.name).hash(&mut hash);
        let id = format!("baku-{:016x}", hash.finish());
        let entity = object.entity(&mesh, &source, scene.frame)?;
        ensure!(imported.insert(id, entity).is_none(), "duplicate object");
    }
    Ok(imported)
}

fn replace(world: &mut World, session: &str, scene: &Scene) -> Result<usize> {
    let mut imported = instances(session, scene)?;
    let source = format!("baku:{session}");
    for id in imported.keys() {
        ensure!(
            world.entities.get(id).is_none_or(|e| e.source == source),
            "entity conflict: {id}"
        );
    }
    // Commit only after checking every object, including instances of shared meshes.
    let count = imported.len();
    let removed: HashSet<_> = world
        .entities
        .iter()
        .filter(|(id, e)| {
            id.starts_with("baku-") && e.source == source && !imported.contains_key(*id)
        })
        .map(|(id, _)| id.clone())
        .collect();
    world.entities.retain(|id, e| {
        e.links.retain(|target| !removed.contains(target));
        // Links are room edits; Baku never sends them.
        if !e.links.is_empty()
            && let Some(updated) = imported.get_mut(id)
        {
            updated.links = std::mem::take(&mut e.links);
        }
        !removed.contains(id)
    });
    world.entities.extend(imported);
    world.selected = world.selected.take().filter(|id| !removed.contains(id));
    Ok(count)
}

struct Geometry<'a> {
    positions: &'a [[u8; 12]],
    indices: &'a [u8],
}

fn triple_bytes(mesh: &mut &[u8]) -> Result<usize> {
    let count = u32::from_le_bytes(take(mesh, 4)?.try_into()?) as usize;
    count.checked_mul(12).context("Baku mesh size overflow")
}

fn geometry(mut mesh: &[u8]) -> Result<Geometry<'_>> {
    let vertices = triple_bytes(&mut mesh)?;
    let triangles = triple_bytes(&mut mesh)?;
    let positions = take(&mut mesh, vertices)?.as_chunks().0;
    take(&mut mesh, vertices)?; // normals
    let indices = take(&mut mesh, triangles)?;
    // Older producers omit the one-byte edge mask per triangle.
    ensure!(
        mesh.is_empty() || mesh.len() == triangles / 12,
        "invalid Baku edge mask length"
    );
    Ok(Geometry { positions, indices })
}

fn y_up(v: Vec3) -> [f32; 3] {
    [v.x, v.z, -v.y]
}

fn srgb(linear: f32) -> u8 {
    let value = if linear <= 0.0031308 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (value * 255.).round() as u8
}

impl Object {
    fn entity(&self, mesh: &Geometry<'_>, source: &str, frame: i64) -> Result<Entity> {
        let transform = Mat4::from_cols_array(&self.matrix_world);
        ensure!(transform.is_finite(), "invalid transform");
        let mut points = Vec::with_capacity(mesh.indices.len() / 4);
        for index in mesh.indices.as_chunks::<4>().0 {
            let i = u32::from_le_bytes(*index) as usize;
            let xyz = mesh.positions.get(i).context("invalid Baku vertex index")?;
            let coords: [[u8; 4]; 3] = bytemuck::cast(*xyz);
            let local = Vec3::from_array(coords.map(f32::from_le_bytes));
            let point = transform.transform_vector3(local);
            ensure!(point.is_finite(), "invalid vertex in {}", self.name);
            points.push(y_up(point));
        }
        let [r, g, b, _] = self.material_rgba.map(srgb);
        Ok(Entity {
            kind: "mesh".into(),
            label: self.name.clone(),
            position: y_up(transform.w_axis.truncate()),
            size: 1.,
            source: source.into(),
            color: format!("#{r:02x}{g:02x}{b:02x}"),
            data: json!({"points":points, "mesh_hash":self.mesh_hash, "frame":frame}),
            ..Entity::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(header: serde_json::Value, mesh: &[u8]) -> Vec<u8> {
        let json = serde_json::to_vec(&header).unwrap();
        let mut bytes = (json.len() as u32).to_be_bytes().to_vec();
        bytes.extend(json);
        bytes.extend(mesh);
        bytes
    }

    fn triangle() -> Vec<u8> {
        let mut mesh = vec![3, 0, 0, 0, 1, 0, 0, 0];
        for value in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
            mesh.extend(value.to_le_bytes());
        }
        mesh.extend([0; 36]);
        mesh.extend([0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 7]);
        packet(
            json!({
                "schema":"baku.scene-delta/1","revision":1,"frame":12,
                "meshes":[{"mesh_hash":"abc","bytes":mesh.len()}],
                "objects":[{"mesh_hash":"abc","name":"Test plane","visible":true,
                    "matrix_world":[2,0,0,0,0,3,0,0,0,0,1,0,1,2,3,1],"material_rgba":[1,0,0,1]}]
            }),
            &mesh,
        )
    }

    #[test]
    fn transformed_triangle_and_session_refresh() {
        let mut world = World::default();
        assert_eq!(apply(&mut world, "a", &triangle()).unwrap(), 1);
        let (id, e) = world.entities.first_key_value().unwrap();
        assert_eq!(e.position, [1., 3., -2.]);
        assert_eq!(e.color, "#ff0000");
        assert_eq!(
            e.data["points"],
            json!([[0., 0., 0.], [2., 0., 0.], [0., 0., -3.]])
        );
        world.selected = Some(id.clone());
        apply(&mut world, "b", &triangle()).unwrap();
        apply(&mut world, "a", &triangle()).unwrap();
        assert_eq!(world.entities.len(), 2);
        assert!(world.selected.is_some());
        let node = Entity {
            kind: "node".into(),
            links: vec![world.selected.clone().unwrap()],
            ..Entity::default()
        };
        world.entities.insert("annotation".into(), node);
        let empty = packet(
            json!({"schema":"baku.scene-delta/1","revision":1,"frame":13,"objects":[],"meshes":[]}),
            &[],
        );
        assert_eq!(apply(&mut world, "a", &empty).unwrap(), 0);
        assert!(world.selected.is_none());
        assert_eq!(world.entities.len(), 2);
        assert!(world.entities["annotation"].links.is_empty());
        assert!(world.entities.values().any(|e| e.source == "baku:b"));
        crate::model::validate(&world).unwrap();
    }

    #[test]
    fn refresh_preserves_room_links_except_removed_targets() -> Result<()> {
        let mut world = World::default();
        apply(&mut world, "a", &triangle())?;
        let id = world.entities.keys().next().unwrap().clone();
        apply(&mut world, "b", &triangle())?;
        let other = world.entities.keys().find(|k| **k != id).unwrap().clone();
        let entity = world.entities.get_mut(&id).unwrap();
        entity.links.push(other.clone());
        apply(&mut world, "a", &triangle())?;
        assert_eq!(world.entities[&id].links, [other]);
        let empty = packet(
            json!({"schema":"baku.scene-delta/1","revision":1,"frame":1,"objects":[],"meshes":[]}),
            &[],
        );
        apply(&mut world, "b", &empty)?;
        assert!(world.entities[&id].links.is_empty());
        crate::model::validate(&world)
    }

    #[test]
    fn edge_masks_must_cover_exactly_one_byte_per_triangle_or_be_absent() {
        let mut mesh = vec![0; 8 + 2 * 12];
        mesh[4] = 2;
        assert!(geometry(&mesh).is_ok());
        mesh.push(7);
        assert!(geometry(&mesh).is_err());
        mesh.push(7);
        assert!(geometry(&mesh).is_ok());
        mesh.push(7);
        assert!(geometry(&mesh).is_err());
    }

    #[test]
    fn malformed_snapshot_leaves_world_intact() {
        let mut world = World::default();
        let mut bytes = triangle();
        apply(&mut world, "a", &bytes).unwrap();
        let before = world.clone();
        let last = bytes.len() - 5;
        bytes[last] = 3;
        assert!(apply(&mut world, "a", &bytes).is_err());
        assert!(apply(&mut world, "a", &bytes[..last]).is_err());
        assert_eq!(world, before);
        assert!(import(&mut world, "--peer").is_err());
    }

    fn delta(revision: u64, objects: serde_json::Value, removed: &[&str]) -> Vec<u8> {
        packet(
            json!({"schema":"baku.scene-delta/1","revision":revision,"objects":objects,"meshes":[],"removed":removed}),
            &[],
        )
    }

    #[test]
    fn stream_merges_partial_updates_and_removals() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = crate::store::Store::new(dir.path().into());
        store.create("room", &World::default())?;
        let matrix = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 7, 8, 9, 1];
        let mut bytes = triangle();
        bytes.extend(delta(
            2,
            json!([{"name":"Test plane","matrix_world":matrix}]),
            &[],
        ));
        let copy = json!({
            "name":"Copy","visible":true,"mesh_hash":"abc",
            "matrix_world":matrix,"material_rgba":[0,1,0,1]
        });
        bytes.extend(delta(3, json!([copy]), &[]));
        bytes.extend(delta(4, json!([]), &["Copy"]));
        // Hiding removes the object; showing it again does not resend the mesh.
        bytes.extend(delta(5, json!([]), &["Test plane"]));
        bytes.extend(delta(
            6,
            json!([{"name":"Test plane","visible":true,"mesh_hash":"abc",
                "matrix_world":matrix,"material_rgba":[0,1,0,1]}]),
            &[],
        ));
        bytes.extend(delta(
            7,
            json!([{"name":"Test plane","material_rgba":[1,0,0,1]}]),
            &[],
        ));
        let mut out = vec![];
        watch::run(&store, "room", "a", &bytes[..], &mut out)?;
        let receipts: Vec<serde_json::Value> = serde_json::Deserializer::from_slice(&out)
            .into_iter()
            .collect::<Result<_, _>>()?;
        assert_eq!(out.iter().filter(|&&b| b == b'\n').count(), 7);
        for (i, count) in [1, 1, 2, 1, 0, 1, 1].into_iter().enumerate() {
            assert_eq!(receipts[i]["revision"], i + 1);
            assert_eq!(receipts[i]["baku_revision"], i + 1);
            assert_eq!(receipts[i]["meshes"], count);
        }
        let world = store.load("room")?;
        let entity = world.entities.values().next().unwrap();
        assert_eq!(entity.position, [7., 9., -8.]);
        assert_eq!(entity.color, "#ff0000");
        assert_eq!(entity.data["frame"], 12);
        assert_eq!(entity.data["points"][1], json!([1., 0., 0.]));
        Ok(())
    }

    #[test]
    fn invalid_delta_stops_before_commit() -> Result<()> {
        for bad in [
            delta(1, json!([]), &["Test plane"]),
            delta(3, json!([]), &["Test plane"]),
            packet(
                json!({"schema":"baku.scene-delta/1","revision":2,"objects":[],
                    "meshes":[{"mesh_hash":"abc","bytes":8}]}),
                &[0; 8],
            ),
            delta(2, json!([{"name":"Test plane","mesh_hash":"missing"}]), &[]),
        ] {
            let dir = tempfile::tempdir()?;
            let store = crate::store::Store::new(dir.path().into());
            store.create("room", &World::default())?;
            let bytes = [triangle(), bad].concat();
            let mut out = vec![];
            assert!(watch::run(&store, "room", "a", &bytes[..], &mut out).is_err());
            let receipt: serde_json::Value = serde_json::from_slice(&out)?;
            assert_eq!(receipt["baku_revision"], 1);
            let world = store.load("room")?;
            assert_eq!(world.revision, 1);
            assert_eq!(
                world.entities.values().next().unwrap().data["mesh_hash"],
                "abc"
            );
        }
        Ok(())
    }

    #[test]
    fn failed_packet_keeps_last_commit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = crate::store::Store::new(dir.path().into());
        store.create("room", &World::default())?;
        let first = triangle();
        let mut bytes = first.clone();
        bytes.extend(delta(2, json!([]), &["Test plane"]));
        bytes.pop();
        let mut out = vec![];
        assert!(watch::run(&store, "room", "a", &bytes[..], &mut out).is_err());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&out)?["revision"],
            1
        );
        let missed_start = packet(
            json!({"schema":"baku.scene-delta/1","revision":2,"frame":2,"objects":[],"meshes":[]}),
            &[],
        );
        for input in [
            &[][..],
            &missed_start,
            &first[..3],
            &first[..first.len() - 1],
            &[255; 4][..],
        ] {
            assert!(watch::run(&store, "room", "a", input, Vec::new()).is_err());
        }
        for invalid in ["../bad", "_bad", ".bad", "", &"a".repeat(65)] {
            assert!(stream(&store, "room", invalid, &[][..]).is_err());
        }
        let saved = store.load("room")?;
        assert_eq!(saved.revision, 1);
        assert_eq!(saved.entities.len(), 1);
        Ok(())
    }
}
