//! One ephemeral operator session and login-attempt window for a gateway run.
//! The launcher owns the private directory. No state survives launcher restart.
use crate::gateway::Sessions;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub enum SessionStore {
    Memory(Sessions),
    Shared(PathBuf),
}
impl Default for SessionStore {
    fn default() -> Self {
        Self::Memory(Sessions::default())
    }
}
impl SessionStore {
    /// Called by the trading application before publishing its private socket.
    pub fn create(directory: &Path) -> io::Result<Self> {
        let _lock = crate::lock_directory(directory)?;
        let file = directory.join("trade-session.json");
        if !file.try_exists()? {
            Self::publish(&file, &Sessions::default())?;
        }
        Self::attach(directory)
    }
    /// A reader attaching to a running gateway never creates replacement state.
    pub fn attach(directory: &Path) -> io::Result<Self> {
        let path = directory.join("trade-session.json");
        Self::load(&path)?;
        Ok(Self::Shared(path))
    }
    fn load(path: &Path) -> io::Result<Sessions> {
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
    fn publish(path: &Path, state: &Sessions) -> io::Result<()> {
        let mut temp = NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        serde_json::to_writer(&mut temp, state)?;
        temp.persist(path)?;
        Ok(())
    }
    pub fn read<T>(&self, project: impl FnOnce(&Sessions) -> T) -> io::Result<T> {
        match self {
            Self::Memory(state) => Ok(project(state)),
            Self::Shared(path) => Ok(project(&Self::load(path)?)),
        }
    }
    pub fn update<T>(&mut self, change: impl FnOnce(&mut Sessions) -> T) -> io::Result<T> {
        match self {
            Self::Memory(state) => Ok(change(state)),
            Self::Shared(path) => {
                let _lock =
                    crate::lock_directory(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
                let mut state = Self::load(path)?;
                let before = state.clone();
                let result = change(&mut state);
                if before != state {
                    Self::publish(path, &state)?;
                }
                Ok(result)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_admissions_replacement_and_expiry_are_visible_across_handles() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = SessionStore::create(dir.path()).unwrap();
        let observed = SessionStore::attach(dir.path()).unwrap();
        let accepted = std::thread::scope(|threads| {
            let jobs = (0..32)
                .map(|_| {
                    threads.spawn(|| {
                        SessionStore::attach(dir.path())
                            .unwrap()
                            .update(|s| s.admit(10.))
                            .unwrap()
                    })
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|j| j.join().unwrap() as usize)
                .sum::<usize>()
        });
        assert_eq!(accepted, 10);
        writer
            .update(|s| s.replace("owner".into(), "csrf".into(), 10.))
            .unwrap();
        assert!(observed.read(|s| s.valid("owner", 11.).is_some()).unwrap());
        let mut other = SessionStore::attach(dir.path()).unwrap();
        other
            .update(|s| s.replace("next".into(), "new".into(), 12.))
            .unwrap();
        writer.update(|s| s.revoke("owner")).unwrap();
        assert!(observed
            .read(|s| s.valid("owner", 13.).is_none() && s.valid("next", 13.).is_some())
            .unwrap());
        writer.update(|s| s.expire(12. + 8. * 3600.)).unwrap();
        assert!(observed.read(|s| s.valid("next", 13.).is_none()).unwrap());
        fs::write(dir.path().join("trade-session.json"), b"invalid").unwrap();
        assert!(writer.update(|s| s.admit(13.)).is_err());
    }
}
