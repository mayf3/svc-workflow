//! Single-use test host for the isolated binary only. No externally supplied
//! paths, ports, usernames, connection strings, images or runtime settings.
use super::*;
use std::{fs, io::Write, os::unix::fs::PermissionsExt};

const SCRIPT: &[u8] = include_bytes!("../../tests/fixtures/wti-pg16/pg16.py");

fn invoke(directory: &Path, action: &str) -> Result<()> {
    let path = directory.join("pg16.py");
    ensure!(fs::symlink_metadata(&path)?.is_file() && fs::read(&path)? == SCRIPT);
    let result = Command::new("/usr/bin/python3")
        .env_clear()
        .env("LC_ALL", "C")
        .current_dir(directory)
        .args(["-I", "-B"])
        .arg(path)
        .arg(action)
        .arg(directory)
        .args(["5432", "wti_setup"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    ensure!(
        result.status.success()
            && if action == "stop" {
                result.stdout.is_empty()
            } else {
                result.stdout == b"1\n"
            }
    );
    Ok(())
}

pub(super) fn start(directory: &Path) -> Result<()> {
    fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
    let mut script = fs::File::create_new(directory.join("pg16.py"))?;
    script.write_all(SCRIPT)?;
    script.sync_all()?;
    drop(script);
    invoke(directory, "start")?;
    verify(directory)
}

pub(super) fn verify(directory: &Path) -> Result<()> {
    invoke(directory, "verify")
}

pub(super) fn stop(directory: &Path) -> Result<()> {
    invoke(directory, "stop")?;
    ensure!(
        !directory.join(".wti-pg-lab").try_exists()?
            && !directory.join(".s.PGSQL.5432").try_exists()?
    );
    Ok(())
}
