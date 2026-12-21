use crate::model::{World, validate};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub struct Store {
    root: PathBuf,
}

/// Local watch cursor. Atomic replacement changes the file identity even for
/// equal-size commits within a single filesystem timestamp tick on Unix.
#[derive(Default)]
pub struct Cursor(Option<(std::time::SystemTime, u64, u64)>);

impl Cursor {
    pub fn read(&mut self, store: &Store, name: &str) -> Result<Option<World>> {
        let meta = fs::metadata(store.path(name)?)?;
        #[cfg(unix)]
        let identity = std::os::unix::fs::MetadataExt::ino(&meta);
        #[cfg(not(unix))]
        let identity = 0;
        let stamp = (meta.modified()?, meta.len(), identity);
        if self.0 == Some(stamp) {
            return Ok(None);
        }
        let world = store.load(name)?;
        self.0 = Some(stamp);
        Ok(Some(world))
    }
}

// Publish both generations with a single rename, including during rollback.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {
    current: World,
    previous: Option<World>,
}

fn check_name(name: &str) -> Result<()> {
    ensure!(
        (1..=100).contains(&name.len())
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "invalid session or snapshot name: {name:?}"
    );
    Ok(())
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    // Keep the lock on a stable inode across renames. Dropping the file unlocks it.
    fn lock(&self) -> Result<File> {
        fs::create_dir_all(&self.root)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(".holorune.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    fn path(&self, name: &str) -> Result<PathBuf> {
        check_name(name)?;
        Ok(self.root.join(format!("{name}.session.json")))
    }

    fn snapshot_path(&self, name: &str, key: &str) -> Result<PathBuf> {
        check_name(name)?;
        check_name(key)?;
        ensure!(key != "previous", "snapshot 'previous' is automatic");
        Ok(self.root.join(format!("{name}@{key}.snapshot.json")))
    }

    // Caller holds the store lock, so a leftover staging file is from a crash.
    fn publish(&self, path: &Path, value: &impl Serialize) -> Result<()> {
        let staging = self.root.join(".holorune.pending");
        match fs::remove_file(&staging) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
        let mut out = BufWriter::new(File::create_new(&staging)?);
        serde_json::to_writer(&mut out, value)?;
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        fs::rename(staging, path)?;
        #[cfg(unix)]
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }

    fn session(&self, name: &str) -> Result<Session> {
        let path = self.path(name)?;
        let bytes = fs::read(&path).with_context(|| format!("cannot read session {name:?}"))?;
        let session: Session = serde_json::from_slice(&bytes)?;
        validate(&session.current)?;
        if let Some(previous) = &session.previous {
            validate(previous)?;
        }
        Ok(session)
    }

    pub fn load(&self, name: &str) -> Result<World> {
        let _lock = self.lock()?;
        Ok(self.session(name)?.current)
    }

    pub fn list(&self) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let filename = entry.file_name();
            if let Some(name) = filename
                .to_str()
                .and_then(|s| s.strip_suffix(".session.json"))
                && check_name(name).is_ok()
                && entry.file_type()?.is_file()
            {
                names.push(name.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    /// Preflight for dry runs. Actual creation always rechecks under the lock.
    pub fn check_available(&self, name: &str) -> Result<()> {
        ensure!(
            !self.path(name)?.try_exists()?,
            "session {name:?} already exists"
        );
        Ok(())
    }

    pub fn create(&self, name: &str, world: &World) -> Result<()> {
        let path = self.path(name)?;
        let _lock = self.lock()?;
        ensure!(!path.try_exists()?, "session {name:?} already exists");
        let mut current = world.clone();
        current.revision = 0;
        validate(&current)?;
        self.publish(
            &path,
            &Session {
                current,
                previous: None,
            },
        )
    }

    pub fn commit(&self, name: &str, expected: u64, world: &World) -> Result<World> {
        let _lock = self.lock()?;
        let current = self.session(name)?.current;
        ensure!(
            current.revision == expected,
            "revision conflict: expected {expected}, found {}",
            current.revision
        );
        if current == *world {
            return Ok(current);
        }
        self.advance(name, current, world.clone())
    }

    fn advance(&self, name: &str, previous: World, mut current: World) -> Result<World> {
        current.revision = previous
            .revision
            .checked_add(1)
            .context("revision overflow")?;
        validate(&current)?;
        let session = Session {
            current,
            previous: Some(previous),
        };
        self.publish(&self.path(name)?, &session)?;
        Ok(session.current)
    }

    pub fn snapshot(&self, name: &str, key: &str) -> Result<()> {
        let path = self.snapshot_path(name, key)?;
        let _lock = self.lock()?;
        let current = self.session(name)?.current;
        self.publish(&path, &current)
    }

    fn saved(&self, name: &str, key: &str, previous: Option<World>) -> Result<World> {
        if key == "previous" {
            return previous.context("no previous revision");
        }
        let bytes = fs::read(self.snapshot_path(name, key)?)
            .with_context(|| format!("cannot read snapshot {key:?}"))?;
        let world = serde_json::from_slice(&bytes)?;
        validate(&world)?;
        Ok(world)
    }

    pub fn read_snapshot(&self, name: &str, key: &str) -> Result<World> {
        Ok(self.comparison(name, key)?.0)
    }

    pub fn comparison(&self, name: &str, key: &str) -> Result<(World, World)> {
        let _lock = self.lock()?;
        let session = self.session(name)?;
        Ok((self.saved(name, key, session.previous)?, session.current))
    }

    pub fn restore(&self, name: &str, key: &str) -> Result<World> {
        let _lock = self.lock()?;
        let session = self.session(name)?;
        let mut saved = self.saved(name, key, session.previous)?;
        saved.revision = session.current.revision;
        if saved == session.current {
            return Ok(saved);
        }
        self.advance(name, session.current, saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durable_rollback_and_named_snapshots() -> Result<()> {
        let root = tempfile::tempdir()?;
        let store = Store::new(root.path().into());
        let mut world = World {
            revision: 42,
            ..World::default()
        };
        store.create("z", &world)?;
        store.create("a", &world)?;
        assert!(store.create("z", &world).is_err());
        assert!(store.restore("z", "previous").is_err());
        assert!(store.snapshot("z", "previous").is_err());
        assert!(store.snapshot("z", "../escape").is_err());
        assert!(store.create("../escape", &world).is_err());
        store.snapshot("z", "start")?;
        world.time = 3.;
        let changed = store.commit("z", 0, &world)?;
        assert_eq!(changed.revision, 1);
        let reopened = Store::new(root.path().into());
        assert_eq!(reopened.list()?, ["a", "z"]);
        assert_eq!(reopened.load("z")?, changed);
        verify_rollback(&reopened, changed)
    }

    fn verify_rollback(reopened: &Store, changed: World) -> Result<()> {
        let restored = reopened.restore("z", "previous")?;
        assert_eq!((restored.time, restored.revision), (0., 2));
        assert_eq!(reopened.read_snapshot("z", "previous")?, changed);
        assert_eq!(reopened.restore("z", "previous")?.time, 3.);
        assert_eq!(reopened.restore("z", "start")?.revision, 4);
        assert_eq!(reopened.load("z")?.time, 0.);
        Ok(())
    }

    #[test]
    fn rejects_invalid_persisted_worlds() -> Result<()> {
        let root = tempfile::tempdir()?;
        let store = Store::new(root.path().into());
        store.create("a", &World::default())?;
        let invalid = br#"{"camera":{"distance":-1}}"#;
        fs::write(store.snapshot_path("a", "bad")?, invalid)?;
        assert!(store.read_snapshot("a", "bad").is_err());
        assert!(store.restore("a", "bad").is_err());
        assert_eq!(store.load("a")?.revision, 0);
        fs::write(
            store.path("a")?,
            br#"{"current":{"camera":{"distance":-1}}}"#,
        )?;
        assert!(store.load("a").is_err());
        Ok(())
    }

    #[test]
    fn competing_writers_cannot_both_commit() -> Result<()> {
        let root = tempfile::tempdir()?;
        let store = Store::new(root.path().into());
        store.create("a", &World::default())?;
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let write = || {
                barrier.wait();
                store.commit(
                    "a",
                    0,
                    &World {
                        time: 1.,
                        ..World::default()
                    },
                )
            };
            let other = scope.spawn(write);
            assert_ne!(write().is_ok(), other.join().unwrap().is_ok());
        });
        assert_eq!(store.load("a")?.revision, 1);
        Ok(())
    }
}
