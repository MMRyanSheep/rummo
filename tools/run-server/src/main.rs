use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitStatus};

fn main() {
    match run() {
        Ok(status) => process::exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("{error}");
            process::exit(1);
        }
    }
}

fn run() -> Result<ExitStatus, String> {
    let project_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let project_dir = project_dir.canonicalize().unwrap_or(project_dir);
    let server = resolve_server_executable(&project_dir)?;
    ensure_executable(&server)?;
    let server_dir = server.parent().expect("a canonical file path has a parent");

    let target_dir = project_dir.join("target");
    let mut build = Command::new(env!("CARGO"));
    build.current_dir(&project_dir).arg("build-plugin");
    build.arg("--target-dir").arg(&target_dir);
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        build.arg("--release");
        "release"
    };
    let status = build
        .status()
        .map_err(|error| format!("Cannot run Cargo: {error}"))?;
    if !status.success() {
        return Ok(status);
    }

    let plugin = target_dir
        .join("wasm32-wasip3")
        .join(profile)
        .join("rummo.wasm");
    let plugins_dir = server_dir.join("plugins");
    fs::create_dir_all(&plugins_dir)
        .map_err(|error| format!("Cannot create {}: {error}", plugins_dir.display()))?;
    let destination = plugins_dir.join("rummo.wasm");
    fs::copy(&plugin, &destination).map_err(|error| {
        format!(
            "Cannot copy {} to {}: {error}",
            plugin.display(),
            destination.display()
        )
    })?;

    let status = Command::new(&server)
        .current_dir(server_dir)
        .args(env::args_os().skip(1))
        .status()
        .map_err(|error| format_start_error(&server, &error))?;
    check_exit_status(&server, status)?;
    Ok(status)
}

#[cfg(unix)]
fn ensure_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let mut permissions = fs::metadata(path)
        .map_err(|error| format!("Cannot inspect {}: {error}", path.display()))?
        .permissions();
    let mode = permissions.mode();
    if mode & 0o111 != 0 {
        return Ok(());
    }

    let exec_bits = (mode & 0o444) >> 2;
    let new_mode = mode | if exec_bits != 0 { exec_bits } else { 0o100 };
    permissions.set_mode(new_mode);
    fs::set_permissions(path, permissions).map_err(|error| {
        format!(
            "{} is not executable and could not be marked executable ({error}). Run `chmod +x {}` and try again.",
            path.display(),
            shell_quote(path)
        )
    })
}

#[cfg(not(unix))]
fn ensure_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn format_start_error(server: &Path, error: &io::Error) -> String {
    let mut message = format!("Cannot start {}: {error}", server.display());
    #[cfg(target_os = "macos")]
    if has_macos_quarantine(server) {
        message.push('\n');
        message.push_str(&macos_quarantine_hint(server));
        return message;
    }
    #[cfg(unix)]
    if error.kind() == io::ErrorKind::PermissionDenied {
        message.push_str(&format!(
            "\nHint: ensure the binary is executable with `chmod +x {}`.",
            shell_quote(server)
        ));
    }
    message
}

#[cfg(target_os = "macos")]
fn check_exit_status(server: &Path, status: ExitStatus) -> Result<(), String> {
    use std::os::unix::process::ExitStatusExt;

    if status.signal() == Some(9) && has_macos_quarantine(server) {
        return Err(format!(
            "{} was killed by macOS (SIGKILL), likely because it is quarantined by Gatekeeper.\n{}",
            server.display(),
            macos_quarantine_hint(server)
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn check_exit_status(_server: &Path, _status: ExitStatus) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn has_macos_quarantine(path: &Path) -> bool {
    Command::new("xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(path)
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(target_os = "macos")]
fn macos_quarantine_hint(path: &Path) -> String {
    format!(
        "Hint: macOS has the `com.apple.quarantine` attribute set on this downloaded binary. Allow it in System Settings -> Privacy & Security, or run:\n  xattr -d com.apple.quarantine {}",
        shell_quote(path)
    )
}

#[cfg(any(unix, test))]
fn shell_quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    if !text.is_empty()
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'-' | b'_' | b':' | b'+')
        })
    {
        return text.into_owned();
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn resolve_server_executable(project_dir: &Path) -> Result<PathBuf, String> {
    if let Some(configured) = env::var_os("PUMPKIN_EXE").filter(|value| !value.is_empty()) {
        return canonicalize_executable(&PathBuf::from(configured));
    }

    let server_dir = project_dir.join("server");
    let path = find_server_in_dir(&server_dir, env::consts::OS, env::consts::ARCH)?;
    canonicalize_executable(&path)
}

fn canonicalize_executable(path: &Path) -> Result<PathBuf, String> {
    let server = path.canonicalize().map_err(|error| {
        format!(
            "Cannot find Pumpkin at {} ({error}). Set PUMPKIN_EXE to its executable path.",
            path.display()
        )
    })?;
    if !server.is_file() {
        return Err(format!(
            "Pumpkin executable is not a file: {}",
            server.display()
        ));
    }
    Ok(server)
}

fn find_server_in_dir(server_dir: &Path, os: &str, arch: &str) -> Result<PathBuf, String> {
    let candidates = candidate_names(os, arch);
    for name in candidates {
        let candidate = server_dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    Err(format!(
        "Cannot find a Pumpkin executable for {os}/{arch} in {} (tried: {}). Place one there or set PUMPKIN_EXE to its executable path.",
        server_dir.display(),
        candidates.join(", ")
    ))
}

fn candidate_names(os: &str, arch: &str) -> &'static [&'static str] {
    match (os, arch) {
        ("macos", "aarch64") => &[
            "pumpkin-ARM64-macOS",
            "pumpkin-macos",
            "pumpkin-mac",
            "pumpkin",
        ],
        ("macos", "x86_64") => &[
            "pumpkin-X64-macOS",
            "pumpkin-macos",
            "pumpkin-mac",
            "pumpkin",
        ],
        ("macos", _) => &["pumpkin-macos", "pumpkin-mac", "pumpkin"],
        ("windows", "x86_64") => &[
            "pumpkin-X64-Windows.exe",
            "pumpkin-X64-v3-Windows.exe",
            "pumpkin-windows.exe",
            "pumpkin-win.exe",
            "pumpkin.exe",
        ],
        ("windows", "aarch64") => &[
            "pumpkin-ARM64-Windows.exe",
            "pumpkin-windows.exe",
            "pumpkin-win.exe",
            "pumpkin.exe",
        ],
        ("windows", _) => &["pumpkin-windows.exe", "pumpkin-win.exe", "pumpkin.exe"],
        ("linux", "x86_64") => &[
            "pumpkin-X64-Linux",
            "pumpkin-X64-v3-Linux",
            "pumpkin-linux",
            "pumpkin",
        ],
        ("linux", "aarch64") => &["pumpkin-ARM64-Linux", "pumpkin-linux", "pumpkin"],
        ("linux", _) => &["pumpkin-linux", "pumpkin"],
        _ => &["pumpkin"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path =
                env::temp_dir().join(format!("rummo-run-server-test-{}-{id}", process::id()));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self(path)
        }

        fn touch(&self, name: &str) {
            fs::write(self.0.join(name), b"").expect("write dummy executable");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn prefers_platform_and_arch_specific_binaries() {
        let dir = TempDir::new();
        dir.touch("pumpkin");
        dir.touch("pumpkin.exe");
        dir.touch("pumpkin-macos");
        dir.touch("pumpkin-ARM64-macOS");
        dir.touch("pumpkin-windows.exe");
        dir.touch("pumpkin-X64-Windows.exe");

        assert_eq!(
            find_server_in_dir(&dir.0, "macos", "aarch64").unwrap(),
            dir.0.join("pumpkin-ARM64-macOS")
        );
        assert_eq!(
            find_server_in_dir(&dir.0, "macos", "x86_64").unwrap(),
            dir.0.join("pumpkin-macos")
        );
        assert_eq!(
            find_server_in_dir(&dir.0, "windows", "x86_64").unwrap(),
            dir.0.join("pumpkin-X64-Windows.exe")
        );
        assert_eq!(
            find_server_in_dir(&dir.0, "windows", "aarch64").unwrap(),
            dir.0.join("pumpkin-windows.exe")
        );
    }

    #[test]
    fn falls_back_to_generic_name_and_skips_directories() {
        let dir = TempDir::new();
        fs::create_dir_all(dir.0.join("pumpkin-ARM64-macOS")).unwrap();
        dir.touch("pumpkin");
        dir.touch("pumpkin.exe");

        assert_eq!(
            find_server_in_dir(&dir.0, "macos", "aarch64").unwrap(),
            dir.0.join("pumpkin")
        );
        assert_eq!(
            find_server_in_dir(&dir.0, "windows", "x86_64").unwrap(),
            dir.0.join("pumpkin.exe")
        );
    }

    #[test]
    fn reports_checked_candidates_when_missing() {
        let dir = TempDir::new();
        let error = find_server_in_dir(&dir.0, "macos", "aarch64").unwrap_err();
        assert!(error.contains("macos/aarch64"));
        assert!(error.contains("pumpkin-ARM64-macOS"));
        assert!(error.contains("pumpkin-macos"));
        assert!(error.contains("PUMPKIN_EXE"));
    }

    #[cfg(unix)]
    #[test]
    fn ensure_executable_adds_execute_bits_matching_read_bits() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new();

        let world_readable = dir.0.join("pumpkin-world");
        fs::write(&world_readable, b"").unwrap();
        fs::set_permissions(&world_readable, fs::Permissions::from_mode(0o644)).unwrap();
        ensure_executable(&world_readable).unwrap();
        assert_eq!(
            fs::metadata(&world_readable).unwrap().permissions().mode() & 0o777,
            0o755
        );

        let owner_only = dir.0.join("pumpkin-owner");
        fs::write(&owner_only, b"").unwrap();
        fs::set_permissions(&owner_only, fs::Permissions::from_mode(0o600)).unwrap();
        ensure_executable(&owner_only).unwrap();
        assert_eq!(
            fs::metadata(&owner_only).unwrap().permissions().mode() & 0o777,
            0o700
        );

        let already_executable = dir.0.join("pumpkin-exec");
        fs::write(&already_executable, b"").unwrap();
        fs::set_permissions(&already_executable, fs::Permissions::from_mode(0o750)).unwrap();
        ensure_executable(&already_executable).unwrap();
        assert_eq!(
            fs::metadata(&already_executable)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o750
        );
    }

    #[test]
    fn shell_quote_handles_plain_and_special_paths() {
        assert_eq!(
            shell_quote(Path::new("/Users/admin/server/pumpkin-ARM64-macOS")),
            "/Users/admin/server/pumpkin-ARM64-macOS"
        );
        assert_eq!(
            shell_quote(Path::new("/Users/my user/it's/pumpkin")),
            "'/Users/my user/it'\\''s/pumpkin'"
        );
    }
}
