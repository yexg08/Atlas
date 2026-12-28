use super::*;

const APP: &str = r"C:\Program Files\Atlas\app-2.0.5";
const PRIVILEGED: &str = r"C:\Program Files\Atlas System Privileged";

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn process(pid: u32, name: &str, path: Option<&str>, session: u32) -> Process {
    Process { pid, name: name.into(), path: path.map(PathBuf::from), session }
}

fn release(text: &str) -> Release {
    Release { version: version(text), file: format!("Atlas-{text}-x64-setup.exe"), size: 10 }
}

struct Fake {
    installed: Version,
    after_install: Version,
    stable: Option<Release>,
    test: Option<Release>,
    channel: Channel,
    processes: Vec<Process>,
    yes: bool,
    starts: bool,
    fail_install: bool,
    last: Option<(String, u64)>,
    log: Vec<String>,
}

impl Fake {
    fn new() -> Fake {
        Fake {
            installed: version("2.0.5"),
            after_install: version("2.0.6"),
            stable: Some(release("2.0.6")),
            test: None,
            channel: Channel::Stable,
            processes: Vec::new(),
            yes: true,
            starts: true,
            fail_install: false,
            last: None,
            log: Vec::new(),
        }
    }

    fn did(&self, what: &str) -> bool {
        self.log.iter().any(|line| line.starts_with(what))
    }
}

impl Host for Fake {
    fn installed(&mut self) -> io::Result<Installed> {
        Ok(Installed { version: self.installed.clone(), directory: APP.into() })
    }
    fn own_directory(&self) -> PathBuf {
        APP.into()
    }
    fn privileged_directory(&self) -> PathBuf {
        PRIVILEGED.into()
    }
    fn session(&self) -> u32 {
        1
    }
    fn last_check(&mut self) -> Option<(String, u64)> {
        self.last.clone()
    }
    fn record_check(&mut self, version: &Version, at: u64) {
        self.last = Some((version.to_string(), at));
    }
    fn now(&self) -> u64 {
        10_000
    }
    fn channel(&mut self) -> Channel {
        self.channel
    }
    fn published(&mut self, channel: Channel) -> io::Result<Option<Release>> {
        self.log.push(format!("feed {}", channel.name()));
        Ok(match channel {
            Channel::Stable => self.stable.clone(),
            Channel::Test => self.test.clone(),
        })
    }
    fn processes(&mut self) -> io::Result<Vec<Process>> {
        Ok(self.processes.clone())
    }
    fn ask(&mut self, _: &str) -> bool {
        self.log.push("ask".into());
        self.yes
    }
    fn notify(&mut self, text: &str) {
        self.log.push(format!("notify {text}"));
    }
    fn download(&mut self, release: &Release) -> io::Result<()> {
        self.log.push(format!("download {}", release.version));
        Ok(())
    }
    fn close_files(&mut self) -> io::Result<()> {
        self.log.push("close files".into());
        self.processes.retain(|p| !FILES_PROCESSES.contains(&p.name.as_str()));
        Ok(())
    }
    fn close_clips(&mut self) -> io::Result<()> {
        self.log.push("close clips".into());
        self.processes.retain(|p| !CLIPS_PROCESSES.contains(&p.name.as_str()));
        Ok(())
    }
    fn close_center(&mut self, pid: u32) -> io::Result<()> {
        self.log.push("close center".into());
        self.processes.retain(|p| p.pid != pid);
        Ok(())
    }
    fn install(&mut self, _: &Release) -> io::Result<()> {
        self.log.push("install".into());
        if self.fail_install {
            return Err(failure("installer failed"));
        }
        self.installed = self.after_install.clone();
        Ok(())
    }
    fn start_center(&mut self) -> bool {
        self.log.push("start center".into());
        self.starts
    }
    fn recover(&mut self) -> bool {
        self.log.push("recover".into());
        true
    }
    fn start_files(&mut self) -> io::Result<()> {
        self.log.push("start files".into());
        Ok(())
    }
    fn start_clips(&mut self) -> io::Result<()> {
        self.log.push("start clips".into());
        Ok(())
    }
    fn start_manager(&mut self) -> io::Result<()> {
        self.log.push("start manager".into());
        Ok(())
    }
    fn backup(&mut self) {
        self.log.push("backup".into());
    }
    fn history(&mut self, version: &Version, record: Record) {
        self.log.push(format!("history {version} {}", record.name()));
    }
    fn wait_a_second(&mut self) {}
    fn cleanup(&mut self) {}
}

#[test]
fn a_new_release_is_downloaded_installed_and_atlas_reopened() {
    let mut host = Fake::new();
    host.processes = vec![
        process(5, "rustyfiles.exe", Some(&format!(r"{APP}\rustyfiles.exe")), 1),
        process(6, "atlas.exe", Some(&format!(r"{APP}\atlas.exe")), 1),
    ];
    run(&mut host, false).unwrap();
    for step in ["download 2.0.6", "close files", "close center", "install", "start center", "start files", "history 2.0.6 installed"] {
        assert!(host.did(step), "{step}: {:?}", host.log);
    }
}

#[test]
fn an_open_task_manager_is_left_to_the_installer_and_opened_again() {
    let mut host = Fake::new();
    host.processes = vec![process(9, "argus-admin.exe", None, 1)];
    run(&mut host, false).unwrap();
    assert!(host.did("download 2.0.6") && host.did("install") && host.did("start manager"), "{:?}", host.log);

    let mut host = Fake::new();
    run(&mut host, false).unwrap();
    assert!(!host.did("start manager"), "it was not open: {:?}", host.log);
}

#[test]
fn the_recorder_is_closed_and_comes_back_and_the_library_does_not() {
    let open = |name: &str| process(7, name, Some(&format!(r"{APP}\{name}")), 1);
    let mut host = Fake::new();
    host.processes = vec![open("atlas-clips-recorder.exe"), open("atlas-clips.exe")];
    run(&mut host, false).unwrap();
    assert!(host.did("close clips") && host.did("install") && host.did("start clips"), "{:?}", host.log);

    let mut host = Fake::new();
    host.processes = vec![open("atlas-clips.exe")];
    run(&mut host, false).unwrap();
    assert!(host.did("close clips") && host.did("install") && !host.did("start clips"), "{:?}", host.log);

    let mut host = Fake::new();
    host.fail_install = true;
    host.processes = vec![open("atlas-clips-recorder.exe")];
    assert!(run(&mut host, false).is_err());
    assert!(host.did("start clips"), "a failed update leaves it recording: {:?}", host.log);
}

#[test]
fn a_session_of_another_user_still_stops_the_update() {
    let mut host = Fake::new();
    host.processes = vec![process(9, "rustyfiles.exe", Some(&format!(r"{APP}\rustyfiles.exe")), 2)];
    run(&mut host, false).unwrap();
    assert!(host.did("notify Atlas 2.0.6 está disponible"));
    assert!(!host.did("ask") && !host.did("download"));
}

#[test]
fn saying_no_downloads_nothing() {
    let mut host = Fake::new();
    host.yes = false;
    run(&mut host, false).unwrap();
    assert!(host.did("ask") && !host.did("download"));
}

#[test]
fn the_scheduled_check_is_quiet_when_current_and_waits_its_turn() {
    let mut host = Fake::new();
    host.stable = Some(release("2.0.5"));
    run(&mut host, true).unwrap();
    assert!(!host.did("notify"), "{:?}", host.log);
    assert!(host.did("backup"), "the scheduled check asks for the backup");
    host.log.clear();
    run(&mut host, true).unwrap();
    assert!(host.log.is_empty(), "checked again inside the cooldown: {:?}", host.log);
}

#[test]
fn a_build_that_does_not_start_is_rolled_back() {
    let mut host = Fake::new();
    host.starts = false;
    run(&mut host, false).unwrap();
    assert!(host.did("recover") && host.did("history 2.0.6 recovered"));
}

#[test]
fn a_failed_install_reopens_what_was_closed() {
    let mut host = Fake::new();
    host.fail_install = true;
    host.processes = vec![
        process(5, "rustyfiles.exe", Some(&format!(r"{APP}\rustyfiles.exe")), 1),
        process(6, "atlas.exe", Some(&format!(r"{APP}\atlas.exe")), 1),
    ];
    assert!(run(&mut host, true).is_err());
    assert!(host.did("history 2.0.6 failed") && host.did("start files") && host.did("start center"));
}

#[test]
fn only_the_test_channel_looks_at_test_releases_and_the_newer_one_wins() {
    let mut host = Fake::new();
    host.test = Some(release("2.0.7"));
    run(&mut host, false).unwrap();
    assert!(host.did("download 2.0.6"), "{:?}", host.log);
    assert!(!host.did("feed test"));

    let mut host = Fake::new();
    host.channel = Channel::Test;
    host.test = Some(release("2.0.7"));
    host.after_install = version("2.0.7");
    run(&mut host, false).unwrap();
    assert!(host.did("download 2.0.7"), "{:?}", host.log);
    assert_eq!(newest(Some(release("2.0.8")), Some(release("2.0.7"))), Some(release("2.0.8")));
}

#[test]
fn a_release_with_an_unexpected_file_name_is_refused() {
    let mut host = Fake::new();
    host.stable = Some(Release { file: "Other.exe".into(), ..release("2.0.6") });
    assert!(run(&mut host, true).is_err());
    assert!(!host.did("download"));
}

#[test]
fn the_processes_that_block_an_update() {
    let application = Path::new(APP);
    let privileged = Path::new(PRIVILEGED);
    let look = |name: &str, path: Option<&str>| is_interactive(&process(1, name, path, 1), application, privileged, 1);
    let elevated = format!(r"{PRIVILEGED}\runtime\dev.atlas.system\S-1-5-21-1-2-3-1001\argus-admin.exe");
    assert!(look("argus-admin.exe", Some(&elevated)));
    assert!(look("argus-admin.exe", None));
    assert!(look("argus-taskmgr-ui.old-2.exe", None));
    assert!(!look("argus-taskmgr-ui.old-2.exe", Some(r"C:\Program Files\Argus Privileged\argus-admin.exe")));
    assert!(look("argus.exe", Some(r"C:\Program Files\Atlas\app-2.0.2\argus.exe")));
    assert!(!look("argus-service.exe", Some(&format!(r"{PRIVILEGED}\argus-service.exe"))));
    assert!(!is_manager_image("argus-admin-run.exe"));
    assert!(is_manager_image("argus-admin-01234567-89ab-cdef-0123-456789abcdef.exe"));
    assert!(!look("atlas-updater.exe", Some(&format!(r"{APP}\atlas-updater.exe"))));
}

#[test]
fn the_cooldown_follows_the_installed_version() {
    let installed = version("2.0.5");
    assert!(check_due(None, &installed, 10_000));
    assert!(!check_due(Some(&("2.0.5".into(), 9_940)), &installed, 10_000));
    assert!(check_due(Some(&("2.0.5".into(), 9_400)), &installed, 10_000));
    assert!(check_due(Some(&("2.0.4".into(), 10_000)), &installed, 10_000));
    assert!(check_due(Some(&("2.0.5".into(), 10_060)), &installed, 10_000));
}
