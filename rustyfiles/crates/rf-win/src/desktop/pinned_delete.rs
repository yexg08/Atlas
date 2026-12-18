use std::{io, path::{Path, PathBuf}};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, DELETE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfoEx, GetFileInformationByHandle,
    OPEN_EXISTING, SetFileInformationByHandle,
};
use windows::core::HSTRING;

pub(super) struct PinnedItem {
    handle: HANDLE,
    path: PathBuf,
    attributes: u32,
}

impl PinnedItem {
    fn open(path: &Path, access: u32) -> io::Result<Self> {
        let handle = unsafe {
            CreateFileW(&HSTRING::from(path.as_os_str()), access, FILE_SHARE_READ | FILE_SHARE_WRITE,
                None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, None)
        }.map_err(io::Error::other)?;
        let mut item = Self { handle, path: path.to_path_buf(), attributes: 0 };
        let mut information = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(handle, &mut information) }.map_err(io::Error::other)?;
        item.attributes = information.dwFileAttributes;
        Ok(item)
    }

    pub(super) fn directory(path: &Path) -> io::Result<Self> {
        let item = Self::open(path, FILE_READ_ATTRIBUTES.0)?;
        if !item.is_directory() || item.is_reparse() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(item)
    }

    pub(super) fn for_delete(path: &Path) -> io::Result<Self> {
        Self::open(path, DELETE.0 | FILE_READ_ATTRIBUTES.0)
    }

    fn is_directory(&self) -> bool {
        self.attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
    }

    fn is_reparse(&self) -> bool {
        self.attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
    }

    pub(super) fn delete(self) -> io::Result<()> {
        if self.is_directory() && !self.is_reparse() {
            for entry in std::fs::read_dir(&self.path)? {
                Self::for_delete(&entry?.path())?.delete()?;
            }
        }
        let info = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_INFO_EX_FLAGS(FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0),
        };
        unsafe {
            SetFileInformationByHandle(self.handle, FileDispositionInfoEx,
                (&info as *const FILE_DISPOSITION_INFO_EX).cast(), size_of::<FILE_DISPOSITION_INFO_EX>() as u32)
        }.map_err(io::Error::other)
    }
}

impl Drop for PinnedItem {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

#[test]
fn deletes_the_pinned_tree_and_preserves_neighboring_files() {
    let root = std::env::temp_dir().join(format!("atlas-pinned-delete-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let tree = root.join("tree");
    std::fs::create_dir(&tree).unwrap();
    let file = tree.join("readonly.txt");
    std::fs::write(&file, b"fixture").unwrap();
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    let neighbor = root.join("neighbor.txt");
    std::fs::write(&neighbor, b"keep").unwrap();
    let parent = PinnedItem::directory(&root).unwrap();
    let item = PinnedItem::for_delete(&tree).unwrap();
    assert!(std::fs::rename(&tree, root.join("other")).is_err());
    item.delete().unwrap();
    assert!(!tree.exists());
    assert_eq!(std::fs::read(&neighbor).unwrap(), b"keep");
    drop(parent);
    std::fs::remove_file(&neighbor).unwrap();
    std::fs::remove_dir(&root).unwrap();
}
