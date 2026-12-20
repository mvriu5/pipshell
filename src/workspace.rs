use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Workspace {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
}

#[derive(Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct SavedTab {
    pub name: String,
    pub cwd: Option<PathBuf>,
}

pub fn file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|dir| PathBuf::from(dir).join("PipShell").join("tabs.json"))
}

impl Workspace {
    pub fn load(path: &Path) -> Self {
        let mut state: Self = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        state.active = state.active.min(state.tabs.len().saturating_sub(1));
        state
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec_pretty(self)?)?;
        tmp.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_round_trip_and_invalid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tabs.json");
        let state = Workspace {
            active: 1,
            tabs: vec![
                SavedTab {
                    name: "Büro".into(),
                    cwd: Some(dir.path().into()),
                },
                SavedTab::default(),
            ],
        };
        state.save(&path).unwrap();
        assert_eq!(Workspace::load(&path), state);
        Workspace::default().save(&path).unwrap();
        assert!(Workspace::load(&path).tabs.is_empty());
        fs::write(&path, b"{").unwrap();
        assert_eq!(Workspace::load(&path), Workspace::default());
    }
}
