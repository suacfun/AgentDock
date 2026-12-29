use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use process_wrap::std::{ChildWrapper, CommandWrap, KillOnDrop};

use crate::env::AdapterEnvironment;

/// Resolve an explicit executable or find a command on PATH without invoking a
/// shell. Windows extensions come from PATHEXT.
pub fn resolve_executable(name: &str, env: &AdapterEnvironment, explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
        if path.components().count() == 1 {
            return find_on_path(&path.to_string_lossy(), env);
        }
        return None;
    }
    find_on_path(name, env)
}

pub fn find_on_path(name: &str, env: &AdapterEnvironment) -> Option<PathBuf> {
    if name.trim().is_empty() || name.contains('/') || name.contains('\\') {
        return None;
    }
    let path_var = env.search_path();
    let candidates = executable_names(name, env);
    for directory in std::env::split_paths(&path_var) {
        if directory.as_os_str().is_empty() {
            continue;
        }
        for candidate in &candidates {
            let full = directory.join(candidate);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

fn executable_names(name: &str, env: &AdapterEnvironment) -> Vec<String> {
    let has_extension = Path::new(name).extension().is_some();
    if cfg!(windows) && !has_extension {
        env.path_extensions()
            .into_iter()
            .map(|ext| format!("{name}{ext}"))
            .collect()
    } else {
        vec![name.to_string()]
    }
}

/// Both version probes and user-requested tasks own a process tree. Keep the
/// guard outermost so dropping it on timeout or any error also reaps the CLI.
pub fn spawn_cli(command: Command) -> std::io::Result<Box<dyn ChildWrapper>> {
    let mut wrapped = CommandWrap::from(command);
    #[cfg(windows)]
    wrapped
        .wrap(process_wrap::std::CreationFlags(0x0800_0000))
        .wrap(process_wrap::std::JobObject);
    #[cfg(unix)]
    wrapped.wrap(process_wrap::std::ProcessGroup::leader());
    wrapped.wrap(KillOnDrop).spawn()
}

fn version_reader(stream: impl Read + Send + 'static) -> Option<thread::JoinHandle<String>> {
    thread::Builder::new()
        .spawn(move || {
            let mut bytes = Vec::new();
            if stream.take(8192).read_to_end(&mut bytes).is_err() {
                return String::new();
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
        .ok()
}

/// Run a CLI's non-mutating version command with a hard timeout. The executable
/// comes only from a resolved path; no shell or untrusted version probe is used.
pub fn probe_version(
    executable: &Path,
    args: &[&str],
    env: &AdapterEnvironment,
    timeout_secs: u64,
) -> Option<String> {
    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in [
        "HOME",
        "USERPROFILE",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        "PATH",
        "PATHEXT",
    ] {
        if let Some(value) = env.var(key) {
            command.env(key, value);
        }
    }
    let mut child = spawn_cli(command).ok()?;
    // Drain both pipes while waiting. A child that leaves the pipe open must
    // not block a version check beyond its deadline.
    let stdout = version_reader(child.stdout().take()?)?;
    let stderr = version_reader(child.stderr().take()?)?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().ok()?
            && stdout.is_finished()
            && stderr.is_finished()
        {
            break status;
        }
        if started.elapsed() >= Duration::from_secs(timeout_secs) {
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let stdout = stdout.join().ok()?;
    let stderr = stderr.join().ok()?;
    let text = if stdout.trim().is_empty() { stderr } else { stdout };
    let first_line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    if first_line.is_empty() {
        return None;
    }
    let mut version = agentdock_core::redaction::display_text(first_line)
        .chars()
        .take(120)
        .collect::<String>();
    if !status.success() {
        version = format!("{version} (exit {})", status.code().unwrap_or(-1));
    }
    Some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_executable_on_injected_path() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).expect("mkdir");
        let name = if cfg!(windows) { "fakecli.exe" } else { "fakecli" };
        let executable = bin.join(name);
        std::fs::write(&executable, b"").expect("write");
        let env = AdapterEnvironment::with_home(tmp.path()).with_path(&bin);
        let lookup = "fakecli";
        assert_eq!(find_on_path(lookup, &env), Some(executable));
    }

    #[test]
    fn missing_executable_is_none() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let env = AdapterEnvironment::with_home(tmp.path()).with_path(tmp.path());
        assert!(find_on_path("definitely-not-a-real-cli-xyz", &env).is_none());
    }
}
