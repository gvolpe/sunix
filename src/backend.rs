//! Versioned, GTK-independent wire types and one-shot backend dispatch.
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;

use crate::{build_plan, cli::BackendOptions, command, config, dix, model::UpdateReport};

#[derive(Debug, Serialize)]
struct ApiError {
    code: &'static str,
    message: String,
}
impl ApiError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            code: if message.starts_with("missing_dependency:") {
                "missing_dependency"
            } else {
                code
            },
            message,
        }
    }
}

#[derive(Serialize)]
struct Envelope<'a> {
    schema_version: u32,
    #[serde(flatten)]
    event: Event<'a>,
}
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event<'a> {
    Started {
        operation: &'a str,
        target: Option<&'a str>,
    },
    Progress {
        phase: &'a str,
        message: &'a str,
    },
    Result {
        data: &'a Data,
    },
    Error {
        error: &'a ApiError,
    },
}
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Data {
    Info(Info),
    Report(Report),
    Plan(Plan),
}
#[derive(Serialize)]
struct Identity {
    target: String,
    flake: String,
    flake_directory: PathBuf,
    attribute: String,
}
impl Identity {
    fn new(config: &config::SunixConfig, home: bool) -> Self {
        Self {
            target: if home { "home" } else { "nixos" }.into(),
            flake: if home {
                &config.home_flake
            } else {
                &config.nixos_flake
            }
            .clone(),
            flake_directory: if home {
                config.home_flake_dir()
            } else {
                config.nixos_flake_dir()
            }
            .into(),
            attribute: dix::target_attribute(config, home),
        }
    }
}
#[derive(Serialize)]
struct Info {
    sunix_version: &'static str,
    backend_api_version: u32,
    operations: [&'static str; 4],
    targets: Vec<Identity>,
    preferences: Preferences,
    nixpkgs_input: String,
    nixpkgs_url: String,
    nixpkgs_override: config::NixpkgsOverride,
    dix_binary: PathBuf,
}
#[derive(Serialize)]
struct Preferences {
    enable_build_plans: bool,
    show_demo: bool,
    use_dux_theme: bool,
    style_css: Option<PathBuf>,
}
#[derive(Serialize)]
struct Report {
    identity: Option<Identity>,
    baseline_path: Option<String>,
    output_paths: Vec<String>,
    groups: Vec<Group>,
    package_change_count: usize,
    paths: Option<Counts>,
    size_old_bytes: Option<i64>,
    size_new_bytes: Option<i64>,
}
#[derive(Serialize)]
struct Counts {
    old: i64,
    new: i64,
    added: i64,
    removed: i64,
}
#[derive(Serialize)]
struct Group {
    status: String,
    upstream_status: String,
    packages: Vec<Package>,
}
#[derive(Serialize)]
struct Package {
    has_omitted_versions: bool,
    name: String,
    versions: Vec<VersionChange>,
    size_delta_bytes: Option<i64>,
    version_display: String,
    size_display: String,
}
#[derive(Serialize)]
struct VersionChange {
    kind: String,
    version: Option<Version>,
    old: Option<Version>,
    new: Option<Version>,
    old_amount: Option<i64>,
    new_amount: Option<i64>,
}
#[derive(Serialize)]
struct Version {
    name: Option<String>,
    amount: Option<i64>,
}
impl From<dix::DixVersion> for Version {
    fn from(v: dix::DixVersion) -> Self {
        Self {
            name: v.name,
            amount: v.amount,
        }
    }
}
impl From<UpdateReport> for Report {
    fn from(report: UpdateReport) -> Self {
        Self {
            identity: None,
            baseline_path: None,
            output_paths: vec![],
            package_change_count: report.groups.iter().map(|g| g.items.len()).sum(),
            paths: report.totals.paths.map(|p| Counts {
                old: p.old,
                new: p.new,
                added: p.added,
                removed: p.removed,
            }),
            size_old_bytes: report.totals.size_old,
            size_new_bytes: report.totals.size_new,
            groups: report
                .groups
                .into_iter()
                .map(|g| Group {
                    status: g.status.summary_label().into(),
                    upstream_status: g.status.heading().into(),
                    packages: g
                        .items
                        .into_iter()
                        .map(|p| Package {
                            has_omitted_versions: p.has_omitted_versions,
                            name: p.name,
                            size_delta_bytes: p.size_delta_bytes,
                            version_display: p.version,
                            size_display: p.size,
                            versions: p
                                .versions
                                .into_iter()
                                .map(|v| VersionChange {
                                    kind: v.kind,
                                    version: v.version.map(Into::into),
                                    old: v.old.map(Into::into),
                                    new: v.new.map(Into::into),
                                    old_amount: v.old_amount,
                                    new_amount: v.new_amount,
                                })
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}
#[derive(Serialize)]
struct Plan {
    identity: Identity,
    builds: Vec<String>,
    downloads: Vec<String>,
    unknown: Vec<String>,
    download_summary_display: Option<String>,
    download_bytes: Option<u64>,
    unpacked_bytes: Option<u64>,
    output_display: String,
}

fn execute(options: &BackendOptions, logs: mpsc::Sender<String>) -> Result<Data, ApiError> {
    if options.operation == "demo" {
        return Ok(Data::Report(dix::demo_report().into()));
    }
    let config = config::load_config().map_err(|e| ApiError::new("invalid_configuration", e))?;
    for path in [
        Some(config.home_flake_dir()),
        Some(config.nixos_flake_dir()),
        Some(dix::dix_binary(&config)),
        config.style_css.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if path.to_str().is_none() {
            return Err(ApiError::new(
                "invalid_configuration",
                "backend configuration paths must be UTF-8",
            ));
        }
    }
    if options.operation == "info" {
        return Ok(Data::Info(Info {
            sunix_version: env!("CARGO_PKG_VERSION"),
            backend_api_version: 1,
            operations: ["info", "report", "plan", "demo"],
            targets: vec![Identity::new(&config, true), Identity::new(&config, false)],
            dix_binary: dix::dix_binary(&config).into(),
            nixpkgs_input: config.nixpkgs_input,
            nixpkgs_url: config.nixpkgs_url,
            nixpkgs_override: config.nixpkgs_override,
            preferences: Preferences {
                enable_build_plans: config.enable_build_plans,
                show_demo: config.show_demo,
                use_dux_theme: config.use_dux_theme,
                style_css: config.style_css,
            },
        }));
    }
    let home = options.target.as_deref() == Some("home");
    let identity = Identity::new(&config, home);
    if options.operation == "plan" {
        let plan = build_plan::build_plan(&config, home, logs)
            .map_err(|e| ApiError::new("build_failed", e))?;
        return Ok(Data::Plan(Plan {
            identity,
            builds: plan.builds,
            downloads: plan.downloads,
            unknown: plan.unknown,
            download_summary_display: plan.download_summary,
            download_bytes: None,
            unpacked_bytes: None,
            output_display: plan.output,
        }));
    }
    let baseline = dix::baseline_path(home).map_err(|e| ApiError::new("missing_baseline", e))?;
    let baseline = baseline
        .to_str()
        .ok_or_else(|| ApiError::new("missing_baseline", "baseline is not UTF-8"))?
        .to_owned();
    let (report, paths) = dix::build_diff_artifact(
        &config,
        &identity.flake_directory,
        &identity.attribute,
        &baseline,
        &identity.flake,
        Some(&logs),
    )
    .map_err(|(code, e)| ApiError::new(code, e))?;
    let mut report = Report::from(report);
    report.identity = Some(identity);
    report.baseline_path = Some(baseline);
    report.output_paths = paths;
    Ok(Data::Report(report))
}

fn emit(writer: &mut impl Write, event: Event<'_>) -> io::Result<()> {
    let mut record = serde_json::to_vec(&Envelope {
        schema_version: 1,
        event,
    })?;
    record.push(b'\n');
    writer.write_all(&record)?;
    writer.flush()
}

pub(crate) fn run(args: &[String]) -> u8 {
    command::enable_backend();
    let mut stdout = io::stdout().lock();
    let options = match BackendOptions::parse(args) {
        Ok(options) => options,
        Err(message) => {
            let _ = emit(
                &mut stdout,
                Event::Error {
                    error: &ApiError::new("invalid_arguments", message),
                },
            );
            return 2;
        }
    };
    if options.ndjson
        && emit(
            &mut stdout,
            Event::Started {
                operation: &options.operation,
                target: options.target.as_deref(),
            },
        )
        .is_err()
    {
        return 130;
    }
    let (sender, receiver) = mpsc::channel();
    let ndjson = options.ndjson;
    let operation = options.operation.clone();
    let worker = std::thread::spawn(move || execute(&options, sender));
    let mut pipe_closed = false;
    let mut phase = if operation == "plan" { "plan" } else { "build" };
    loop {
        match receiver.recv_timeout(Duration::from_millis(40)) {
            Ok(message) => {
                if message.starts_with("$ ") && message.contains(" diff --output=json ") {
                    phase = "diff";
                }
                if !pipe_closed {
                    if ndjson {
                        pipe_closed = emit(
                            &mut stdout,
                            Event::Progress {
                                phase,
                                message: &message,
                            },
                        )
                        .is_err();
                    } else {
                        let _ = writeln!(io::stderr().lock(), "{message}");
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        // Detect a disconnected reader even while the child is silent.
        pipe_closed |= command::stdout_closed();
        if pipe_closed {
            command::cancel();
        }
    }
    let result = worker
        .join()
        .unwrap_or_else(|_| Err(ApiError::new("internal_error", "backend worker panicked")));
    let result = if command::cancellation_status().is_some() {
        Err(ApiError::new("cancelled", "operation cancelled"))
    } else {
        result
    };
    let status = match &result {
        Ok(_) => 0,
        Err(_) => 1,
    };
    if !pipe_closed {
        let event = match &result {
            Ok(data) => Event::Result { data },
            Err(error) => Event::Error { error },
        };
        if emit(&mut stdout, event).is_err() {
            return 130;
        }
    }
    command::cancellation_status().unwrap_or(status)
}
