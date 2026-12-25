//! the scheduled update check of Atlas (no console window)
//!
//! `dispatch` (run by the scheduled task from the Atlas root) starts the updater of the installed version
//! `check [--automatic]` looks and asks and installs (`check-only` just looks and prints)
//! `channel [test|stable]` shows or changes which releases this user receives

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod http;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn run(arguments: &[String]) -> std::io::Result<()> {
    use atlas_update::check::{self, Channel, Host};
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    let executable = std::env::current_exe()?;
    let own = executable.parent().ok_or_else(|| std::io::Error::other("missing folder"))?.to_path_buf();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["channel"] => println!("{}", system::channel().name()),
        ["channel", name @ ("test" | "stable")] => {
            system::standard_user()?;
            system::set_channel(Channel::parse(name))?;
            println!("{}", system::channel().name());
        }
        // solo mira y escribe el resultado (no pregunta ni descarga el instalador ni instala)
        ["check-only"] => {
            system::standard_user()?;
            let installed = system::installed()?;
            let mut host = system::System::new(own);
            let channel = host.channel();
            match check::find_release(&mut host)? {
                Some(release) if release.version > installed.version => {
                    println!("channel={} installed={} available={}", channel.name(), installed.version, release.version);
                }
                Some(release) => println!("channel={} installed={} published={} up-to-date", channel.name(), installed.version, release.version),
                None => println!("channel={} installed={} nothing published", channel.name(), installed.version),
            }
        }
        ["dispatch"] => {
            system::standard_user()?;
            if !own.as_os_str().eq_ignore_ascii_case(system::program_files()?.join("Atlas").as_os_str()) {
                return Err(std::io::Error::other("the dispatcher only runs from the Atlas folder"));
            }
            let installed = system::installed()?;
            let updater = installed.directory.join("atlas-updater.exe");
            if system::plain_file(&updater) {
                Command::new(updater).args(["check", "--automatic"]).spawn()?;
                return Ok(());
            }
            // una version anterior (tras volver atras) solo trae el script
            let script = installed.directory.join("atlas-check-updates.ps1");
            if !system::plain_file(&script) {
                return Err(std::io::Error::other("missing update check"));
            }
            Command::new(system::powershell()?)
                .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File"])
                .arg(script)
                .args(["-Automatic", "-SingleCheck"])
                .creation_flags(system::CREATE_NO_WINDOW)
                .spawn()?;
        }
        ["check"] | ["check", "--automatic"] => {
            let automatic = words.len() == 2;
            let sid = system::standard_user()?;
            let Some(_running) = system::single_instance(&sid) else {
                if !automatic {
                    ui::notify("Atlas ya está comprobando actualizaciones.");
                }
                return Ok(());
            };
            check::run(&mut system::System::new(own), automatic)?;
        }
        _ => return Err(std::io::Error::other("usage: atlas-updater dispatch | check [--automatic] | check-only | channel [test|stable]")),
    }
    Ok(())
}

#[cfg(windows)]
fn main() {
    if let Err(error) = run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {}
