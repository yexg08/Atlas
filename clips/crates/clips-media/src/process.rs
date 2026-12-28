//! buscar programas abiertos

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::PWSTR;

/// numero numero del padre y nombre de cada programa
pub fn all() -> Vec<(u32, u32, String)> {
    let mut found = Vec::new();
    let Ok(list) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return found };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(list, &mut entry) }.is_ok();
    while more {
        let end = entry.szExeFile.iter().position(|letter| *letter == 0).unwrap_or(entry.szExeFile.len());
        found.push((entry.th32ProcessID, entry.th32ParentProcessID, String::from_utf16_lossy(&entry.szExeFile[..end])));
        more = unsafe { Process32NextW(list, &mut entry) }.is_ok();
    }
    let _ = unsafe { CloseHandle(list) };
    found
}

/// el programa principal con ese nombre (los demas suelen ser hijos suyos)
pub fn root_of(name: &str) -> Option<u32> {
    let all = all();
    let same: Vec<&(u32, u32, String)> = all.iter().filter(|(_, _, exe)| exe.eq_ignore_ascii_case(name)).collect();
    same.iter().find(|(_, parent, _)| !same.iter().any(|(id, _, _)| id == parent)).or(same.first()).map(|(id, _, _)| *id)
}

pub fn path_of(process: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok()?;
    let mut buffer = [0_u16; 1024];
    let mut length = buffer.len() as u32;
    let read = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length) };
    let _ = unsafe { CloseHandle(handle) };
    read.ok()?;
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}
