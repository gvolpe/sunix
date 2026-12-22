# SUNix backend API v1

Launch one SUNix process per request. Backend dispatch happens before renderer setup, config-driven GUI startup, or GTK initialization. `DISPLAY` and `WAYLAND_DISPLAY` may be unset. The installed binary still links the usual GTK libraries; there is no separate backend-only package, daemon, socket, polling, or GTK embedding.

## Commands

```console
sunix backend info
sunix backend report --target home --format json
sunix backend report --target nixos --format ndjson
sunix backend plan --target home --format ndjson
sunix backend demo --format json
```

`--format` defaults to `json`, including for `info`. Both formats are accepted for all operations. `--target` is required for `report` and `plan` and forbidden for `info` and `demo`. Targets are exactly `home` and `nixos`. Duplicate options, unknown options, and GUI/export flags are rejected. Backend commands do not read stdin.

`info`, `report`, and `plan` load the existing `$XDG_CONFIG_HOME/sunix/sunix.toml` (falling back to `$HOME/.config/sunix/sunix.toml`). All existing required fields, path expansion, per-target directories, flake names, `dix_binary`, and nixpkgs input overrides apply. Stylesheets are reported as preferences; the backend does not open them or initialize theming. `info` does not run Nix or dix and does not check whether configured targets can build.

`enable_build_plans` is a frontend visibility preference. An explicit `backend plan` request works even when it is false. `demo` needs no config, baseline, Nix, dix, network, or display. It always renders the bundled sample, regardless of `show_demo`.

Reports resolve the baseline, run the shared `nix build --no-link --no-write-lock-file --print-out-paths` command, then `dix diff --output=json`. Home Manager resolves the active profile using the normal XDG/per-user fallback; NixOS resolves `/run/current-system`. Plans use the same build command and overrides with `--dry-run --log-format raw`. `nixpkgs_override=flake` (default) uses `--override-input`; `tack` re-evaluates outputs with `tackOverrides` using `--impure --expr`. These operations never switch/activate generations or write flake/Tack lock files, but report builds can download/build store paths and both operations may refresh fetched inputs.

## Framing and compatibility

Every top-level object contains integer `schema_version: 1`. JSON mode writes exactly one result/error envelope followed by a newline to stdout. Progress/diagnostics go to stderr. NDJSON mode writes one complete object per line, flushing after each event:

```json
{"schema_version":1,"type":"started","operation":"report","target":"home"}
{"schema_version":1,"type":"progress","phase":"build","message":"building fixture"}
{"schema_version":1,"type":"progress","phase":"diff","message":"$ dix diff --output=json ..."}
```

The final line is exactly one `result` or `error` during normal execution. JSON mode uses these same terminal shapes without preceding events. `info` and `demo` have `target: null` in their started events. Argument errors produce a single error envelope even when NDJSON was requested; there is no started event for a rejected request.

Progress phases are `build`, `diff`, and `plan`. Messages are best-effort diagnostic chunks/lines, potentially truncated; consumers must not parse them or infer percentages. Child stdout is captured internally and never passed through unframed. A frontend must drain both stdout and stderr while the operation runs.

Within schema v1, existing fields retain their meaning and JSON types. Additional fields, event types, phase values, and upstream status/version-kind values may appear; clients should ignore unknown fields/events and tolerate unfamiliar values. Breaking changes require a new schema/API version. Numeric quantities remain numeric; byte fields explicitly end in `_bytes`. Missing quantities are `null`, never zero or a formatted placeholder. Zero is a known value. Display fields are supplementary text and have no parsing/format stability guarantee. Reports represent changed package entries, not a complete package inventory.

## Info result

The envelope is `{"schema_version":1,"type":"result","data":{...}}` with these data fields:

| Field | Type / meaning |
| --- | --- |
| `kind` | `"info"` |
| `sunix_version` | SUNix package version string |
| `backend_api_version` | Integer `1` |
| `nixpkgs_override` | `"flake"` (default) or `"tack"` |
| `operations` | `["info", "report", "plan", "demo"]` |
| `targets` | Two identity objects described below |
| `preferences` | Boolean `enable_build_plans`, `show_demo`, `use_dux_theme`; nullable `style_css` path |
| `nixpkgs_input`, `nixpkgs_url` | Effective build override strings |
| `dix_binary` | Effective executable path/name, default `"dix"` |

An identity contains `target`, `flake` (configuration name), `flake_directory` (effective directory after config expansion/fallback), and `attribute` (local `.#...` build attribute). Directories retain relative paths if configured relatively; they are not required to exist for `info`. Backend configuration paths must be UTF-8. Attributes and configuration names use the existing SUNix/Nix syntax.

## Report result

Representative full response for a small report (pretty-printed for readability):

```json
{
  "schema_version": 1,
  "type": "result",
  "data": {
    "kind": "report",
    "identity": {
      "target": "home",
      "flake": "alice",
      "flake_directory": "/home/alice/nix-config",
      "attribute": ".#homeConfigurations.alice.activationPackage"
    },
    "baseline_path": "/nix/store/old-home-manager-generation",
    "output_paths": ["/nix/store/new-home-manager-generation"],
    "groups": [{
      "status": "upgraded",
      "upstream_status": "Upgraded",
      "packages": [{
        "has_omitted_versions": false,
        "name": "example",
        "versions": [{
          "kind": "changed",
          "version": null,
          "old": {"name": "1.0", "amount": 1},
          "new": {"name": "2.0", "amount": 1},
          "old_amount": null,
          "new_amount": null
        }],
        "size_delta_bytes": 42,
        "version_display": "1.0 -> 2.0",
        "size_display": "+42 B"
      }]
    }],
    "package_change_count": 1,
    "paths": {"old": 1, "new": 2, "added": 1, "removed": 0},
    "size_old_bytes": null,
    "size_new_bytes": 2048
  }
}
```

Known group `status` identifiers are `added`, `removed`, `upgraded`, `downgraded`, and `changed`. Unrecognized statuses use `other`, preserving the exact value in `upstream_status`. Groups follow the existing report ordering; packages retain upstream order within groups. Do not rely on ordering to identify a group.

Version changes preserve upstream `kind` (`changed`, `added`, `removed`, `amount_changed`, or an unknown string). Each has nullable `version`, `old`, `new`, `old_amount`, and `new_amount`. Version objects contain nullable `name` and `amount`. A null upstream version name remains null; the display string uses `unknown`. A literal version name `"unknown"` remains a string. `amount_changed` preserves its numeric counts. Raw versions are not shortened/compacted for display. `has_omitted_versions` indicates that dix omitted some entries; no versions are invented to fill gaps.

`size_delta_bytes` is a signed integer or null. `size_old_bytes` and `size_new_bytes` are upstream totals or null. `paths` is null when dix supplies no path summary; otherwise all four counts are numeric. `package_change_count` counts the returned package entries across groups. It does not imply the old/new generation package totals. Empty reports use `groups: []` and `package_change_count: 0`.

The deterministic demo uses the same report schema with `identity: null`, `baseline_path: null`, and `output_paths: []`, because it performs no build. Use `sunix backend demo --format json` as a frontend development fixture. Its sample contents may change across SUNix releases; its v1 schema remains compatible.

## Plan result

```json
{
  "schema_version": 1,
  "type": "result",
  "data": {
    "kind": "plan",
    "identity": {
      "target": "home",
      "flake": "alice",
      "flake_directory": "/home/alice/nix-config",
      "attribute": ".#homeConfigurations.alice.activationPackage"
    },
    "builds": ["/nix/store/aaa-system.drv"],
    "downloads": ["/nix/store/ccc-hello-2.12"],
    "unknown": [],
    "download_summary_display": "1.20 MiB download, 4.00 MiB unpacked",
    "download_bytes": null,
    "unpacked_bytes": null,
    "output_display": "this derivation will be built:\n  /nix/store/aaa-system.drv\nthis path will be fetched (1.20 MiB download, 4.00 MiB unpacked):\n  /nix/store/ccc-hello-2.12"
  }
}
```

Lists contain paths recognized by the shared dry-run parser. `unknown` is the list from Nix's “don't know how to build these paths” section, not all unparsed diagnostics. `output_display` retains the full trimmed dry-run stderr, including warnings. Summary text is nullable. Nix's human-readable rounded sizes do not reliably provide exact bytes, so `download_bytes` and `unpacked_bytes` currently remain null. Plans include build dependencies and omit paths already available locally. Upstream output changes can yield empty/partial lists even on success; empty lists alone must not be interpreted as a guarantee that nothing will happen. A full report remains the authoritative package-change preview.

## Errors and exit status

```json
{"schema_version":1,"type":"error","error":{"code":"build_failed","message":"nix build ... failed with exit status: 1"}}
```

| Code | Meaning |
| --- | --- |
| `invalid_arguments` | Unsupported/missing/incompatible CLI arguments |
| `invalid_configuration` | Missing/unreadable/invalid SUNix config |
| `missing_dependency` | Cannot spawn the configured executable (or its working directory is missing) |
| `missing_baseline` | Active generation cannot be located/resolved or its path is not UTF-8 |
| `build_failed` | Build/dry-run spawn, execution, or capture failure |
| `diff_failed` | dix spawn, execution, or capture failure |
| `malformed_output` | Invalid/missing Nix output paths or invalid dix JSON/schema |
| `cancelled` | Handled termination or disconnected stdout reader |
| `internal_error` | Unexpected backend worker failure |

Messages are diagnostic, may contain bounded excerpts of child output, and are not stable identifiers. There are no GTK dialogs. Success exits `0`; argument errors exit `2`; other ordinary failures exit `1`. Handled `SIGINT` exits `130`; handled `SIGTERM` exits `143`. Disconnected stdout exits `130`, including failure to write the terminal response. An external forced kill follows normal OS signal termination semantics.

## Cancellation

Send `SIGTERM` (recommended) or `SIGINT` to the particular SUNix process and wait for it to exit. SUNix creates a separate process group for each command, stops that group with SIGKILL on cancellation, and reaps the command and adopted group descendants. This also happens when the command leader exits while leaving group descendants alive. There are no blocking pipe-reader threads on the backend path, and captured pipes use nonblocking reads. The small direct `libc` dependency supports Linux signal handling, process groups, pipe polling, and child reaping; CLI and config parsing remain dependency-free.

Closing the stdout read pipe is also treated as cancellation, including when a child is silent. Continue draining stderr until the process exits. A cancellation error event is best-effort only: a closed stdout pipe, forced termination, or process crash may leave an incomplete/no terminal event. Treat exit status and process completion as authoritative. SIGKILL cannot run cleanup; allow SUNix to handle SIGTERM before resorting to it. Cleanup is scoped to the operation's process groups; it does not stop the system Nix daemon or promise to cancel daemon-side work already shared with other clients, and cannot control a descendant that deliberately detaches into a new session/group.

## Automated fixtures

`tests/fixtures/report.json`, `plan.txt`, and fake `nix.sh`/`dix.sh` exercise the real CLI with isolated config/state directories and no display or real builds. `cargo test` covers framing, failure statuses, null/unknown data, target/override selection, cancellation/reaping, and closed stdout. Existing GUI and stdin Markdown/PDF export commands retain their behavior.
