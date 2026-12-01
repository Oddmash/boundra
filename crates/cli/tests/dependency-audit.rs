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
