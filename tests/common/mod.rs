#![allow(dead_code)]
use std::fs;
use std::os::unix::fs::MetadataExt;

pub fn setup_cache_dir() -> assert_fs::TempDir {
    let cache = assert_fs::TempDir::new().unwrap();
    std::env::set_var("HLD_CACHE_PATH", cache.path().join("digests"));
    cache
}

pub trait TestPathChild {
    fn mkdir_all(&self) -> std::io::Result<()>;
}

pub trait TestToString {
    fn to_string(&self) -> String;
}

impl TestPathChild for assert_fs::fixture::ChildPath {
    fn mkdir_all(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(self.path())
    }
}

impl TestToString for assert_fs::fixture::ChildPath {
    fn to_string(&self) -> String {
        self.path().display().to_string()
    }
}

impl TestToString for assert_fs::TempDir {
    fn to_string(&self) -> String {
        self.path().display().to_string()
    }
}

/// returns the inodes of the partition and of the file
#[allow(dead_code)]
pub fn inos(path: &assert_fs::fixture::ChildPath) -> (u64, u64) {
    let metadata = fs::metadata(path.path()).unwrap();
    (metadata.dev(), metadata.ino())
}

/// directories that may be on another device than the test temp dirs
pub const SECONDARY_DEVICE_CANDIDATES: &[&str] = &[
    "/dev/shm",
    "/run/user",
    "/var/tmp",
    "/mnt",
    "/media",
    "/Volumes",
    "/private/var/tmp",
];

/// Returns a directory on another device than `primary` in which the tests can
/// create files, or `None` when the host has no second mount (containers do
/// not necessarily provide one). A test relying on it must record the gate, not
/// silently skip the case.
pub fn secondary_device_dir(primary: &std::path::Path) -> Option<std::path::PathBuf> {
    let primary_dev = fs::metadata(primary).ok()?.dev();
    SECONDARY_DEVICE_CANDIDATES.iter().find_map(|candidate| {
        let candidate = std::path::Path::new(candidate);
        let metadata = match fs::metadata(candidate) {
            Ok(metadata) => metadata,
            Err(_) => return None,
        };
        if !metadata.is_dir() || metadata.dev() == primary_dev {
            return None;
        }
        // the tests must be able to create files there
        let probe = candidate.join(format!("hld-probe-{}", std::process::id()));
        if fs::create_dir(&probe).is_err() {
            return None;
        }
        let _ = fs::remove_dir(&probe);
        Some(candidate.to_path_buf())
    })
}

/// Records that a test case was gated (probed, but not exercisable on this
/// host), on stderr and next to the test binary, so a gated run leaves a trace.
pub fn record_test_gate(case: &str, reason: &str) {
    eprintln!("{case}: GATED - {reason}");
    write_gate_file(case, &format!("{case}: GATED - {reason}\n"));
}

/// Removes the record of a previously gated case that this run could exercise.
pub fn clear_test_gate(case: &str) {
    write_gate_file(case, "");
}

fn write_gate_file(case: &str, content: &str) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else { return };
    let file = dir.join(format!("hld-gate-{case}.txt"));
    if content.is_empty() {
        let _ = fs::remove_file(file);
    } else {
        let _ = fs::write(file, content);
    }
}

#[macro_export]
macro_rules! cargo_bin {
    ( $name:expr ) => {
        env!(concat!("CARGO_BIN_EXE_", $name))
    };
}

#[cfg(not(feature = "kcov"))]
#[macro_export]
macro_rules! hld {
    ( $( $v:expr ),* ) => (
        {
            let temp_vec: Vec<String> = vec![$($v.to_string(),)*];
            let runner_env = format!("CARGO_TARGET_{}_RUNNER", escargot::CURRENT_TARGET.replace("-", "_").to_uppercase());
            if let Ok(runner) = std::env::var(runner_env) {
                let runner_vec: Vec<_> = runner.split(" ").collect();
                Command::new(runner_vec[0]).args(&runner_vec[1..]).arg(cargo_bin!("hld")).args(&temp_vec).assert()
            } else {
                Command::new(cargo_bin!("hld")).args(&temp_vec).assert()
            }
        }
    );
}

#[cfg(feature = "kcov")]
#[macro_export]
macro_rules! hld {
    ( $( $v:expr ),* ) => (
        {
            let bin_path = escargot::CargoBuild::new()
                .current_release()
                .current_target()
                .run()
                .unwrap()
                .path()
                .to_path_buf();
            let coverage_dir = bin_path.parent().unwrap().join("coverage");
            std::fs::create_dir_all(&coverage_dir).unwrap();
            let temp_vec: Vec<String> = vec![
                "--include-pattern=/src".to_string(),
                "--exclude-pattern=/.cargo".to_string(),
                coverage_dir.display().to_string(),
                bin_path.display().to_string(),
                $($v.to_string(),)*
            ];
            Command::new("kcov").args(&temp_vec).assert()
        }
    );
}
