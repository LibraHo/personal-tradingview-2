//! One ephemeral operator session and login-attempt window for a gateway run.
//! The launcher owns the private directory. No state survives launcher restart.
use crate::gateway::Sessions;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub struct SharedSessions(PathBuf);
impl SharedSessions {
    pub fn attach(directory: &Path) -> io::Result<Self> {
        let handle = Self(directory.join("trade-session.json"));
        handle.load()?;
        Ok(handle)
    }
    fn load(&self) -> io::Result<Sessions> {
        Ok(serde_json::from_slice(&fs::read(&self.0)?)?)
    }
    fn directory(&self) -> io::Result<&Path> {
        self.0
            .parent()
            .ok_or_else(|| io::ErrorKind::InvalidInput.into())
    }
    fn publish(&self, state: &Sessions) -> io::Result<()> {
        let mut temp = NamedTempFile::new_in(self.directory()?)?;
        serde_json::to_writer(&mut temp, state)?;
        temp.persist(&self.0)?;
        Ok(())
    }
    pub fn read<T>(&self, project: impl FnOnce(&Sessions) -> T) -> io::Result<T> {
        Ok(project(&self.load()?))
    }
    pub fn update<T>(&self, change: impl FnOnce(&mut Sessions) -> T) -> io::Result<T> {
        let _lock = crate::lock_directory(self.directory()?)?;
        let mut state = self.load()?;
        let before = state.clone();
        let result = change(&mut state);
        if before != state {
            self.publish(&state)?;
        }
        Ok(result)
    }
}

pub enum SessionStore {
    Memory(Sessions),
    Shared(SharedSessions),
}
impl Default for SessionStore {
    fn default() -> Self {
        Self::Memory(Sessions::default())
    }
}
impl SessionStore {
    pub fn create(directory: &Path) -> io::Result<Self> {
        let _lock = crate::lock_directory(directory)?;
        let handle = SharedSessions(directory.join("trade-session.json"));
        if !handle.0.try_exists()? {
            handle.publish(&Sessions::default())?;
        }
        handle.load()?;
        Ok(Self::Shared(handle))
    }
    pub fn read<T>(&self, project: impl FnOnce(&Sessions) -> T) -> io::Result<T> {
        match self {
            Self::Memory(s) => Ok(project(s)),
            Self::Shared(s) => s.read(project),
        }
    }
    pub fn update<T>(&mut self, change: impl FnOnce(&mut Sessions) -> T) -> io::Result<T> {
        match self {
            Self::Memory(s) => Ok(change(s)),
            Self::Shared(s) => s.update(change),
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
        let observed = SharedSessions::attach(dir.path()).unwrap();
        let accepted = std::thread::scope(|threads| {
            let jobs = (0..32)
                .map(|_| {
                    threads.spawn(|| {
                        SharedSessions::attach(dir.path())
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
        let other = SharedSessions::attach(dir.path()).unwrap();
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
