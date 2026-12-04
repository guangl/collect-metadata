use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

use cap_std::{ambient_authority, fs::Dir};
use serde::Serialize;

const MAX_ENTRIES: usize = 10_000;
const READ_ERROR: &str = "无法读取目录，请检查目录是否存在、已挂载且有读取权限。";

#[derive(Serialize)]
pub struct FolderListing {
    root: String,
    entries: Vec<FolderEntry>,
}

#[derive(Serialize)]
struct FolderEntry {
    name: String,
    directory: bool,
}

pub fn load_root(config: &Path) -> Result<Option<PathBuf>, String> {
    match fs::read(config) {
        Ok(data) => serde_json::from_slice::<PathBuf>(&data)
            .map(Some)
            .map_err(|_| "已保存的文件夹路径无效，请重新打开文件夹。".into()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取上次打开的文件夹设置。".into()),
    }
}

pub fn save_root(config: &Path, root: &Path) -> Result<(), String> {
    let save = || -> Result<(), Box<dyn std::error::Error>> {
        let parent = config.parent().ok_or("invalid config path")?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(&mut file, root)?;
        file.flush()?;
        file.persist(config)?;
        Ok(())
    };
    save().map_err(|_| "无法保存文件夹设置。".into())
}

fn relative_path(segments: &[String]) -> Result<PathBuf, String> {
    if segments.len() > 128 {
        return Err("文件夹路径无效。".into());
    }
    let mut relative = PathBuf::from(".");
    for segment in segments {
        let mut parts = Path::new(segment).components();
        if !matches!((parts.next(), parts.next()), (Some(Component::Normal(name)), None) if name == std::ffi::OsStr::new(segment))
        {
            return Err("只允许浏览已打开文件夹内的子目录。".into());
        }
        relative.push(segment);
    }
    Ok(relative)
}

fn open_root(root: &Path) -> Result<Dir, String> {
    if !root.is_absolute() {
        return Err("文件夹路径无效。".into());
    }
    Dir::open_ambient_dir(root, ambient_authority()).map_err(|_| READ_ERROR.into())
}

pub fn list(root: &Path, segments: &[String]) -> Result<FolderListing, String> {
    let relative = relative_path(segments)?;
    let directory = open_root(root)?;
    let mut entries = Vec::new();
    for (index, entry) in directory
        .read_dir(relative)
        .map_err(|_| READ_ERROR)?
        .enumerate()
    {
        if index == MAX_ENTRIES {
            return Err("这个目录超过 10,000 个条目，请直接打开较小的子目录。".into());
        }
        let entry = entry.map_err(|_| READ_ERROR)?;
        let kind = entry.file_type().map_err(|_| READ_ERROR)?;
        if (kind.is_file() || kind.is_dir())
            && let Ok(name) = entry.file_name().into_string()
        {
            entries.push(FolderEntry {
                name,
                directory: kind.is_dir(),
            });
        }
    }
    entries.sort_unstable_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(FolderListing {
        root: root.to_string_lossy().into_owned(),
        entries,
    })
}

pub fn preview(root: &Path, segments: &[String]) -> Result<crate::FolderSelection, String> {
    let relative = relative_path(segments)?;
    let directory = open_root(root)?
        .open_dir(&relative)
        .map_err(|_| READ_ERROR)?;
    let display = if segments.is_empty() {
        root.to_path_buf()
    } else {
        root.join(relative)
    };
    crate::preview_native_open_folder(&directory, &display)
}

pub fn poster(root: &Path, segments: &[String], directory: bool) -> Option<Vec<u8>> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let target = relative_path(segments).ok()?;
    let root = open_root(root).ok()?;
    let metadata = root.symlink_metadata(&target).ok()?;
    let (parent, names) = if directory && metadata.is_dir() {
        (
            target.as_path(),
            vec!["poster".to_owned(), "folder".to_owned(), "cover".to_owned()],
        )
    } else if !directory && metadata.is_file() {
        let stem = target.file_stem()?.to_str()?;
        (
            target.parent()?,
            vec![format!("{stem}-poster"), stem.to_owned()],
        )
    } else {
        return None;
    };
    for name in names {
        for ext in ["jpg", "jpeg", "png", "webp"] {
            let path = parent.join(format!("{name}.{ext}"));
            if !root
                .symlink_metadata(&path)
                .is_ok_and(|info| info.is_file() && info.len() <= LIMIT)
            {
                continue;
            }
            let mut data = Vec::new();
            if let Ok(file) = root.open(&path)
                && file.take(LIMIT + 1).read_to_end(&mut data).is_ok()
                && data.len() as u64 <= LIMIT
            {
                return Some(data);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_selected_root_and_lists_only_its_contents() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap().join("media");
        let config = temp.path().join("config/root.json");
        fs::create_dir_all(root.join("Movies")).unwrap();
        fs::write(root.join("Movies/Arrival.mkv"), []).unwrap();
        fs::write(root.join("Movies/Arrival-poster.jpg"), b"film cover").unwrap();
        fs::write(root.join("Movies/folder.png"), b"folder cover").unwrap();
        fs::write(root.join("poster.jpg"), []).unwrap();
        assert_eq!(load_root(&config).unwrap(), None);
        save_root(&config, &root).unwrap();
        assert_eq!(load_root(&config).unwrap(), Some(root.clone()));
        let contents = list(&root, &[]).unwrap().entries;
        assert_eq!(
            contents
                .iter()
                .map(|entry| (entry.name.as_str(), entry.directory))
                .collect::<Vec<_>>(),
            [("Movies", true), ("poster.jpg", false)]
        );
        assert_eq!(
            preview(&root, &["Movies".into()]).unwrap().preview.works[0].query,
            "Arrival"
        );
        assert!(
            list(&root, &["Movies".into()])
                .unwrap()
                .entries
                .iter()
                .any(|entry| entry.name == "Arrival.mkv")
        );
        assert_eq!(
            poster(&root, &["Movies".into()], true).as_deref(),
            Some(&b"folder cover"[..])
        );
        assert_eq!(
            poster(&root, &["Movies".into(), "Arrival.mkv".into()], false).as_deref(),
            Some(&b"film cover"[..])
        );
        for escape in ["..", "/", "Movies/.."] {
            assert!(list(&root, &[escape.into()]).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(temp.path(), root.join("escape")).unwrap();
            assert!(list(&root, &["escape".into()]).is_err());
            assert!(poster(&root, &["escape".into()], true).is_none());
            assert_eq!(list(&root, &[]).unwrap().entries.len(), 2);
        }
    }
}
