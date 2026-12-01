use std::{
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use tempfile::NamedTempFile;

use crate::editor::{Editor, MAX_FILE_BYTES};

pub(crate) struct EditorFile {
    path: PathBuf,
    saved: Option<String>,
}

struct OnDisk {
    contents: String,
    permissions: Permissions,
}

impl EditorFile {
    pub(crate) fn open(path: &Path) -> io::Result<(Self, Editor)> {
        let name = path.file_name().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "the editor path needs a file name",
            )
        })?;
        let parent = directory(path).canonicalize()?;
        let path = parent.join(name);
        let saved = read(&path)?.map(|file| file.contents);
        let mut file = Self { path, saved };
        let editor = if let Some(contents) = &file.saved {
            Editor::from_document(contents)
                .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))?
        } else {
            let editor = Editor::default();
            file.save(editor.document())?;
            editor
        };
        Ok((file, editor))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn save(&mut self, contents: String) -> io::Result<()> {
        if self.saved.as_deref() == Some(contents.as_str()) {
            return Ok(());
        }
        let existing = self.current()?;
        let parent = directory(&self.path);
        let mut staged = NamedTempFile::new_in(parent)?;
        staged.write_all(contents.as_bytes())?;
        if let Some(existing) = existing {
            staged.as_file().set_permissions(existing.permissions)?;
        }
        staged.as_file().sync_all()?;
        if self.current()?.is_some() {
            staged.persist(&self.path)?;
        } else {
            staged.persist_noclobber(&self.path)?;
        }
        self.saved = Some(contents);
        File::open(parent)?.sync_all()
    }

    fn current(&self) -> io::Result<Option<OnDisk>> {
        let file = read(&self.path)?;
        if file.as_ref().map(|data| &data.contents) != self.saved.as_ref() {
            return Err(io::Error::other("the document changed on disk"));
        }
        Ok(file)
    }
}

fn directory(path: &Path) -> &Path {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn read(path: &Path) -> io::Result<Option<OnDisk>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the editor path must be a regular file",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    let mut contents = String::new();
    file.take((MAX_FILE_BYTES + 1) as u64)
        .read_to_string(&mut contents)?;
    if contents.len() > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the document exceeds the editor's file size limit",
        ));
    }
    Ok(Some(OnDisk {
        contents,
        permissions: metadata.permissions(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_sample_saves_edits_and_reopens_them() {
        let dir = tempfile::tempdir().expect("create workspace directory");
        let path = dir.path().join("notes.md");
        let (mut file, mut editor) = EditorFile::open(&path).expect("seed editor");
        assert_eq!(
            fs::read_to_string(&path).expect("read seed"),
            editor.document()
        );
        assert!(editor.key(107, true));
        assert!(editor.key(50, true));
        file.save(editor.document()).expect("save edited document");
        let (_, reopened) = EditorFile::open(&path).expect("reopen");
        assert_eq!(reopened.document(), editor.document());
        assert!(reopened.document().starts_with("# Workspace notesm\n"));
    }

    #[test]
    fn preserves_external_changes_and_rejects_invalid_files_unchanged() {
        let dir = tempfile::tempdir().expect("create workspace directory");
        let path = dir.path().join("notes.md");
        fs::write(&path, "original\n").expect("write original");
        let (mut file, _) = EditorFile::open(&path).expect("open original");
        fs::write(&path, "external edit\n").expect("write external changes");
        let error = file
            .save("editor change\n".into())
            .expect_err("detect conflict");
        assert!(error.to_string().contains("changed on disk"));
        assert_eq!(
            fs::read_to_string(&path).expect("read external changes"),
            "external edit\n"
        );
        for content in [
            "Unicode: é\n".into(),
            "a".repeat(MAX_FILE_BYTES + 1),
            "CRLF\r\n".into(),
        ] {
            fs::write(&path, &content).expect("write unsupported document");
            assert!(EditorFile::open(&path).is_err());
            assert_eq!(
                fs::read_to_string(&path).expect("read original data"),
                content
            );
        }
    }
}
