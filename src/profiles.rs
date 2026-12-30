//! Named sets of preferences, each in a file of its own.

use std::{fs, io, path::PathBuf};

use crate::settings::{Settings, settings_folder};

/// The preferences that always exist.
pub const FIRST_NAME: &str = "Default";
const FIRST_FILE: &str = "console.toml";
const FOLDER: &str = "console-profiles";
/// Holds the name of the profile for new windows.
const USUAL_FILE: &str = "usual";
const FILE_ENDING: &str = "toml";
const MAX_NAME_BYTES: usize = 60;

/// Where the profiles are kept.
#[derive(Clone, Debug)]
pub struct Profiles {
    folder: PathBuf,
}

/// Turns a missing file into nothing.
fn if_there<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Returns whether a name can also be the name of a file.
pub fn is_usable(name: &str) -> bool {
    let is_hidden = name.starts_with('.');
    let is_trimmed = !name.is_empty() && name.trim() == name;
    is_trimmed && !is_hidden && name.len() <= MAX_NAME_BYTES && !name.contains(['/', '\0', '\n'])
}

impl Profiles {
    pub fn open() -> io::Result<Self> {
        Ok(Self {
            folder: settings_folder()?,
        })
    }

    #[cfg(test)]
    pub fn in_folder(folder: &std::path::Path) -> Self {
        Self {
            folder: folder.to_owned(),
        }
    }

    pub fn file(&self, name: &str) -> PathBuf {
        if name == FIRST_NAME {
            return self.folder.join(FIRST_FILE);
        }
        self.folder.join(FOLDER).join(format!("{name}.{FILE_ENDING}"))
    }

    /// Lists the names, starting with the one that always exists.
    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in if_there(fs::read_dir(self.folder.join(FOLDER)))?.into_iter().flatten() {
            let file = entry?.path();
            let is_profile = file.extension().is_some_and(|ending| ending == FILE_ENDING);
            let name = file.file_stem().and_then(|name| name.to_str());
            names.extend(name.filter(|name| is_profile && is_usable(name)).map(str::to_owned));
        }
        names.sort_by_key(|name| name.to_lowercase());
        names.insert(0, FIRST_NAME.to_owned());
        Ok(names)
    }

    pub fn has(&self, name: &str) -> bool {
        name == FIRST_NAME || (is_usable(name) && self.file(name).is_file())
    }

    /// Returns the profile for new windows.
    pub fn usual(&self) -> io::Result<String> {
        let name = if_there(fs::read_to_string(self.folder.join(FOLDER).join(USUAL_FILE)))?;
        let name = name.map(|name| name.trim().to_owned());
        Ok(name
            .filter(|name| self.has(name))
            .unwrap_or_else(|| FIRST_NAME.to_owned()))
    }

    pub fn set_usual(&self, name: &str) -> io::Result<()> {
        fs::create_dir_all(self.folder.join(FOLDER))?;
        fs::write(self.folder.join(FOLDER).join(USUAL_FILE), name)
    }

    /// Makes a profile that starts with the preferences of another one, and returns its name.
    pub fn copy(&self, name: &str, settings: &Settings) -> io::Result<String> {
        const FIRST_COPY: u32 = 2;
        fs::create_dir_all(self.folder.join(FOLDER))?;
        let mut names = (FIRST_COPY..).map(|number| format!("{name} {number}"));
        let free = names.find(|name| !self.file(name).exists());
        let free = free.filter(|name| is_usable(name));
        let free = free.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the name is too long"))?;
        settings.save(&self.file(&free))?;
        Ok(free)
    }

    pub fn rename(&self, old: &str, new: &str) -> io::Result<()> {
        let is_usual = self.usual()? == old;
        if !is_usable(new) || new == FIRST_NAME {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "this name cannot be used"));
        }
        if self.file(new).exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "another profile has this name",
            ));
        }
        fs::rename(self.file(old), self.file(new))?;
        if is_usual { self.set_usual(new) } else { Ok(()) }
    }

    pub fn remove(&self, name: &str) -> io::Result<()> {
        if name == FIRST_NAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the first profile always stays",
            ));
        }
        fs::remove_file(self.file(name))
    }
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    #[test]
    fn profiles_are_copied_renamed_and_removed() {
        let folder = env::temp_dir().join(format!("runome-console-profiles-{}", std::process::id()));
        fs::create_dir(&folder).expect("the folder is new");
        let profiles = Profiles::in_folder(&folder);
        assert_eq!(profiles.names().expect("no profile is fine"), [FIRST_NAME]);
        let copy = profiles
            .copy(FIRST_NAME, &Settings::default())
            .expect("the folder is writable");
        assert_eq!(copy, "Default 2");
        profiles.set_usual(&copy).expect("the folder is writable");
        profiles.rename(&copy, "Work").expect("the name is free");
        assert_eq!(profiles.names().expect("the folder is readable"), [FIRST_NAME, "Work"]);
        assert_eq!(profiles.usual().expect("the folder is readable"), "Work");
        assert!(profiles.rename("Work", "../Work").is_err() && profiles.rename("Work", FIRST_NAME).is_err());
        profiles.remove("Work").expect("the profile is there");
        assert_eq!(profiles.usual().expect("the folder is readable"), FIRST_NAME);
        assert!(profiles.remove(FIRST_NAME).is_err());
        fs::remove_dir_all(&folder).expect("the folder can be removed");
    }

    #[test]
    fn names_stay_inside_the_folder() {
        assert!(["Work", "Größe 2", "a.b"].into_iter().all(is_usable));
        assert!(!["", " a", ".a", "a/b", "a\nb"].into_iter().any(is_usable));
    }
}
