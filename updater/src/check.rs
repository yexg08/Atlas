//! the update check as pure rules over a [`Host`] (port of `packaging/atlas-check-updates.ps1`)

use semver::Version;
use std::io;
use std::path::{Path, PathBuf};

/// minutos entre dos comprobaciones automaticas de la misma version instalada
const COOLDOWN_SECONDS: u64 = 10 * 60;

/// instalador mas grande que se acepta
pub const MAX_PACKAGE: u64 = 1 << 30;

/// procesos de atlas files que se cierran y se vuelven a abrir solos
pub const FILES_PROCESSES: [&str; 5] = [
    "rustyfiles.exe",
    "directlook.exe",
    "rustyfiles-shellguard.exe",
    "rustyfiles-launcher.exe",
    "rustyfiles-open.exe",
];

/// procesos de atlas clips (el grabador se vuelve a abrir solo)
pub const CLIPS_PROCESSES: [&str; 2] = [RECORDER, "atlas-clips.exe"];

const RECORDER: &str = "atlas-clips-recorder.exe";

const CENTER: &str = "atlas.exe";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    #[default]
    Stable,
    Test,
}

impl Channel {
    pub fn parse(text: &str) -> Channel {
        if text.trim().eq_ignore_ascii_case("test") { Channel::Test } else { Channel::Stable }
    }

    pub fn name(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Test => "test",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub version: Version,
    pub directory: PathBuf,
}

/// a published release whose manifest signature has already been checked
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub file: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    /// `None` cuando windows no deja leer la ruta (un proceso elevado)
    pub path: Option<PathBuf>,
    pub session: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    Installed,
    Recovered,
    Failed,
}

impl Record {
    pub fn name(self) -> &'static str {
        match self {
            Record::Installed => "installed",
            Record::Recovered => "recovered",
            Record::Failed => "failed",
        }
    }
}

/// everything the check asks of the machine and the network and the person
pub trait Host {
    fn installed(&mut self) -> io::Result<Installed>;
    fn own_directory(&self) -> PathBuf;
    fn privileged_directory(&self) -> PathBuf;
    fn session(&self) -> u32;
    /// version y segundos unix de la ultima comprobacion
    fn last_check(&mut self) -> Option<(String, u64)>;
    fn record_check(&mut self, version: &Version, at: u64);
    fn now(&self) -> u64;
    fn channel(&mut self) -> Channel;
    /// the release a feed offers (`None` means the feed does not exist yet)
    fn published(&mut self, channel: Channel) -> io::Result<Option<Release>>;
    fn processes(&mut self) -> io::Result<Vec<Process>>;
    fn ask(&mut self, text: &str) -> bool;
    fn notify(&mut self, text: &str);
    /// downloads the installer and checks it against the signed manifest
    fn download(&mut self, release: &Release) -> io::Result<()>;
    fn close_files(&mut self) -> io::Result<()>;
    /// ends the recorder (it finishes what it was recording) and closes the library
    fn close_clips(&mut self) -> io::Result<()>;
    fn close_center(&mut self, pid: u32) -> io::Result<()>;
    fn install(&mut self, release: &Release) -> io::Result<()>;
    /// starts the control center (false means it quit before showing a window)
    fn start_center(&mut self) -> bool;
    fn recover(&mut self) -> bool;
    fn start_files(&mut self) -> io::Result<()>;
    fn start_clips(&mut self) -> io::Result<()>;
    fn start_manager(&mut self) -> io::Result<()>;
    /// backup of the settings when the last one is old enough
    fn backup(&mut self);
    fn history(&mut self, version: &Version, record: Record);
    fn wait_a_second(&mut self);
    fn cleanup(&mut self);
}

/// `argus.exe` and its elevated copies and the copies an update left renamed
pub fn is_manager_image(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(stem) = name.strip_suffix(".exe") else { return false };
    if stem == "argus" {
        return true;
    }
    let Some(rest) = stem.strip_prefix("argus-admin").or_else(|| stem.strip_prefix("argus-taskmgr-ui")) else {
        return false;
    };
    if rest.is_empty() || rest == ".old" {
        return true;
    }
    if let Some(number) = rest.strip_prefix(".old-") {
        return !number.starts_with('0') && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    }
    let Some(guid) = rest.strip_prefix('-') else { return false };
    let groups: Vec<&str> = guid.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('\\').to_ascii_lowercase()
}

fn parent_of(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.rsplit_once('\\').map_or_else(String::new, |(parent, _)| parent.to_ascii_lowercase())
}

fn is_version_folder(path: &str) -> bool {
    path.rsplit_once('\\')
        .and_then(|(_, leaf)| leaf.strip_prefix("app-"))
        .is_some_and(|version| plain_version(version).is_some())
}

/// `x.y.z` sin sufijos (es el unico formato que aceptan el instalador y el despachador)
pub fn plain_version(text: &str) -> Option<Version> {
    Version::parse(text).ok().filter(|v| v.pre.is_empty() && v.build.is_empty())
}

/// whether the process is a window of atlas that an update has to deal with
pub fn is_interactive(process: &Process, application: &Path, privileged: &Path, session: u32) -> bool {
    let name = process.name.to_ascii_lowercase();
    let manager = is_manager_image(&name);
    if !manager && name != CENTER && !FILES_PROCESSES.contains(&name.as_str()) && !CLIPS_PROCESSES.contains(&name.as_str()) {
        return false;
    }
    let Some(path) = &process.path else {
        return manager && process.session == session;
    };
    let directory = parent_of(path);
    if directory == lower(application) {
        return true;
    }
    if !manager {
        return false;
    }
    if lower(path).starts_with(&format!("{}\\", lower(privileged))) {
        return true;
    }
    // una version anterior de atlas en la misma carpeta
    let root = directory.rsplit_once('\\').map(|(root, _)| root.to_owned());
    root.is_some_and(|root| root == parent_of(application)) && is_version_folder(&directory)
}

pub fn check_due(last: Option<&(String, u64)>, installed: &Version, now: u64) -> bool {
    match last {
        Some((version, at)) if *version == installed.to_string() => *at > now || now - *at >= COOLDOWN_SECONDS,
        _ => true,
    }
}

/// the newer of the two feeds (the test channel also sees stable releases so a bad test build can be replaced)
pub fn newest(a: Option<Release>, b: Option<Release>) -> Option<Release> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.version > a.version { b } else { a }),
        (a, b) => a.or(b),
    }
}

pub fn find_release(host: &mut dyn Host) -> io::Result<Option<Release>> {
    let stable = host.published(Channel::Stable)?;
    if host.channel() != Channel::Test {
        return Ok(stable);
    }
    // el canal de prueba es opcional (si falla se sigue con la version estable)
    let test = host.published(Channel::Test).unwrap_or(None);
    Ok(newest(stable, test))
}

fn acceptable(release: &Release) -> bool {
    release.file == format!("Atlas-{}-x64-setup.exe", release.version)
        && release.size > 0
        && release.size <= MAX_PACKAGE
        && release.version.pre.is_empty()
        && release.version.build.is_empty()
}

struct Running {
    all: Vec<Process>,
    /// centro abierto en esta sesion (se cierra y se vuelve a abrir)
    center: Option<u32>,
}

impl Running {
    fn look(host: &mut dyn Host, application: &Path, center: Option<u32>) -> io::Result<Running> {
        let privileged = host.privileged_directory();
        let session = host.session();
        let all: Vec<Process> = host
            .processes()?
            .into_iter()
            .filter(|p| is_interactive(p, application, &privileged, session))
            .collect();
        let center = center.or_else(|| {
            let mut centers = all.iter().filter(|p| p.name.eq_ignore_ascii_case(CENTER) && p.session == session);
            let first = centers.next().map(|p| p.pid);
            first.filter(|_| centers.next().is_none())
        });
        Ok(Running { all, center })
    }

    /// whether something is open that the update must not close by itself
    fn blocked(&self, session: u32) -> bool {
        self.all.iter().any(|p| p.session != session || (p.name.eq_ignore_ascii_case(CENTER) && Some(p.pid) != self.center))
    }

    /// Task Manager runs elevated so the installer closes it and the update opens it again
    fn has_manager(&self) -> bool {
        self.all.iter().any(|p| is_manager_image(&p.name))
    }

    fn has(&self, wanted: &str) -> bool {
        self.all.iter().any(|p| p.name.eq_ignore_ascii_case(wanted))
    }

    fn has_clips(&self) -> bool {
        CLIPS_PROCESSES.iter().any(|name| self.has(name))
    }

    fn has_files(&self) -> bool {
        self.all.iter().any(|p| FILES_PROCESSES.iter().any(|name| p.name.eq_ignore_ascii_case(name)))
    }
}

/// what has to be put back when the update stops half way
#[derive(Default)]
struct Closed {
    files: bool,
    recorder: bool,
    center: bool,
    downloaded: bool,
}

/// one check (`automatic` is the scheduled one and stays quiet when there is nothing to say)
pub fn run(host: &mut dyn Host, automatic: bool) -> io::Result<()> {
    let installed = host.installed()?;
    if lower(&installed.directory) != lower(&host.own_directory()) {
        return Ok(());
    }
    let now = host.now();
    if automatic && !check_due(host.last_check().as_ref(), &installed.version, now) {
        return Ok(());
    }
    host.record_check(&installed.version, now);
    if automatic {
        host.backup();
    }

    let release = match find_release(host) {
        Ok(release) => release,
        Err(error) => {
            if !automatic {
                host.notify(&format!("No se pudo buscar actualizaciones. {error}"));
            }
            return Err(error);
        }
    };
    let Some(release) = release else {
        if !automatic {
            host.notify("Todavía no hay una versión publicada.");
        }
        return Ok(());
    };
    if release.version <= installed.version {
        if !automatic {
            host.notify(&format!("Atlas {} está actualizado.", installed.version));
        }
        return Ok(());
    }

    let mut closed = Closed::default();
    let result = update(host, &installed, &release, &mut closed);
    if let Err(error) = &result {
        host.history(&release.version, Record::Failed);
        if !automatic || closed.downloaded || closed.center {
            host.notify(&format!("No se pudo actualizar Atlas. {error}"));
        }
        if closed.files && host.start_files().is_err() {
            host.notify("Abre Atlas Files desde el menú Inicio para continuar.");
        }
        if closed.recorder {
            let _ = host.start_clips();
        }
        if closed.center && !host.start_center() {
            host.notify("Abre Atlas desde el menú Inicio para continuar.");
        }
    }
    host.cleanup();
    result
}

fn failure(message: &str) -> io::Error {
    io::Error::other(message.to_owned())
}

fn update(host: &mut dyn Host, installed: &Installed, release: &Release, closed: &mut Closed) -> io::Result<()> {
    if !acceptable(release) {
        return Err(failure("Paquete inesperado."));
    }
    let session = host.session();
    let running = Running::look(host, &installed.directory, None)?;
    if running.blocked(session) {
        host.notify(&format!(
            "Atlas {} está disponible. Cierra los módulos de Atlas de otras sesiones antes de actualizar. Puedes buscar actualizaciones desde el menú Inicio o esperar a la siguiente comprobación automática.",
            release.version
        ));
        return Ok(());
    }
    let manager = running.has_manager();
    let question = format!(
        "Atlas {} está disponible y su manifiesto es auténtico. Se descargará y verificará el instalador. Atlas Files, el Dock, Task Manager y Atlas Clips se cerrarán temporalmente si están abiertos y Windows solicitará autorización. ¿Actualizar ahora?",
        release.version
    );
    if !host.ask(&question) {
        return Ok(());
    }

    closed.downloaded = true;
    host.download(release)?;

    // se vuelve a mirar (la descarga tarda y pudieron abrir algo)
    let running = Running::look(host, &installed.directory, running.center)?;
    if running.blocked(session) {
        return Err(failure("Cierra los demás centros de Atlas antes de actualizar."));
    }
    if running.has_files() {
        closed.files = true;
        host.close_files()?;
        let mut waited = 0;
        while Running::look(host, &installed.directory, running.center)?.has_files() {
            waited += 1;
            if waited >= 30 {
                return Err(failure("Atlas Files sigue ocupado. Vuelve a intentarlo cuando terminen las operaciones."));
            }
            host.wait_a_second();
        }
    }
    if running.has_clips() {
        closed.recorder = running.has(RECORDER);
        host.close_clips()?;
        let mut waited = 0;
        while Running::look(host, &installed.directory, running.center)?.has_clips() {
            waited += 1;
            if waited >= 30 {
                return Err(failure("Atlas Clips sigue ocupado. Ciérralo y vuelve a intentarlo."));
            }
            host.wait_a_second();
        }
    }
    if let Some(pid) = running.center
        && running.all.iter().any(|p| p.pid == pid)
    {
        host.close_center(pid)?;
        closed.center = true;
    }
    if Running::look(host, &installed.directory, None)?.all.iter().any(|p| !is_manager_image(&p.name)) {
        return Err(failure("Hay módulos de Atlas abiertos."));
    }

    host.install(release)?;
    let updated = host.installed()?;
    if updated.version != release.version {
        return Err(failure("La versión registrada no coincide con la actualización."));
    }
    closed.center = false;
    if host.start_center() {
        host.history(&updated.version, Record::Installed);
        host.notify(&format!("Atlas {} se actualizó correctamente.", updated.version));
    } else {
        if !host.recover() {
            return Err(failure("La nueva versión no inició y no se pudo recuperar la anterior."));
        }
        host.history(&updated.version, Record::Recovered);
        host.notify("Atlas recuperó la versión anterior porque la actualización no pudo iniciar.");
        host.start_center();
    }
    if closed.files {
        closed.files = false;
        if host.start_files().is_err() {
            host.notify("Abre Atlas Files desde el menú Inicio para continuar.");
        }
    }
    if closed.recorder {
        closed.recorder = false;
        // una version recuperada puede no tener grabador
        let _ = host.start_clips();
    }
    if manager && host.start_manager().is_err() {
        host.notify("Abre Atlas Task Manager desde el menú Inicio para continuar.");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
