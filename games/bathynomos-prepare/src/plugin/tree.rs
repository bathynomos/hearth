//! A folder that a plugin gives, or is: only files and folders, with names that every
//! computer can keep.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use bathynomos_id::is_storable;

use crate::names::is_device;

/// Deepest folder in a folder.
const DEPTH_LIMIT: usize = 32;

/// Why a folder is refused.
#[derive(Debug, thiserror::Error)]
pub enum TreeError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("{0} is neither a file nor a folder")]
    Special(String),
    #[error("{0} is a name that not every computer can keep")]
    Name(String),
    #[error("{0} differs from another name only in case")]
    Case(String),
}

/// The paths of all the files below `folder`, with `/` between the names, in order.
pub(super) fn files(folder: &Path) -> Result<Vec<String>, TreeError> {
    let mut files = Vec::new();
    let mut names = Names::default();
    let mut pending = vec![(folder.to_owned(), String::new())];
    while let Some((folder, parent)) = pending.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let path = format!("{parent}{}", name.to_string_lossy());
            if name.to_str().is_none() {
                return Err(TreeError::Name(path));
            }
            names.add(&path)?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push((entry.path(), format!("{path}/")));
            } else if kind.is_file() {
                files.push(path);
            } else {
                return Err(TreeError::Special(path));
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The paths below a folder, by what they are in lower case.
#[derive(Default)]
pub(super) struct Names(HashMap<String, String>);

impl Names {
    /// Adds the path of a file or a folder, unless not every computer can keep it beside the
    /// others.
    pub(super) fn add(&mut self, path: &str) -> Result<(), TreeError> {
        let is_kept = is_storable(path)
            && path.split('/').count() <= DEPTH_LIMIT
            && path.split('/').all(is_kept_by_windows);
        if !is_kept {
            return Err(TreeError::Name(path.to_owned()));
        }
        // The folders on the way too, which an archive does not always name.
        let ends = path.match_indices('/').map(|(end, _)| end);
        for end in ends.chain([path.len()]) {
            let part = &path[..end];
            let first = self.0.entry(part.to_lowercase());
            if first.or_insert_with(|| part.to_owned()) != part {
                return Err(TreeError::Case(path.to_owned()));
            }
        }
        Ok(())
    }
}

fn is_kept_by_windows(name: &str) -> bool {
    !is_device(name)
        && !name.ends_with(['.', ' '])
        && !name.contains(['<', '>', ':', '"', '|', '?', '*'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_a_folder_are_listed() -> Result<(), TreeError> {
        let folder = tempfile::tempdir()?;
        fs::create_dir_all(folder.path().join("b/c"))?;
        for file in ["b/c/d", "a", "b/e.txt"] {
            fs::write(folder.path().join(file), "")?;
        }
        assert_eq!(files(folder.path())?, ["a", "b/c/d", "b/e.txt"]);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_refused() -> Result<(), TreeError> {
        let folder = tempfile::tempdir()?;
        std::os::unix::fs::symlink("/", folder.path().join("link"))?;
        assert!(matches!(files(folder.path()), Err(TreeError::Special(_))));
        Ok(())
    }

    #[test]
    fn names_that_a_computer_refuses_are_refused() {
        for name in [
            "a:b", "nul", "Con.txt", "com1", "a.", "a ", "b/a?", "a\\b", "..",
        ] {
            let added = Names::default().add(name);
            assert!(matches!(added, Err(TreeError::Name(_))), "{name}");
        }
        for name in ["console", "com", "com10", "a.b", ".a", "é"] {
            assert!(Names::default().add(name).is_ok(), "{name}");
        }
        let mut names = Names::default();
        assert!(names.add("a/File").is_ok());
        assert!(matches!(names.add("a/file"), Err(TreeError::Case(_))));
        assert!(names.add("b/file").is_ok());
        assert!(matches!(names.add("B/other"), Err(TreeError::Case(_))));
    }
}
