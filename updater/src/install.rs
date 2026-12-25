use crate::{VerifiedManifest, verified_package};
use std::{fs::OpenOptions, io, os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}, io::AsRawHandle}, path::{Path, PathBuf}};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    Storage::FileSystem::{GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE},
    System::Threading::{WaitForSingleObject, GetExitCodeProcess, INFINITE},
    UI::{Shell::{ShellExecuteExW, SHELLEXECUTEINFOW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS}, WindowsAndMessaging::SW_SHOWNORMAL},
};

fn final_path(file: &std::fs::File) -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 32_768];
    let count = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle().cast(), buffer.as_mut_ptr(), buffer.len() as u32, FILE_NAME_NORMALIZED) } as usize;
    if count == 0 || count >= buffer.len() { return Err(io::Error::last_os_error()); }
    use std::os::windows::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..count])))
}

pub fn apply(directory: &Path, manifest: &VerifiedManifest) -> io::Result<()> {
    let directory = directory.canonicalize()?;
    let held_directory = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(&directory)?;
    let metadata = held_directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 || final_path(&held_directory)? != directory {
        return Err(io::Error::other("invalid update staging directory"));
    }
    let package = verified_package(&directory, manifest)?;
    let path = directory.join(&manifest.manifest().file);
    if final_path(&package)? != path { return Err(io::Error::other("update package path changed")); }
    let local = path.to_str().and_then(|value| value.strip_prefix(r"\\?\"))
        .filter(|value| value.as_bytes().get(1) == Some(&b':'))
        .ok_or_else(|| io::Error::other("update package must be on a local Windows drive"))?;
    let code = run_elevated(local, "/S");
    drop(package);
    drop(held_directory);
    let code = code?;
    if code != 0 { return Err(io::Error::other(format!("installer did not complete ({code})"))); }
    Ok(())
}

/// starts `file` asking Windows for administrator rights and returns its exit code once it ends
pub fn run_elevated(file: &str, parameters: &str) -> io::Result<u32> {
    let file: Vec<u16> = std::ffi::OsStr::new(file).encode_wide().chain(Some(0)).collect();
    let parameters: Vec<u16> = std::ffi::OsStr::new(parameters).encode_wide().chain(Some(0)).collect();
    let verb: Vec<u16> = "runas".encode_utf16().chain(Some(0)).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) } == 0 { return Err(io::Error::last_os_error()); }
    if info.hProcess.is_null() { return Err(io::Error::other("elevated process unavailable")); }
    let waited = unsafe { WaitForSingleObject(info.hProcess, INFINITE) };
    let mut code = 1u32;
    let status = unsafe { GetExitCodeProcess(info.hProcess, &mut code) };
    unsafe { CloseHandle(info.hProcess); }
    if waited != WAIT_OBJECT_0 || status == 0 { return Err(io::Error::other("elevated process did not finish")); }
    Ok(code)
}
