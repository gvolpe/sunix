use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "sunix-backend-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        for dir in [
            "bin",
            "config/sunix",
            "home",
            "nixos",
            "baseline",
            "state/nix/profiles",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for (name, script) in [
            ("nix", include_str!("fixtures/nix.sh")),
            ("dix", include_str!("fixtures/dix.sh")),
        ] {
            let path = root.join("bin").join(name);
            let shell = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .map(|dir| dir.join("sh"))
                .find(|path| path.is_file())
                .unwrap_or_else(|| PathBuf::from("/bin/sh"));
            fs::write(
                &path,
                script.replacen("#!/bin/sh", &format!("#!{}", shell.display()), 1),
            )
            .unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink(
            root.join("baseline"),
            root.join("state/nix/profiles/home-manager"),
        )
        .unwrap();
        fs::write(root.join("config/sunix/sunix.toml"), format!("flake_dir={}\nhome_flake_dir='${{HOME}}/home'\nnixos_flake_dir=~/nixos\nhome_flake=alice\nnixos_flake=host\ndix_binary={}/bin/dix\nnixpkgs_input=custom\nnixpkgs_url=path:/fixture/nixpkgs\nenable_build_plans=true\n", root.display(), root.display())).unwrap();
        Self { root }
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sunix"));
        command
            .arg("backend")
            .args(args)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.root.join("bin").display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env("SUNIX_TEST_ARGS", self.root.join("args"))
            .env("SUNIX_TEST_PIDS", self.root.join("pids"))
            .env("SUNIX_TEST_DIFF", include_str!("fixtures/report.json"))
            .env("SUNIX_TEST_PLAN", include_str!("fixtures/plan.txt"))
            .env_remove("SUNIX_TEST_MODE");
        command
    }
    fn output(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn records(output: &Output) -> Vec<Value> {
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).unwrap();
            assert_eq!(value["schema_version"], 1);
            value
        })
        .collect()
}
fn terminal(output: &Output) -> Value {
    let records = records(output);
    assert_eq!(
        records
            .iter()
            .filter(|v| v["type"] == "result" || v["type"] == "error")
            .count(),
        1
    );
    records.last().unwrap().clone()
}
fn wait(child: &mut Child) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("backend did not terminate");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn headless_demo_and_info_are_single_json_envelopes() {
    let f = Fixture::new();
    let demo = f
        .command(&["demo", "--format", "json"])
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .output()
        .unwrap();
    assert!(demo.status.success());
    assert_eq!(records(&demo).len(), 1);
    assert_eq!(terminal(&demo)["data"]["kind"], "report");
    assert!(terminal(&demo)["data"]["identity"].is_null());
    let output = f.output(&["info"]);
    assert!(output.status.success());
    assert_eq!(records(&output).len(), 1);
    let info = terminal(&output)["data"].clone();
    assert_eq!(info["backend_api_version"], 1);
    assert_eq!(info["nixpkgs_override"], "flake");
    assert_eq!(info["preferences"]["enable_build_plans"], true);
    assert_eq!(
        info["targets"][0]["flake_directory"],
        f.root.join("home").to_str().unwrap()
    );
    assert_eq!(
        info["targets"][1]["attribute"],
        ".#nixosConfigurations.host.config.system.build.toplevel"
    );
}

#[test]
fn rejects_invalid_and_incompatible_arguments_with_framed_errors() {
    let f = Fixture::new();
    for args in [
        vec![],
        vec!["oops"],
        vec!["report"],
        vec!["report", "--target", "other"],
        vec!["demo", "--target", "home"],
        vec!["info", "--demo"],
        vec!["demo", "--format", "xml"],
        vec!["report", "--target", "home", "--format"],
        vec!["demo", "--format", "json", "--format", "json"],
    ] {
        let output = f.output(&args);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(terminal(&output)["error"]["code"], "invalid_arguments");
        assert_eq!(records(&output).len(), 1);
    }
}

#[test]
fn reports_preserve_unknowns_nulls_versions_and_numeric_bytes() {
    let f = Fixture::new();
    let output = f.output(&["report", "--target", "home", "--format", "ndjson"]);
    assert!(output.status.success(), "{:?}", records(&output));
    let events = records(&output);
    assert_eq!(events[0]["type"], "started");
    assert_eq!(events[0]["target"], "home");
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "progress" && e["phase"] == "build")
    );
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "progress" && e["phase"] == "diff")
    );
    let report = terminal(&output)["data"].clone();
    assert_eq!(
        report["baseline_path"],
        f.root.join("baseline").to_str().unwrap()
    );
    assert_eq!(report["output_paths"], json!(["/nix/store/fixture-new"]));
    assert_eq!(report["package_change_count"], 2);
    assert!(report["size_old_bytes"].is_null());
    assert_eq!(report["size_new_bytes"], 2048);
    let upgraded = &report["groups"][0]["packages"][0];
    assert_eq!(upgraded["size_delta_bytes"], 42);
    assert_eq!(upgraded["versions"][0]["old"]["name"], "1.0");
    assert_eq!(upgraded["versions"][0]["new"]["name"], "2.0");
    assert_eq!(report["groups"][1]["status"], "other");
    assert_eq!(report["groups"][1]["upstream_status"], "FutureStatus");
    let unknown = &report["groups"][1]["packages"][0];
    assert!(unknown["size_delta_bytes"].is_null());
    assert!(unknown["versions"][0]["version"]["name"].is_null());
    let arguments = fs::read_to_string(f.root.join("args")).unwrap();
    assert!(arguments.starts_with(f.root.join("home").to_str().unwrap()));
    assert!(arguments.contains("--override-input\ncustom\npath:/fixture/nixpkgs\n"));
    assert!(arguments.contains("--no-link"));
    assert!(arguments.contains("--no-write-lock-file"));
    assert!(arguments.contains(".#homeConfigurations.alice.activationPackage"));
    let json_output = f
        .command(&["report", "--target", "home"])
        .env("SUNIX_TEST_DIFF", "{\"diffs\":[]}")
        .output()
        .unwrap();
    assert!(json_output.status.success());
    assert_eq!(records(&json_output).len(), 1);
    assert_eq!(terminal(&json_output)["data"]["groups"], json!([]));
    assert!(terminal(&json_output)["data"]["paths"].is_null());
    assert!(!json_output.stderr.is_empty());
}

#[test]
fn tack_home_report_and_both_plans_use_expression_overrides() {
    use std::io::Write;
    let f = Fixture::new();
    let mut config = fs::OpenOptions::new()
        .append(true)
        .open(f.root.join("config/sunix/sunix.toml"))
        .unwrap();
    writeln!(
        config,
        "nixpkgs_override=tack\nnixpkgs_input=nix-config/nixpkgs"
    )
    .unwrap();
    // A NixOS report needs /run/current-system, which is absent in build sandboxes.
    for (operation, target) in [("report", "home"), ("plan", "home"), ("plan", "nixos")] {
        let output = f.output(&[operation, "--target", target]);
        assert!(output.status.success(), "{:?}", records(&output));
        let arguments = fs::read_to_string(f.root.join("args")).unwrap();
        assert!(arguments.contains("--impure\n--expr\n"));
        assert!(!arguments.contains("--override-input\n"));
        assert!(arguments.contains("inputPath = [ \"nix-config\" \"nixpkgs\" ]"));
        assert!(arguments.contains("replacement = builtins.getFlake \"path:/fixture/nixpkgs\""));
        assert!(arguments.contains(if target == "home" {
            "[ \"homeConfigurations\" \"alice\" \"activationPackage\" ]"
        } else {
            "[ \"nixosConfigurations\" \"host\" \"config\" \"system\" \"build\" \"toplevel\" ]"
        }));
    }
    assert_eq!(
        terminal(&f.output(&["info"]))["data"]["nixpkgs_override"],
        "tack"
    );
}

#[test]
fn unmatched_flake_overrides_fail_reports_and_plans() {
    let f = Fixture::new();
    for operation in ["report", "plan"] {
        let output = f
            .command(&[operation, "--target", "home"])
            .env("SUNIX_TEST_MODE", "unmatched")
            .output()
            .unwrap();
        assert!(!output.status.success());
        let result = terminal(&output);
        assert_eq!(result["type"], "error");
        assert!(
            result["error"]["message"]
                .as_str()
                .unwrap()
                .contains("nixpkgs_override=tack")
        );
    }
}

#[test]
fn plan_uses_target_override_and_does_not_invent_byte_sizes() {
    let f = Fixture::new();
    let output = f.output(&["plan", "--target", "nixos", "--format", "ndjson"]);
    assert!(output.status.success());
    let plan = terminal(&output)["data"].clone();
    assert_eq!(plan["kind"], "plan");
    assert_eq!(plan["builds"].as_array().unwrap().len(), 2);
    assert_eq!(plan["downloads"].as_array().unwrap().len(), 1);
    assert_eq!(plan["unknown"], json!(["/nix/store/ddd-unknown"]));
    assert!(plan["download_bytes"].is_null());
    assert!(plan["unpacked_bytes"].is_null());
    let arguments = fs::read_to_string(f.root.join("args")).unwrap();
    assert!(arguments.starts_with(f.root.join("nixos").to_str().unwrap()));
    assert!(arguments.contains("--dry-run"));
    assert!(arguments.contains(".#nixosConfigurations.host.config.system.build.toplevel"));
}

#[test]
fn failures_have_stable_codes_and_one_terminal_event() {
    let f = Fixture::new();
    for (mode, code) in [
        ("fail", "build_failed"),
        ("diff_fail", "diff_failed"),
        ("malformed", "malformed_output"),
    ] {
        let output = f
            .command(&["report", "--target", "home", "--format", "ndjson"])
            .env("SUNIX_TEST_MODE", mode)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(terminal(&output)["error"]["code"], code);
    }
    let output = f
        .command(&["report", "--target", "home"])
        .env("SUNIX_TEST_DIFF", "garbage")
        .output()
        .unwrap();
    assert_eq!(terminal(&output)["error"]["code"], "malformed_output");
    let output = f
        .command(&["plan", "--target", "home"])
        .env("PATH", "")
        .output()
        .unwrap();
    assert_eq!(terminal(&output)["error"]["code"], "missing_dependency");
    let output = f
        .command(&["info"])
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .output()
        .unwrap();
    assert_eq!(terminal(&output)["error"]["code"], "invalid_configuration");
    let output = f
        .command(&["info"])
        .env("HOME", std::ffi::OsStr::from_bytes(b"/tmp/non-utf8-\xff"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(records(&output).len(), 1);
    assert_eq!(terminal(&output)["error"]["code"], "invalid_configuration");
    fs::remove_file(f.root.join("state/nix/profiles/home-manager")).unwrap();
    let output = f
        .command(&["report", "--target", "home"])
        .env("USER", "sunix-nonexistent-fixture")
        .env_remove("LOGNAME")
        .output()
        .unwrap();
    assert_eq!(terminal(&output)["error"]["code"], "missing_baseline");
}

#[test]
fn cancellation_and_closed_stdout_stop_and_reap_the_process_group() {
    for (signal, format, broken_pipe, status) in [
        (libc::SIGTERM, "ndjson", false, 143),
        (libc::SIGINT, "json", false, 130),
        (0, "ndjson", true, 130),
        (0, "json", true, 130),
    ] {
        let f = Fixture::new();
        let mut child = f
            .command(&["plan", "--target", "home", "--format", format])
            .env("SUNIX_TEST_MODE", "cancel")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !f.root.join("pids").exists() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let pids = fs::read_to_string(f.root.join("pids")).unwrap();
        if broken_pipe {
            drop(child.stdout.take());
        } else {
            // SAFETY: this PID belongs to the backend spawned by this test.
            assert_eq!(unsafe { libc::kill(child.id() as i32, signal) }, 0);
        }
        wait(&mut child);
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(status));
        if !broken_pipe {
            assert_eq!(terminal(&output)["error"]["code"], "cancelled");
        }
        for pid in pids.split_whitespace().map(|p| p.parse::<i32>().unwrap()) {
            assert_eq!(
                unsafe { libc::kill(pid, 0) },
                -1,
                "child {pid} survived cancellation"
            );
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
        }
    }
}
