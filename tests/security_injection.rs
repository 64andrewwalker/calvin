//! Security verification tests for argument injection in remote destinations.
//!
//! High-risk: an attacker might provide a host starting with a dash,
//! e.g., `-oProxyCommand=touch /tmp/vulnerable`, which could lead to RCE.
//!
//! This test uses a fake `ssh` and `scp` binary injected via PATH to capture
//! and verify the arguments passed to them.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use calvin::domain::ports::SyncDestination;
use calvin::infrastructure::RemoteDestination;
use tempfile::tempdir;

#[test]
fn ssh_destination_prevents_argument_injection() {
    let temp = tempdir().unwrap();
    let bin_dir = temp.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();

    let log_path = temp.path().join("ssh.log");

    // Fake `ssh`:
    // - logs args to ssh.log
    let ssh_path = bin_dir.join("ssh");
    fs::write(
        &ssh_path,
        format!(
            r#"#!/bin/sh
echo "$@" >> "{log}"
exit 0
"#,
            log = log_path.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&ssh_path, fs::Permissions::from_mode(0o755)).unwrap();

    let original_path = std::env::var("PATH").unwrap_or_default();
    // SAFETY: single-threaded within this integration test binary.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin_dir.display(), original_path));
    }

    // Malicious host
    let malicious_host = "-oProxyCommand=touch /tmp/vulnerable";
    let dest = RemoteDestination::new(
        &format!("{}:/remote/path", malicious_host),
        PathBuf::from("."),
    );

    // Trigger an SSH operation
    let _ = dest.exists(Path::new("test.md"));

    let log = fs::read_to_string(&log_path).unwrap_or_default();

    // Verify that `--` was passed before the malicious host
    assert!(
        log.contains(&format!("-- {}", malicious_host)),
        "expected log to contain '-- {malicious_host}'; log:\n{log}"
    );

    // Clean up PATH
    unsafe {
        std::env::set_var("PATH", original_path);
    }
}

#[test]
fn scp_transfer_prevents_argument_injection() {
    let temp = tempdir().unwrap();
    let bin_dir = temp.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();

    let log_path = temp.path().join("scp.log");

    // Fake `scp`:
    // - logs args to scp.log
    let scp_path = bin_dir.join("scp");
    fs::write(
        &scp_path,
        format!(
            r#"#!/bin/sh
echo "$@" >> "{log}"
exit 0
"#,
            log = log_path.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&scp_path, fs::Permissions::from_mode(0o755)).unwrap();

    // We also need a fake `ssh` because ScpTransfer calls ssh to create dirs
    let ssh_path = bin_dir.join("ssh");
    fs::write(
        &ssh_path,
        r#"#!/bin/sh
exit 0
"#,
    )
    .unwrap();
    fs::set_permissions(&ssh_path, fs::Permissions::from_mode(0o755)).unwrap();

    let original_path = std::env::var("PATH").unwrap_or_default();
    // SAFETY: single-threaded within this integration test binary.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin_dir.display(), original_path));
    }

    // Malicious host
    let malicious_host = "-oProxyCommand=touch /tmp/vulnerable";
    let dest = RemoteDestination::new(
        &format!("{}:/remote/path", malicious_host),
        PathBuf::from("."),
    );

    // Create some fake output files
    use calvin::domain::entities::OutputFile;
    let outputs = vec![OutputFile::new(
        PathBuf::from("test.md"),
        "content".to_string(),
    )];

    use calvin::domain::ports::SyncOptions;
    let options = SyncOptions {
        dry_run: false,
        verbose: false,
        json: false,
    };

    // Force scp strategy by making rsync unavailable
    // (We don't have rsync in bin_dir, so it should fallback to scp)
    let _ = dest.sync_batch(&outputs, &options);

    let log = fs::read_to_string(&log_path).unwrap_or_default();

    // Verify that `--` was passed to scp
    assert!(
        log.contains("--"),
        "expected log to contain '--'; log:\n{log}"
    );
    assert!(
        log.contains(&format!("{}:/remote/path", malicious_host)),
        "expected log to contain the malicious host:dest; log:\n{log}"
    );

    // Clean up PATH
    unsafe {
        std::env::set_var("PATH", original_path);
    }
}
