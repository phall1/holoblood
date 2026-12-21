use super::{Object, check_session, geometry, replace};
use crate::store::Store;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};

const HEADER_LIMIT: usize = 16 << 20;
const CACHE_LIMIT: usize = 128 << 20;
const ITEM_LIMIT: usize = 100_000;

#[derive(Deserialize)]
struct Delta {
    schema: String,
    revision: u64,
    frame: Option<i64>,
    meshes: Vec<Mesh>,
    objects: Vec<Patch>,
    #[serde(default)]
    removed: Vec<String>,
}

#[derive(Deserialize)]
struct Mesh {
    mesh_hash: String,
    bytes: usize,
}

#[derive(Deserialize)]
struct Patch {
    name: String,
    visible: Option<bool>,
    mesh_hash: Option<String>,
    matrix_world: Option<[f32; 16]>,
    material_rgba: Option<[f32; 4]>,
}

impl Patch {
    fn merge(self, old: Option<&Object>) -> Result<Object> {
        ensure!(
            (1..=512).contains(&self.name.len()),
            "invalid Baku object name"
        );
        let mesh_hash = self
            .mesh_hash
            .or_else(|| old.map(|o| o.mesh_hash.clone()))
            .context("missing mesh hash")?;
        ensure!((1..=128).contains(&mesh_hash.len()), "invalid mesh hash");
        Ok(Object {
            name: self.name,
            mesh_hash,
            visible: self
                .visible
                .or_else(|| old.map(|o| o.visible))
                .context("missing visibility")?,
            matrix_world: self
                .matrix_world
                .or_else(|| old.map(|o| o.matrix_world))
                .context("missing transform")?,
            material_rgba: self
                .material_rgba
                .or_else(|| old.map(|o| o.material_rgba))
                .context("missing material")?,
        })
    }
}

#[derive(Default)]
pub(super) struct Scene {
    pub(super) objects: HashMap<String, Object>,
    buffers: HashMap<String, Vec<u8>>,
    pub(super) frame: i64,
    revision: Option<u64>,
}

// EOF is clean only between packets. The length prefix covers just the JSON.
fn header(input: &mut impl BufRead) -> Result<Option<Delta>> {
    if input.fill_buf()?.is_empty() {
        return Ok(None);
    }
    let mut prefix = [0; 4];
    input
        .read_exact(&mut prefix)
        .context("truncated Baku length")?;
    let size = u32::from_be_bytes(prefix) as usize;
    ensure!(size <= HEADER_LIMIT, "Baku header exceeds 16 MiB");
    let mut bytes = vec![0; size];
    input
        .read_exact(&mut bytes)
        .context("truncated Baku header")?;
    let delta: Delta = serde_json::from_slice(&bytes)?;
    ensure!(
        delta.schema == "baku.scene-delta/1",
        "unsupported Baku schema: {}",
        delta.schema
    );
    Ok(Some(delta))
}

impl Scene {
    pub(super) fn decode(&mut self, input: &mut impl BufRead) -> Result<Option<u64>> {
        let Some(delta) = header(input)? else {
            return Ok(None);
        };
        let revision = delta.revision;
        // The watch cursor starts at 1, independently of scene_revision.
        // Skipping even one patch can silently leave stale transforms or objects.
        ensure!(
            self.revision.unwrap_or(0).checked_add(1) == Some(revision),
            "unexpected Baku revision {revision}; restart with a fresh watch"
        );
        self.frame = delta
            .frame
            .or(self.revision.map(|_| self.frame))
            .context("missing initial frame")?;
        self.update_objects(delta.removed, delta.objects)?;
        self.read_meshes(input, delta.meshes)?;
        self.revision = Some(revision);
        Ok(Some(revision))
    }

    pub(super) fn mesh(&self, hash: &str) -> Result<super::Geometry<'_>> {
        geometry(self.buffers.get(hash).context("missing Baku mesh")?)
    }

    fn commit(
        &self,
        store: &Store,
        name: &str,
        source: &str,
        revision: u64,
    ) -> Result<serde_json::Value> {
        // Reload after waiting for the packet to preserve unrelated room edits.
        let mut world = store.load(name)?;
        let count = replace(&mut world, source, self)?;
        let saved = store.commit(name, world.revision, &world)?;
        Ok(json!({
            "source":source,"baku_revision":revision,"revision":saved.revision,
            "meshes":count,"frame":self.frame
        }))
    }

    fn update_objects(&mut self, removed: Vec<String>, patches: Vec<Patch>) -> Result<()> {
        for name in removed {
            self.objects.remove(&name);
        }
        let mut seen = HashSet::new();
        for patch in patches {
            ensure!(seen.insert(patch.name.clone()), "duplicate object");
            let old = self.objects.get(&patch.name);
            let object = patch.merge(old)?;
            self.objects.insert(object.name.clone(), object);
            ensure!(self.objects.len() <= ITEM_LIMIT, "too many Baku objects");
        }
        Ok(())
    }

    fn read_meshes(&mut self, input: &mut impl Read, meshes: Vec<Mesh>) -> Result<()> {
        let mut budget = CACHE_LIMIT;
        ensure!(meshes.len() <= ITEM_LIMIT, "too many Baku meshes");
        for mesh in meshes {
            ensure!(
                (1..=128).contains(&mesh.mesh_hash.len()),
                "invalid mesh hash"
            );
            ensure!(
                !self.buffers.contains_key(&mesh.mesh_hash),
                "duplicate mesh"
            );
            budget = budget
                .checked_sub(mesh.bytes)
                .context("Baku packet exceeds mesh limit")?;
            let mut bytes = vec![0; mesh.bytes];
            input
                .read_exact(&mut bytes)
                .context("truncated Baku mesh")?;
            geometry(&bytes)?;
            self.buffers.insert(mesh.mesh_hash, bytes);
        }
        self.trim_cache()
    }

    fn trim_cache(&mut self) -> Result<()> {
        // A later object can reuse a previously removed mesh without resending it.
        let bytes: usize = self.buffers.values().map(Vec::len).sum();
        if bytes <= CACHE_LIMIT && self.buffers.len() <= ITEM_LIMIT {
            return Ok(());
        }
        let live: HashSet<_> = self.objects.values().map(|o| &o.mesh_hash).collect();
        self.buffers.retain(|hash, _| live.contains(hash));
        ensure!(
            self.buffers.values().map(Vec::len).sum::<usize>() <= CACHE_LIMIT,
            "active Baku meshes exceed 128 MiB"
        );
        Ok(())
    }
}

pub fn stream(store: &Store, name: &str, source: &str, input: impl Read) -> Result<()> {
    run(store, name, source, input, std::io::stdout().lock())
}

pub(super) fn run(
    store: &Store,
    name: &str,
    source: &str,
    input: impl Read,
    mut output: impl Write,
) -> Result<()> {
    check_session(source)?;
    store.load(name)?;
    let mut input = BufReader::new(input);
    let mut scene = Scene::default();
    while let Some(revision) = scene.decode(&mut input)? {
        let receipt = scene.commit(store, name, source, revision)?;
        writeln!(output, "{receipt}")?;
        output.flush()?;
    }
    ensure!(scene.revision.is_some(), "empty Baku stream");
    Ok(())
}
