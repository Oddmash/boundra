use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn audit_reports_dependency_drift_without_changing_workspace() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace =
        Workspace(std::env::temp_dir().join(format!("boundra-audit-{}-{id}", std::process::id())));
    let root = &workspace.0;
    fs::create_dir_all(root).unwrap();

    for (name, path, declared) in [
        (
            "billing",
            "domains/commerce/billing",
            vec!["order", "shipping"],
        ),
        ("order", "domains/order", vec![]),
        ("shipping", "domains/shipping", vec![]),
    ] {
        let dir = root.join(path);
        fs::create_dir_all(dir.join("shared")).unwrap();
        fs::write(dir.join("shared/public.ts"), "export {};\n").unwrap();
        fs::write(dir.join("domain.json"), serde_json::json!({
            "name": name, "publicApi": {"client": [], "server": [], "shared": ["./shared/public.ts"]},
            "dependsOn": declared,
        }).to_string()).unwrap();
    }
    let file = root.join("domains/commerce/billing/shared/public.ts");
    let source = "import '@domains/order/shared/public';\n";
    fs::write(&file, source).unwrap();
    fs::write(
        root.join("domains/order/shared/public.ts"),
        "import '../..//shipping/shared/public';\n",
    )
    .unwrap();
    fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"paths":{"@domains/*":["./domains/*"]}}}"#,
    )
    .unwrap();

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .current_dir(root)
            .output()
            .unwrap()
    };
    let output = run(&["audit", "--format", "json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["meta"]["scanned_file_count"], 3);
    assert_eq!(report["meta"]["analyzed_domain_count"], 3);
    assert_eq!(
        report["edges"][0]["classification"],
        "declared_and_observed"
    );
    assert_eq!(
        report["edges"][0]["evidence"][0]["file"],
        "domains/commerce/billing/shared/public.ts"
    );
    assert_eq!(report["edges"][1]["classification"], "declared_only");
    assert_eq!(report["edges"][2]["classification"], "observed_only");
    assert_eq!(run(&["audit", "--format=json"]).stdout, output.stdout);
    assert!(String::from_utf8_lossy(&run(&["audit"]).stdout).contains("observed_only"));
    let html = run(&["audit", "--file-cycles", "--format=html"]);
    assert!(html.status.success());
    let policy = String::from_utf8_lossy(&html.stdout);
    assert!(policy.contains("script-src 'sha256-"));
    assert!(!policy.contains("script-src 'unsafe-inline'"));
    let page = String::from_utf8(html.stdout).unwrap();
    for expected in [
        "Content-Security-Policy",
        "data-kind=\"declared_and_observed\"",
        "data-kind=\"declared_only\"",
        "data-kind=\"observed_only\"",
        "File-cycle evidence",
        "unresolved or external",
    ] {
        assert!(page.contains(expected), "{expected}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), source);
    assert_eq!(
        run(&["check-boundaries", "--format", "json"]).status.code(),
        Some(1)
    );
    let invalid = run(&["audit", "--format", "json", "--invalid"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(serde_json::from_slice::<Value>(&invalid.stdout).is_ok());
    assert!(
        String::from_utf8_lossy(&run(&["audit", "--help"]).stdout).contains("--format text|json")
    );
    assert!(String::from_utf8_lossy(&run(&["completions", "bash"]).stdout).contains("audit"));
    fs::write(
        root.join("boundra.config.json"),
        r#"{"checkBoundaries":{"ignore":["domains/shipping/**"]}}"#,
    )
    .unwrap();
    let report: Value = serde_json::from_slice(&run(&["audit", "--format=json"]).stdout).unwrap();
    assert_eq!(report["domains"][2]["scanned_file_count"], 0);
    assert!(String::from_utf8_lossy(&run(&["audit"]).stdout).contains("shipping: 0 scanned files"));
    fs::write(root.join("broken.ts"), [0xff]).unwrap();
    let scan_error = run(&["audit", "--format=json"]);
    assert_eq!(scan_error.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&scan_error.stdout).contains("PROJECT-002"));
    fs::write(root.join("boundra.config.json"), "{").unwrap();
    let load_error = run(&["audit", "--format=json"]);
    assert_eq!(load_error.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&load_error.stdout).contains("PROJECT-001"));
}

#[test]
fn audit_file_cycles_is_optional_and_reports_source_evidence() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace =
        Workspace(std::env::temp_dir().join(format!("boundra-cycles-{}-{id}", std::process::id())));
    let root = &workspace.0;
    let shared = root.join("domains/catalog/shared");
    fs::create_dir_all(&shared).unwrap();
    fs::write(root.join("domains/catalog/domain.json"), r#"{"name":"catalog","publicApi":{"client":[],"server":[],"shared":["./shared/public.ts"]},"dependsOn":[]}"#).unwrap();
    fs::write(shared.join("public.ts"), "export {};\n").unwrap();
    fs::write(shared.join("a.ts"), "import './b';\n").unwrap();
    fs::write(shared.join("b.ts"), "import './a.ts';\n").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .current_dir(root)
            .output()
            .unwrap()
    };
    let plain: Value = serde_json::from_slice(&run(&["audit", "--format=json"]).stdout).unwrap();
    assert!(plain.get("file_cycles").is_none());
    let output = run(&["audit", "--file-cycles", "--format=json"]);
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let group = &report["file_cycles"]["groups"][0];
    assert_eq!(
        group["files"],
        serde_json::json!(["domains/catalog/shared/a.ts", "domains/catalog/shared/b.ts"])
    );
    assert_eq!(group["edges"][0]["evidence"][0]["import"], "./b");
    assert_eq!(group["edges"][0]["evidence"][0]["line"], 1);
    assert!(
        String::from_utf8_lossy(&run(&["audit", "--file-cycles"]).stdout)
            .contains("File cycle groups: 1")
    );
    assert_eq!(
        run(&["audit", "--format", "--file-cycles", "json"])
            .status
            .code(),
        Some(2)
    );
    fs::create_dir_all(shared.join("generated.ts")).unwrap();
    fs::write(shared.join("a.ts"), "import './generated.ts';\n").unwrap();
    fs::write(shared.join("generated.ts/index.ts"), "import '../a';\n").unwrap();
    let report: Value =
        serde_json::from_slice(&run(&["audit", "--file-cycles", "--format=json"]).stdout).unwrap();
    assert_eq!(
        report["file_cycles"]["groups"][0]["files"],
        serde_json::json!([
            "domains/catalog/shared/a.ts",
            "domains/catalog/shared/generated.ts/index.ts"
        ])
    );
}

#[test]
fn audit_file_cycles_does_not_redirect_out_of_scope_targets() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(std::env::temp_dir().join(format!(
        "boundra-excluded-cycle-{}-{id}",
        std::process::id()
    )));
    let root = &workspace.0;
    fs::create_dir_all(root.join("domains")).unwrap();
    fs::create_dir_all(root.join("src/b")).unwrap();
    fs::write(root.join("src/a.ts"), "import './b';\n").unwrap();
    fs::write(root.join("src/b.ts"), "export {};\n").unwrap();
    fs::write(root.join("src/b/index.ts"), "import '../a';\n").unwrap();
    fs::write(
        root.join("boundra.config.json"),
        r#"{"checkBoundaries":{"ignore":["src/b.ts"]}}"#,
    )
    .unwrap();

    let audit = || {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(["audit", "--file-cycles", "--format=json", "--root"])
            .arg(root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let report = audit();
    assert_eq!(report["file_cycles"]["groups"], serde_json::json!([]));
    assert_eq!(report["file_cycles"]["resolved_import_count"], 1);
    assert_eq!(
        report["file_cycles"]["unresolved_or_external_import_count"],
        1
    );

    fs::remove_file(root.join("src/b.ts")).unwrap();
    let report = audit();
    assert_eq!(
        report["file_cycles"]["groups"][0]["files"],
        serde_json::json!(["src/a.ts", "src/b/index.ts"])
    );

    fs::write(root.join("src/b/index.ts"), "import '../../../src/a';\n").unwrap();
    let report = audit();
    assert_eq!(report["file_cycles"]["groups"], serde_json::json!([]));
    assert_eq!(
        report["file_cycles"]["unresolved_or_external_import_count"],
        1
    );
}

#[test]
fn architecture_queries_report_coupling_paths_and_snapshot_changes() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(
        std::env::temp_dir().join(format!("boundra-queries-{}-{id}", std::process::id())),
    );
    let root = &workspace.0;
    let add_domain = |name: &str, depends_on: &[&str], source: &str| {
        let domain = root.join("domains").join(name);
        fs::create_dir_all(domain.join("shared")).unwrap();
        fs::write(domain.join("shared/main.ts"), source).unwrap();
        fs::write(domain.join("domain.json"), serde_json::json!({
            "name": name, "publicApi": {"client": [], "server": [], "shared": ["./shared/main.ts"]},
            "dependsOn": depends_on,
        }).to_string()).unwrap();
    };
    add_domain(
        "alpha",
        &["beta", "gamma"],
        "import '../../beta/shared/main';\n",
    );
    add_domain("beta", &[], "import '../../omega/shared/main';\n");
    add_domain("gamma", &["omega"], "export {};\n");
    add_domain("omega", &[], "import '../../alpha/shared/main';\n");
    add_domain("isolated", &[], "export {};\n");

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .current_dir(root)
            .output()
            .unwrap()
    };
    let read = |args: &[&str]| {
        let output = run(args);
        assert!(
            output.status.success(),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };

    let stats = read(&["stats", "--format=json"]);
    assert_eq!(stats["domain_count"], 5);
    assert_eq!(stats["scanned_file_count"], 5);
    assert_eq!(
        stats["relationships"],
        serde_json::json!({
            "declared_only": 2, "observed_only": 2, "declared_and_observed": 1
        })
    );
    assert_eq!(
        stats["domains"]["alpha"],
        serde_json::json!({
            "scanned_files": 1, "declared_incoming": 0, "declared_outgoing": 2,
            "observed_incoming": 1, "observed_outgoing": 1
        })
    );

    let path = read(&["why", "alpha", "omega", "--format", "json"]);
    assert_eq!(path["path"].as_array().unwrap().len(), 2);
    assert_eq!(path["path"][0]["to"], "beta");
    assert_eq!(path["path"][1]["classification"], "observed_only");
    assert_eq!(
        path["path"][1]["evidence"][0]["file"],
        "domains/beta/shared/main.ts"
    );
    let check = run(&["check-boundaries", "--format=json"]);
    assert_eq!(check.status.code(), Some(1));
    let check: Value = serde_json::from_slice(&check.stdout).unwrap();
    let audit = read(&["audit", "--format=json"]);
    let evidence = &path["path"][1]["evidence"][0];
    assert!(check["violations"].as_array().unwrap().iter().any(|item| {
        item["rule"] == "BR-006"
            && item["file"] == evidence["file"]
            && item["line"] == evidence["line"]
            && item["import"] == evidence["import"]
    }));
    for field in ["scanned_file_count", "analyzed_domain_count"] {
        assert_eq!(check["meta"][field], audit["meta"][field]);
    }
    assert_eq!(
        read(&["why", "alpha", "isolated", "--format=json"])["path"],
        serde_json::json!([])
    );
    assert_eq!(
        run(&["why", "alpha", "unknown", "--format=json"])
            .status
            .code(),
        Some(2)
    );

    fs::write(
        root.join("before.json"),
        run(&["audit", "--format=json", "--file-cycles"]).stdout,
    )
    .unwrap();
    fs::remove_dir_all(root.join("domains/isolated")).unwrap();
    add_domain("new-domain", &[], "export {};\n");
    add_domain(
        "alpha",
        &["beta", "gamma"],
        "import '../../omega/shared/main';\n",
    );
    add_domain("omega", &[], "export {};\n");
    fs::write(
        root.join("after.json"),
        run(&["audit", "--format=json"]).stdout,
    )
    .unwrap();
    let diff_args = ["diff", "before.json", "after.json", "--format=json"];
    assert_eq!(
        read(&diff_args),
        serde_json::json!({
            "command": "diff", "added_domains": ["new-domain"], "removed_domains": ["isolated"],
            "edges": [
                {"from": "alpha", "to": "beta", "before": "declared_and_observed", "after": "declared_only"},
                {"from": "alpha", "to": "omega", "before": null, "after": "observed_only"},
                {"from": "omega", "to": "alpha", "before": "observed_only", "after": null},
            ],
        })
    );
    assert_eq!(run(&diff_args).stdout, run(&diff_args).stdout);
    let text = run(&["diff", "before.json", "after.json"]);
    assert!(String::from_utf8_lossy(&text.stdout).contains("3 changed relationships"));
    fs::write(root.join("invalid.json"), "{}").unwrap();
    let invalid = run(&["diff", "after.json", "invalid.json", "--format=json"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&invalid.stdout).unwrap()["meta"]["command"],
        "diff"
    );
    for field in ["scanned_file_count", "analyzed_domain_count"] {
        let mut incomplete: Value =
            serde_json::from_slice(&fs::read(root.join("before.json")).unwrap()).unwrap();
        incomplete["meta"].as_object_mut().unwrap().remove(field);
        fs::write(root.join("incomplete.json"), incomplete.to_string()).unwrap();
        let output = run(&["diff", "incomplete.json", "after.json", "--format=json"]);
        assert_eq!(output.status.code(), Some(2));
        let diagnostic: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(diagnostic["errors"][0]["code"], "CLI-001");
        assert!(diagnostic["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains(field));
    }

    for shell in ["bash", "zsh", "fish"] {
        let output = run(&["completions", shell]);
        let completion = String::from_utf8(output.stdout).unwrap();
        assert!(
            completion.contains("stats")
                && completion.contains("why")
                && completion.contains("diff")
        );
    }
}

#[cfg(unix)]
#[test]
fn audit_file_cycles_does_not_probe_symlink_targets() {
    use std::os::unix::fs::symlink;

    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(
        std::env::temp_dir().join(format!("boundra-cycle-symlink-{}-{id}", std::process::id())),
    );
    let root = workspace.0.join("project");
    let outside = workspace.0.join("outside.ts");
    fs::create_dir_all(root.join("domains")).unwrap();
    fs::create_dir_all(root.join("src/b")).unwrap();
    fs::write(root.join("src/a.ts"), "import './b';\n").unwrap();
    fs::write(root.join("src/b/index.ts"), "import '../a';\n").unwrap();
    fs::write(&outside, "export {};\n").unwrap();
    symlink(&outside, root.join("src/b.ts")).unwrap();
    fs::write(
        root.join("boundra.config.json"),
        r#"{"checkBoundaries":{"ignore":["src/b.ts"]}}"#,
    )
    .unwrap();

    let audit = || {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(["audit", "--file-cycles", "--format=json", "--root"])
            .arg(&root)
            .output()
            .unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let present = audit();
    fs::remove_file(outside).unwrap();
    let absent = audit();
    assert_eq!(present, absent);
    assert_eq!(absent["file_cycles"]["groups"], serde_json::json!([]));
    assert_eq!(
        absent["file_cycles"]["unresolved_or_external_import_count"],
        1
    );
}

#[test]
fn dependency_plan_rejects_internal_denied_and_cyclic_candidates_without_writes() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(std::env::temp_dir().join(format!(
        "boundra-dependency-plan-{}-{id}",
        std::process::id()
    )));
    let root = &workspace.0;
    for (name, imports) in [
        ("audit", "export {};\n"),
        ("billing", "import '../../audit/shared/internal';\nimport '../../order/shared/public';\nimport '../../shipping/shared/public';\n"),
        ("order", "import '../../billing/shared/public';\n"),
        ("shipping", "export {};\n"),
    ] {
        let domain = root.join("domains").join(name);
        fs::create_dir_all(domain.join("shared")).unwrap();
        fs::write(domain.join("shared/public.ts"), imports).unwrap();
        fs::write(domain.join("domain.json"), serde_json::json!({
            "name": name, "publicApi":{"client":[],"server":[],"shared":["./shared/public.ts"]}, "dependsOn":[],
        }).to_string()).unwrap();
    }
    fs::write(
        root.join("domains/audit/shared/internal.ts"),
        "export {};\n",
    )
    .unwrap();
    fs::write(
        root.join("boundra.config.json"),
        r#"{"checkBoundaries":{"denyDomainDependencies":{"billing":["shipping"]}}}"#,
    )
    .unwrap();
    let manifests: Vec<_> = ["audit", "billing", "order", "shipping"]
        .into_iter()
        .map(|domain| {
            let path = root.join("domains").join(domain).join("domain.json");
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
        .args(["audit", "--dependency-plan", "--format=json"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(output.status.success());
    let run_plan = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .current_dir(root)
            .output()
            .unwrap()
    };
    assert_eq!(
        output.stdout,
        run_plan(&["audit", "--dependency-plan", "--format=json"]).stdout
    );
    let text = run_plan(&["audit", "--dependency-plan"]);
    assert!(text.status.success());
    assert!(String::from_utf8_lossy(&text.stdout).contains("boundra add-dependency billing/order"));
    for option in ["--format=html", "--file-cycles"] {
        assert_eq!(
            run_plan(&["audit", "--dependency-plan", option])
                .status
                .code(),
            Some(2)
        );
    }
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    let candidates = plan["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 4);
    assert!(candidates[0]["reason"]
        .as_str()
        .unwrap()
        .contains("internal import"));
    let workspace_root = plan["workspace_root"].as_str().unwrap();
    assert_eq!(
        fs::canonicalize(workspace_root).unwrap(),
        fs::canonicalize(root).unwrap()
    );
    assert_eq!(
        candidates[1]["apply_args"],
        serde_json::json!(["add-dependency", "billing/order", "--root", workspace_root])
    );
    assert!(candidates[0]["apply_args"].is_null());
    assert!(candidates[2]["reason"]
        .as_str()
        .unwrap()
        .contains("explicitly denied"));
    assert!(candidates[3]["reason"]
        .as_str()
        .unwrap()
        .contains("manifest cycle"));
    for (path, bytes) in &manifests {
        assert_eq!(fs::read(path).unwrap(), *bytes);
    }

    let rejected = run_plan(&["audit", "--dependency-plan", "--apply", "--format=json"]);
    assert_eq!(rejected.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&rejected.stdout).contains("require manual review"));
    for (path, bytes) in &manifests {
        assert_eq!(fs::read(path).unwrap(), *bytes);
    }
    let help = run_plan(&["audit", "--help"]);
    assert!(help.status.success());
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(help.contains("[--file-cycles | --dependency-plan [--apply]]"));
    assert!(help.contains("updates domain manifests under an exclusive workspace lock"));
    assert!(help.contains("needs manual review"));

    let caller = root.join("other workspace");
    let mut caller_manifests = Vec::new();
    for name in ["billing", "order"] {
        let relative = PathBuf::from("domains").join(name).join("domain.json");
        let path = caller.join(&relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes = fs::read(root.join(relative)).unwrap();
        fs::write(&path, &bytes).unwrap();
        caller_manifests.push((path, bytes));
    }
    let audit_from_caller = |format: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args([
                "audit",
                "--dependency-plan",
                "--root",
                "..",
                "--format",
                format,
            ])
            .current_dir(&caller)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    let external_plan: Value = serde_json::from_str(&audit_from_caller("json")).unwrap();
    let external_root = external_plan["workspace_root"].as_str().unwrap();
    assert_eq!(
        fs::canonicalize(external_root).unwrap(),
        fs::canonicalize(root).unwrap()
    );
    let text = audit_from_caller("text");
    assert!(text.contains(&format!(
        "Audited workspace: {:?}",
        PathBuf::from(external_root)
    )));
    assert!(text.contains("From the audited workspace, run: boundra add-dependency billing/order"));

    let args = external_plan["candidates"][1]["apply_args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| argument.as_str().unwrap());
    let applied = Command::new(env!("CARGO_BIN_EXE_boundra"))
        .args(args)
        .current_dir(caller)
        .output()
        .unwrap();
    assert!(applied.status.success(), "{:?}", applied);
    let audited_manifest = fs::read(root.join("domains/billing/domain.json")).unwrap();
    let audited_manifest: Value = serde_json::from_slice(&audited_manifest).unwrap();
    assert_eq!(audited_manifest["dependsOn"], serde_json::json!(["order"]));
    for (path, bytes) in caller_manifests {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn workspace_root_domains_resolve_aliases_and_relative_imports() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(
        std::env::temp_dir().join(format!("boundra-root-imports-{}-{id}", std::process::id())),
    );
    let root = &workspace.0;
    for (name, prefix) in [("landing", "apps"), ("docs", "packages")] {
        let dir = root.join("workspace").join(prefix).join(name);
        fs::create_dir_all(dir.join("shared")).unwrap();
        fs::write(
            dir.join("domain.json"),
            serde_json::json!({
                "name": name,
                "dependsOn": [],
                "publicApi": {"client": [], "server": [], "shared": ["./shared/index.ts"]}
            })
            .to_string(),
        )
        .unwrap();
        fs::write(dir.join("shared/index.ts"), "export {};\n").unwrap();
    }
    fs::write(
        root.join("boundra.config.json"),
        r#"{"paths":{"domains":"."}}"#,
    )
    .unwrap();
    fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"paths":{"@docs":["./workspace/packages/docs/shared/index.ts"]}}}"#,
    )
    .unwrap();
    let file = "workspace/apps/landing/shared/index.ts";
    let imports = [
        "@docs",
        "../../../packages/docs/shared/index.ts",
        "workspace/packages/docs/shared/index.ts",
    ];
    fs::write(
        root.join(file),
        imports.map(|path| format!("import '{path}';\n")).concat(),
    )
    .unwrap();

    let run = |args: &[&str], expected_code| {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .arg("--format=json")
            .current_dir(root)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected_code));
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let check = run(&["check-boundaries"], 1);
    let why = run(&["why", "landing", "docs"], 0);
    let violations = check["violations"].as_array().unwrap();
    let evidence = why["path"][0]["evidence"].as_array().unwrap();
    assert_eq!(violations.len(), imports.len());
    assert_eq!(evidence.len(), imports.len());
    for (index, import) in imports.iter().enumerate() {
        let line = index + 1;
        assert!(violations.iter().any(|item| {
            item["rule"] == "BR-006"
                && item["file"] == file
                && item["line"] == line
                && item["import"] == *import
        }));
        assert!(evidence.iter().any(|item| {
            item["file"] == file && item["line"] == line && item["import"] == *import
        }));
    }
}

#[test]
fn directory_aliases_use_only_an_unambiguous_scanned_index() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(std::env::temp_dir().join(format!(
        "boundra-directory-alias-{}-{id}",
        std::process::id()
    )));
    let root = &workspace.0;

    for (domain, path, source) in [
        ("consumer", "shared/public.ts", "import 'catalog';\n"),
        ("catalog", "src/index.ts", "export {};\n"),
    ] {
        let directory = root.join("domains").join(domain);
        let source_path = directory.join(path);
        fs::create_dir_all(source_path.parent().unwrap()).unwrap();
        fs::write(&source_path, source).unwrap();
        fs::write(
            directory.join("domain.json"),
            serde_json::json!({
                "name": domain,
                "dependsOn": [],
                "publicApi": {"client": [], "server": [], "shared": [format!("./{path}")]}
            })
            .to_string(),
        )
        .unwrap();
    }
    fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"paths":{"catalog":["domains/catalog/src"]}}}"#,
    )
    .unwrap();

    let run = |args: &[&str], expected| {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .arg("--format=json")
            .current_dir(root)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let verify = |rule: &str, target: &str, status: &str| {
        let check = run(&["check-boundaries"], 1);
        let violations = check["violations"].as_array().unwrap();
        assert_eq!(violations.len(), 1, "{check}");
        assert_eq!(violations[0]["rule"], rule);
        let why = run(&["why", "consumer", "catalog"], 0);
        let evidence = &why["path"][0]["evidence"];
        assert_eq!(evidence[0]["resolved_path"], target);
        for field in ["file", "line", "import"] {
            assert_eq!(violations[0][field], evidence[0][field], "{field}");
        }
        let plan = run(&["audit", "--dependency-plan"], 0);
        assert_eq!(plan["candidates"][0]["evidence"], *evidence);
        assert_eq!(plan["candidates"][0]["status"], status);
    };

    let directory = "domains/catalog/src";
    verify("BR-006", "domains/catalog/src/index.ts", "proposed");
    for shadow in [
        "domains/catalog/src.ts",
        "domains/catalog/src/index.js",
        "domains/catalog/src/package.json",
    ] {
        let shadow = root.join(shadow);
        fs::write(&shadow, "{}\n").unwrap();
        verify("BR-004", directory, "manual_review");
        fs::remove_file(shadow).unwrap();
    }
    let config = root.join("boundra.config.json");
    fs::write(
        &config,
        r#"{"checkBoundaries":{"ignore":["domains/catalog/src/index.js"]}}"#,
    )
    .unwrap();
    let alternate = root.join("domains/catalog/src/index.js");
    fs::write(&alternate, "export {};\n").unwrap();
    verify("BR-004", directory, "manual_review");
    fs::remove_file(&alternate).unwrap();
    verify("BR-006", "domains/catalog/src/index.ts", "proposed");
    fs::write(
        &config,
        r#"{"checkBoundaries":{"ignore":["domains/catalog/src/index.ts"]}}"#,
    )
    .unwrap();
    verify("BR-004", directory, "manual_review");

    #[cfg(unix)]
    {
        fs::remove_file(&config).unwrap();
        std::os::unix::fs::symlink("index.ts", &alternate).unwrap();
        verify("BR-004", directory, "manual_review");
        fs::remove_file(alternate).unwrap();
    }
    fs::write(config, "{}").unwrap();
    let manifest = root.join("domains/catalog/domain.json");
    let mut declaration: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    declaration["publicApi"]["shared"] = serde_json::json!(["./src"]);
    fs::write(&manifest, declaration.to_string()).unwrap();
    verify("BR-006", directory, "proposed");

    fs::write(
        root.join("boundra.config.json"),
        r#"{"checkBoundaries":{"includeExtensions":["ts","mts"]}}"#,
    )
    .unwrap();
    let original_index = root.join("domains/catalog/src/index.ts");
    fs::rename(&original_index, original_index.with_extension("mts")).unwrap();
    declaration["publicApi"]["shared"] = serde_json::json!(["./src/index.mts"]);
    fs::write(manifest, declaration.to_string()).unwrap();
    verify("BR-004", directory, "manual_review");
}

#[test]
fn directory_aliases_can_resolve_workspace_root_indexes() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(
        std::env::temp_dir().join(format!("boundra-root-index-{}-{id}", std::process::id())),
    );
    let root = workspace.0.join("catalog");
    let consumer = root.join("packages/consumer");
    fs::create_dir_all(consumer.join("shared")).unwrap();
    fs::write(
        root.join("boundra.config.json"),
        r#"{"paths":{"domains":"."}}"#,
    )
    .unwrap();
    fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"moduleResolution":"node","paths":{"catalog":["."]}}}"#,
    )
    .unwrap();
    fs::write(root.join("index.ts"), "export {};\n").unwrap();
    fs::write(
        root.join("domain.json"),
        r#"{"name":"catalog","dependsOn":[],"publicApi":{"client":[],"server":[],"shared":["./index.ts"]}}"#,
    )
    .unwrap();
    fs::write(consumer.join("shared/index.ts"), "import 'catalog';\n").unwrap();
    fs::write(
        consumer.join("domain.json"),
        r#"{"name":"consumer","dependsOn":[],"publicApi":{"client":[],"server":[],"shared":["./shared/index.ts"]}}"#,
    )
    .unwrap();

    let run = |args: &[&str], expected| {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .arg("--format=json")
            .current_dir(&root)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    for (rule, expected_path, status) in [
        ("BR-006", "index.ts", "proposed"),
        ("BR-004", "", "manual_review"),
    ] {
        let check = run(&["check-boundaries"], 1);
        assert_eq!(check["violations"].as_array().unwrap().len(), 1);
        assert_eq!(check["violations"][0]["rule"], rule);
        let why = run(&["why", "consumer", "catalog"], 0);
        assert_eq!(
            why["path"][0]["evidence"][0]["resolved_path"],
            expected_path
        );
        let plan = run(&["audit", "--dependency-plan"], 0);
        assert_eq!(
            plan["candidates"][0]["evidence"],
            why["path"][0]["evidence"]
        );
        assert_eq!(plan["candidates"][0]["status"], status);
        fs::write(root.join("index.js"), "export {};\n").unwrap();
    }
}

#[test]
fn dependency_plan_batch_apply_requires_explicit_intent_and_is_idempotent() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = Workspace(
        std::env::temp_dir().join(format!("boundra-batch-plan-{}-{id}", std::process::id())),
    );
    let root = &workspace.0;
    for (name, imports) in [
        ("billing", "import '../../order/shared/public';\n"),
        ("order", "import '../../shipping/shared/public';\n"),
        ("shipping", "export {};\n"),
    ] {
        let domain = root.join("domains").join(name);
        fs::create_dir_all(domain.join("shared")).unwrap();
        fs::write(domain.join("shared/public.ts"), imports).unwrap();
        fs::write(
            domain.join("domain.json"),
            serde_json::json!({
                "name": name,
                "publicApi": {"client":[],"server":[],"shared":["./shared/public.ts"]},
                "dependsOn":[],
                "custom": {"preserve":true},
            })
            .to_string(),
        )
        .unwrap();
    }
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .current_dir(root)
            .output()
            .unwrap()
    };
    assert_eq!(run(&["audit", "--apply"]).status.code(), Some(2));
    let args = ["audit", "--dependency-plan", "--apply", "--format=json"];
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = root.join("domains/billing/domain.json");
        let before = fs::read(&path).unwrap();
        let permissions = path.metadata().unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o460)).unwrap();
        // A privileged test process can write regardless of the owner mode.
        if fs::OpenOptions::new().write(true).open(&path).is_err() {
            assert_eq!(run(&args).status.code(), Some(3));
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o460);
        }
        fs::set_permissions(path, permissions).unwrap();
    }
    let applied = run(&args);
    assert!(
        applied.status.success(),
        "{}",
        String::from_utf8_lossy(&applied.stdout)
    );
    let result: Value = serde_json::from_slice(&applied.stdout).unwrap();
    assert_eq!(result["applied_count"], 2);
    for (name, target) in [("billing", "order"), ("order", "shipping")] {
        let manifest = root.join("domains").join(name).join("domain.json");
        let contents: Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
        assert_eq!(contents["dependsOn"], serde_json::json!([target]));
        assert_eq!(contents["custom"]["preserve"], true);
    }
    let repeated = run(&args);
    assert!(repeated.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&repeated.stdout).unwrap()["applied_count"],
        0
    );
}
