use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, SystemTime}};
use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
use gpui_kit::*;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use rf_win::diskusage::{DiskTree, Metric};
use crate::disk_usage::DiskUsageView;
use crate::theme::{self, Palette};

const MAX_CANDIDATES: usize = 1000;
const MIN_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const UNSAFE_ATTRS: u32 = 0x4 | 0x400 | 0x1000 | 0x40000 | 0x400000;

#[derive(Clone)]
struct Candidate {
    path: PathBuf,
    category: &'static str,
    logical: u64,
    allocated: u64,
    modified: u64,
    identity: (u32, u64),
}

fn beneath(path: &Path, root: &Path) -> bool {
    let path = path.to_string_lossy().to_lowercase();
    let root = root.to_string_lossy().to_lowercase();
    let root = root.trim_end_matches('\\');
    !root.is_empty() && (path == root || path.strip_prefix(root).is_some_and(|tail| tail.starts_with('\\')))
}

fn cargo_cache_tag(path: &Path) -> bool {
    use std::io::Read;
    const SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
    if !std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.file_attributes() & UNSAFE_ATTRS == 0) { return false; }
    let mut bytes = [0; 43];
    std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut bytes)).is_ok() && bytes.starts_with(SIGNATURE)
}

fn category(path: &Path, user: &Path, local: &Path, temp: &Path) -> Option<&'static str> {
    if !beneath(path, user) { return None; }
    if beneath(temp, &local.join("Temp")) && beneath(temp, user) && beneath(path, temp) { return Some("Temporales"); }
    for cache in ["D3DSCache", "NVIDIA\\DXCache", "NVIDIA\\GLCache", "AMD\\DxCache"] {
        if beneath(path, &local.join(cache)) { return Some("Caché de shaders"); }
    }
    for cache in ["npm-cache\\_cacache", "pip\\Cache"] {
        if beneath(path, &local.join(cache)) { return Some("Caché de desarrollo"); }
    }
    for browser in ["Google\\Chrome\\User Data", "Microsoft\\Edge\\User Data"] {
        let base = local.join(browser);
        if beneath(path, &base) {
            if let Ok(relative) = path.strip_prefix(&base) {
                if relative.components().nth(1).is_some_and(|c| ["cache", "code cache", "gpucache"].contains(&c.as_os_str().to_string_lossy().to_lowercase().as_str())) {
                    return Some("Caché de navegador");
                }
            }
        }
    }
    for ancestor in path.ancestors() {
        if ancestor.file_name().is_some_and(|n| n.eq_ignore_ascii_case("target"))
            && ancestor.parent().is_some_and(|project| project.join("Cargo.toml").is_file())
            && cargo_cache_tag(&ancestor.join("CACHEDIR.TAG"))
        {
            return Some("Compilaciones de Rust");
        }
        if ancestor.file_name().is_some_and(|n| n.eq_ignore_ascii_case("shadercache"))
            && ancestor.parent().and_then(Path::file_name).is_some_and(|n| n.eq_ignore_ascii_case("steamapps"))
        {
            return Some("Caché de juegos");
        }
    }
    None
}

fn safe_ancestors(path: &Path) -> bool {
    path.is_absolute() && path.ancestors().all(|p| {
        std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & (UNSAFE_ATTRS & !0x4) == 0)
    })
}

fn inspect(path: &Path) -> Option<(u64, u64, (u32, u64))> {
    if !safe_ancestors(path) || rf_win::localized::is_network(path) { return None; }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || SystemTime::now().duration_since(meta.modified().ok()?).ok()? < MIN_AGE {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle}};
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
    if info.nNumberOfLinks != 1 || info.dwFileAttributes & UNSAFE_ATTRS != 0 { return None; }
    let identity = (info.dwVolumeSerialNumber, (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow));
    Some((meta.len(), meta.last_write_time(), identity))
}

fn scan(tree: &DiskTree, under: u32, cancel: &AtomicBool) -> Vec<Candidate> {
    let (Some(user), Some(local), Some(temp)) = (std::env::var_os("USERPROFILE"), std::env::var_os("LOCALAPPDATA"), std::env::var_os("TEMP")) else { return Vec::new() };
    let (user, local, temp) = (PathBuf::from(user), PathBuf::from(local), PathBuf::from(temp));
    let mut found = Vec::new();
    let mut stack = vec![(under, None)];
    while let Some((id, inherited)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || found.len() >= MAX_CANDIDATES { break; }
        let path = tree.path(id);
        if !beneath(&path, &user) && !beneath(&user, &path) { continue; }
        let kind = inherited.or_else(|| category(&path, &user, &local, &temp));
        if tree.is_dir(id) {
            if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_attributes() & (UNSAFE_ATTRS & !0x4) == 0) { continue; }
            stack.extend(tree.children(id).map(|child| (child, kind)));
        } else if let Some(category) = kind {
            if let Some((logical, modified, identity)) = inspect(&path) {
                found.push(Candidate { path, category, logical, allocated: tree.weight(id, Metric::OnDisk), modified, identity });
            }
        }
    }
    found.sort_by(|a,b| b.allocated.cmp(&a.allocated).then(a.path.cmp(&b.path)));
    found
}

pub struct CleanupView {
    parent: WeakEntity<DiskUsageView>,
    entries: Vec<Candidate>,
    selected: Vec<bool>,
    busy: bool,
    cancel: Option<Arc<AtomicBool>>,
    message: String,
}

impl CleanupView {
    pub fn new(parent: WeakEntity<DiskUsageView>) -> Self {
        Self { parent, entries: Vec::new(), selected: Vec::new(), busy: false, cancel: None, message: "Analiza la unidad o carpeta actual para encontrar archivos regenerables de al menos 7 días.".into() }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.busy { return; }
        let Some((tree, under, _)) = self.parent.upgrade().and_then(|p| p.read(cx).search_target()) else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.busy = true;
        self.entries.clear();
        self.selected.clear();
        self.message = "Buscando cachés y archivos temporales...".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let worker = cancel.clone();
            let result = cx.background_executor().spawn(async move { scan(&tree, under, &worker) }).await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                v.cancel = None;
                if cancel.load(Ordering::Relaxed) {
                    v.message = "Búsqueda cancelada.".into();
                } else {
                    v.selected = vec![false; result.len()];
                    v.entries = result;
                    v.message = format!("{} archivos candidatos. Revisa su ubicación y selecciona únicamente los que quieras enviar a la papelera. Máximo {} por análisis.", v.entries.len(), MAX_CANDIDATES);
                }
                cx.notify();
            });
        }).detach();
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy { return; }
        let entries: Vec<_> = self.entries.iter().zip(&self.selected).filter(|(_, selected)| **selected).map(|(c,_)| c.clone()).collect();
        if entries.is_empty() { return; }
        let bytes: u64 = entries.iter().map(|c| c.allocated).sum();
        let me = cx.entity().downgrade();
        crate::prompt::show("Mover a la papelera", Some(format!("Se comprobarán de nuevo {} archivos ({}) y se moverán a la papelera si siguen intactos. El espacio se recupera al vaciarla.", entries.len(), rf_core::format::size(bytes))), None, vec![
            crate::prompt::Button::new("Mover seleccionados", crate::prompt::Kind::Primary, move |_,_,cx| {
                let _ = me.update(cx, |v,cx| v.recycle(entries.clone(),cx));
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ], window, cx);
    }

    fn recycle(&mut self, entries: Vec<Candidate>, cx: &mut Context<Self>) {
        if self.busy { return; }
        self.busy = true;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.message = "Verificando y moviendo archivos...".into();
        cx.notify();
        cx.spawn(async move |this,cx| {
            let worker = cancel.clone();
            let total = entries.len();
            let moved = cx.background_executor().spawn(async move {
                let tracker = Arc::new(rf_win::fileops::Tracker::new(Box::new(|_,_,_| {}), worker.clone()));
                let (Some(user), Some(local), Some(temp)) = (std::env::var_os("USERPROFILE"), std::env::var_os("LOCALAPPDATA"), std::env::var_os("TEMP")) else { return Vec::new() };
                let (user, local, temp) = (PathBuf::from(user), PathBuf::from(local), PathBuf::from(temp));
                let mut moved = Vec::new();
                for candidate in entries {
                    if worker.load(Ordering::Relaxed) { break; }
                    if category(&candidate.path, &user, &local, &temp) != Some(candidate.category) || inspect(&candidate.path) != Some((candidate.logical, candidate.modified, candidate.identity)) { continue; }
                    if rf_win::fastrecycle::recycle(std::slice::from_ref(&candidate.path), &tracker).is_empty() { moved.push(candidate.path); }
                }
                moved
            }).await;
            let _ = this.update(cx, |v,cx| {
                v.busy = false;
                v.cancel = None;
                v.entries.retain(|e| !moved.contains(&e.path));
                v.selected = vec![false;v.entries.len()];
                v.message = format!("{} de {} archivos movidos. Los archivos cambiados o que la papelera no acepta se conservaron.", moved.len(), total);
                crate::disk_usage::forget_deleted(cx, moved);
                cx.notify();
            });
        }).detach();
    }
}

impl Drop for CleanupView {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel { cancel.store(true, Ordering::Relaxed); }
    }
}

impl Render for CleanupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let selected = self.selected.iter().filter(|&&on| on).count();
        let bytes: u64 = self.entries.iter().zip(&self.selected).filter(|(_,on)| **on).map(|(e,_)| e.allocated).sum();
        let action = |id: &'static str, label: String, enabled: bool| div().id(id).px_3().py_1().rounded(theme::RADIUS_SM).bg(p.pressed).text_color(if enabled {p.text} else {p.text_tertiary}).when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(p.hover))).child(label);
        let mut list = v_flex().id("atlas-cleanup-list").flex_1().min_h_0().overflow_y_scroll().gap_1().p_2();
        for (i,e) in self.entries.iter().enumerate() {
            let on = self.selected[i];
            list = list.child(h_flex().id(("atlas-cleanup-row",i)).min_w_0().gap_2().px_2().py_1().rounded(theme::RADIUS_SM).when(on, |d| d.bg(p.selection)).when(!self.busy, |d| d.cursor_pointer().hover(|d| d.bg(p.hover)).on_click(cx.listener(move |v,_,_,cx| { if let Some(value) = v.selected.get_mut(i) { *value = !*value; } cx.notify(); })))
                .child(div().w(px(24.)).text_color(p.accent).child(if on {"✓"} else {"□"}))
                .child(v_flex().flex_1().min_w_0().child(div().text_sm().child(e.category)).child(div().min_w_0().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(e.path.to_string_lossy().into_owned())))
                .child(div().text_sm().text_color(p.text).child(rf_core::format::size(e.allocated))));
        }
        v_flex().size_full().min_h_0().gap_2().p_2()
            .child(div().text_lg().text_color(p.text).child("Limpieza inteligente"))
            .child(div().text_sm().text_color(p.text_secondary).child(self.message.clone()))
            .child(h_flex().flex_wrap().gap_2()
                .child(action("atlas-cleanup-scan","Buscar".into(),!self.busy).when(!self.busy, |d| d.on_click(cx.listener(|v,_,_,cx| v.start(cx)))))
                .child(action("atlas-cleanup-all","Seleccionar visibles".into(),!self.busy).when(!self.busy, |d| d.on_click(cx.listener(|v,_,_,cx| {v.selected.fill(true);cx.notify();}))))
                .child(action("atlas-cleanup-none","Limpiar selección".into(),!self.busy).when(!self.busy, |d| d.on_click(cx.listener(|v,_,_,cx| {v.selected.fill(false);cx.notify();}))))
                .child(action("atlas-cleanup-recycle",format!("Papelera: {selected} · {}",rf_core::format::size(bytes)),!self.busy && selected>0).when(!self.busy && selected>0, |d| d.on_click(cx.listener(|v,_,w,cx| v.confirm(w,cx)))))
                .when(self.busy, |d| d.child(action("atlas-cleanup-cancel","Cancelar".into(),true).on_click(cx.listener(|v,_,_,cx| { if let Some(cancel)=&v.cancel {cancel.store(true,Ordering::Relaxed);} cx.notify(); })))))
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{beneath, cargo_cache_tag, category};
    use std::{path::Path, time::SystemTime};
    #[test]
    fn approved_cache_paths_are_bounded() {
        let user = Path::new(r"C:\Users\Me");
        let local = user.join(r"AppData\Local");
        let temp = local.join("Temp");
        assert_eq!(category(&local.join(r"Temp\old.tmp"),user,&local,&temp),Some("Temporales"));
        assert_eq!(category(&local.join(r"D3DSCache\shader.bin"),user,&local,&temp),Some("Caché de shaders"));
        assert_eq!(category(&user.join(r"Documents\SaveGame\save.dat"),user,&local,&temp),None);
        assert!(!beneath(Path::new(r"C:\Users\Me2\Temp"),user));
        assert_eq!(category(&user.join(r"Documents\personal.txt"),user,&local,&user.join("Documents")),None);
    }
    #[test]
    fn cargo_cache_tag_requires_signature() {
        let path = std::env::temp_dir().join(format!("atlas-cache-tag-{}-{}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::write(&path, b"fake").unwrap();
        assert!(!cargo_cache_tag(&path));
        std::fs::write(&path, b"Signature: 8a477f597d28d172789f06886806bc55\n").unwrap();
        assert!(cargo_cache_tag(&path));
        std::fs::remove_file(path).unwrap();
    }

}
