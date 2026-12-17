use std::fs::OpenOptions;
use std::io::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

/// One line in the app's own log, `~/Library/Logs/dove/shell.log`. A log that cannot be written goes
/// to stderr; the app goes on.
pub fn log(line: &str) {
    let written = std::env::home_dir()
        .ok_or_else(|| std::io::Error::other("no home folder"))
        .and_then(|home| {
            let folder = home.join("Library/Logs/dove");
            std::fs::create_dir_all(&folder)?;
            let at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            writeln!(
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(folder.join("shell.log"))?,
                "{at} {line}"
            )
        });
    if let Err(e) = written {
        eprintln!("shell.log: {e}: {line}");
    }
}
