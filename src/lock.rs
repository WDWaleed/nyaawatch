use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

/// The instance lock (`tick.lock` in the data folder). It is held for as long as the value lives
/// and is released when the value is dropped, or by the system when the process ends.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

impl InstanceLock {
    /// A non-blocking acquire: `Ok(None)` means another holder has the lock. A second handle in the
    /// same process counts as another holder, so a function that is handed a lock must not acquire it again.
    pub fn try_acquire(path: &Path) -> io::Result<Option<InstanceLock>> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(InstanceLock { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_acquire_fails_while_the_first_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data").join("tick.lock");
        let first = InstanceLock::try_acquire(&path).unwrap();
        assert!(first.is_some());
        assert!(InstanceLock::try_acquire(&path).unwrap().is_none());
        assert!(InstanceLock::try_acquire(&path).unwrap().is_none());
        drop(first);
        assert!(InstanceLock::try_acquire(&path).unwrap().is_some());
    }

    #[test]
    fn different_lock_files_do_not_block_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let a = InstanceLock::try_acquire(&dir.path().join("a.lock")).unwrap();
        let b = InstanceLock::try_acquire(&dir.path().join("b.lock")).unwrap();
        assert!(a.is_some() && b.is_some());
    }
}
