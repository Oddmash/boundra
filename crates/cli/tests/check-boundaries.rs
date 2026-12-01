use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

use boundra_core::DEFAULT_BOUNDARY_IGNORE_PATTERNS;
use serde_json::{json, Value};

fn run_boundra(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_boundra"))
        .args(args)
        .current_dir(root)
        .output()
        .expect("failed to run boundra CLI")
}

fn create_temp_dir(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after unix epoch")
        .as_nanos();

    let root = std::env::temp_dir().join(format!("boundra-{name}-{unique}"));
    fs::create_dir_all(&root).expect("failed to create temp dir");
    root
}

fn create_fixture(name: &str) -> PathBuf {
    let root = create_temp_dir(name);

    fs::create_dir_all(root.join("domains/order/client")).expect("failed to create order client");
    fs::create_dir_all(root.join("domains/order/server")).expect("failed to create order server");
    fs::create_dir_all(root.join("domains/auth/shared")).expect("failed to create auth shared");

    root
}

fn parse_json_stdout(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON")
}

fn default_ignore_patterns_json() -> Value {
    Value::Array(
        DEFAULT_BOUNDARY_IGNORE_PATTERNS
            .iter()
            .map(|pattern| Value::String((*pattern).to_string()))
            .collect(),
    )
}

#[test]
fn help_lists_the_complete_v1_command_surface() {
    let root = create_temp_dir("help-output");
    let output = run_boundra(&root, &["--help"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    for command in [
        "add-dependency",
        "check-boundaries",
        "create-domain",
        "generate route|query|mutation",
        "graph-domains",
        "init",
    ] {
        assert!(stdout.contains(command), "help should list {command}");
    }
}

#[test]
fn doctor_reports_workspace_readiness_and_discovers_ancestors() {
    let root = create_temp_dir("doctor");
    let missing = run_boundra(&root, &["doctor", "--root", ".", "--format=json"]);
    assert_eq!(missing.status.code(), Some(2));
    assert_eq!(
        parse_json_stdout(&missing)["errors"][0]["code"],
        "DOCTOR-001"
    );
    assert!(run_boundra(&root, &["init"]).status.success());
    let empty = run_boundra(&root, &["doctor", "--format", "json"]);
    assert_eq!(empty.status.code(), Some(1));
    assert_eq!(parse_json_stdout(&empty)["status"], "empty");
    assert!(run_boundra(&root, &["create-domain", "order"])
        .status
        .success());
    let nested = root.join("domains/order");
    let ready = run_boundra(&nested, &["doctor", "--format=json"]);
    assert_eq!(ready.status.code(), Some(0));
    let report = parse_json_stdout(&ready);
    assert_eq!(report["status"], "ready");
    assert_eq!(report["domain_count"], 1);
    assert_eq!(report["analyzed_domain_count"], 1);
    assert_eq!(
        run_boundra(&nested, &["doctor", "--root", "."])
            .status
            .code(),
        Some(2)
    );
    fs::write(root.join("boundra.config.json"), "{ invalid").unwrap();
    let invalid = run_boundra(&nested, &["doctor", "--format=json"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(
        parse_json_stdout(&invalid)["errors"][0]["code"],
        "PROJECT-001"
    );
}

#[test]
fn command_help_and_init_default_are_usable() {
    let root = create_temp_dir("command-help");
    for command in [
        "add-dependency",
        "check-boundaries",
        "create-domain",
        "generate",
        "graph-domains",
        "init",
        "impact",
    ] {
        for flag in ["--help", "-h"] {
            let output = run_boundra(&root, &[command, flag]);
            assert!(output.status.success());
            assert!(String::from_utf8_lossy(&output.stdout)
                .contains(&format!("Usage: boundra {command}")));
        }
    }
    let output = run_boundra(&root, &["init"]);
    assert!(output.status.success());
    let config: Value =
        serde_json::from_slice(&fs::read(root.join("boundra.config.json")).unwrap()).unwrap();
    assert_eq!(
        config["project"]["name"],
        root.file_name().unwrap().to_str().unwrap()
    );
    let output = run_boundra(&root, &["check-boundaries"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout)
        .contains("Scanned 0 source file(s) across 0 analyzed domain(s)"));
    assert!(run_boundra(&root, &["create-domain", "order"])
        .status
        .success());
    let output = run_boundra(&root, &["impact", "order"]);
    assert!(String::from_utf8_lossy(&output.stdout)
        .contains("Direct consumers:\n  (none)\nIndirect consumers:\n  (none)"));
    let output = run_boundra(&root, &["init", "--root", "nested-app"]);
    assert!(output.status.success());
    let nested: Value =
        serde_json::from_slice(&fs::read(root.join("nested-app/boundra.config.json")).unwrap())
            .unwrap();
    assert_eq!(nested["project"]["name"], "nested-app");
}

#[test]
fn init_creates_a_valid_non_destructive_workspace() {
    let root = create_temp_dir("init-workspace");
    let root_arg = root.to_string_lossy().to_string();

    let output = run_boundra(&root, &["init", "--root", &root_arg, "--name", "task-app"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("init: OK (task-app)"));
    assert!(root.join("boundra.config.json").is_file());
    assert!(root.join("apps").is_dir());
    assert!(root.join("domains").is_dir());

    let config: Value = serde_json::from_slice(
        &fs::read(root.join("boundra.config.json")).expect("failed to read generated config"),
    )
    .expect("generated config should be valid JSON");
    assert_eq!(
        config["checkBoundaries"]["ignore"],
        default_ignore_patterns_json()
    );
    assert!(config["checkBoundaries"]["includeExtensions"]
        .as_array()
        .is_some_and(|extensions| extensions
            .iter()
            .any(|value| value.as_str() == Some("svelte"))));

    let check = run_boundra(
        &root,
        &["check-boundaries", "--root", &root_arg, "--format", "json"],
    );
    assert_eq!(check.status.code(), Some(0));

    let repeated = run_boundra(&root, &["init", "--root", &root_arg]);
    let stderr = String::from_utf8_lossy(&repeated.stderr);
    assert_eq!(repeated.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] PROJECT-003"));
}

#[test]
fn committed_example_uses_default_boundary_ignore_patterns() {
    let example_config = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/order-billing/boundra.config.json");
    let config: Value =
        serde_json::from_slice(&fs::read(example_config).expect("failed to read example config"))
            .expect("example config should be valid JSON");

    assert_eq!(
        config["checkBoundaries"]["ignore"],
        default_ignore_patterns_json()
    );
}

#[test]
fn version_matches_the_cli_package_version() {
    let root = create_temp_dir("version-output");
    let output = run_boundra(&root, &["--version"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout.trim(),
        format!("boundra {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn missing_command_prints_actionable_diagnostic() {
    let root = create_temp_dir("missing-command");
    let output = run_boundra(&root, &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] CLI-001"));
    assert!(stderr.contains("boundra --help"));
}

#[test]
fn usage_errors_are_json_when_json_is_requested() {
    let root = create_temp_dir("json-usage-error");
    let output = run_boundra(
        &root,
        &["check-boundaries", "--format", "json", "--unknown"],
    );
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(json["status"], "error");
    assert_eq!(json["errors"][0]["code"], "CLI-001");
    assert_eq!(json["meta"]["command"], "check-boundaries");
}

fn write_domain_manifest(root: &Path, domain: &str, name: &str, depends_on: &[&str]) {
    let depends_on = depends_on
        .iter()
        .map(|dependency| format!("\"{dependency}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let domain_root = root.join(format!("domains/{domain}"));

    fs::create_dir_all(domain_root.join("shared")).expect("failed to create shared layer");
    fs::write(domain_root.join("shared/public.ts"), "export {};\n")
        .expect("failed to write public API");
    fs::write(
        domain_root.join("domain.json"),
        format!(
            r#"{{
  "name": "{name}",
  "publicApi": {{
    "client": [],
    "server": [],
    "shared": ["./shared/public.ts"]
  }},
  "dependsOn": [{depends_on}]
}}
"#
        ),
    )
    .expect("failed to write domain manifest");
}

#[test]
fn check_boundaries_defaults_to_text_output() {
    let root = create_fixture("text-output");
    fs::write(
        root.join("domains/order/client/use-order.ts"),
        "import { checkout } from '../server/checkout';\n",
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(1));
    assert!(stdout.contains("[BOUNDARY_VIOLATION] BR-001"));
    assert!(stdout.contains("check-boundaries: FAILED (1 violation(s))"));
}

#[test]
fn check_boundaries_supports_ci_reports_without_changing_exit_codes() {
    let root = create_fixture("ci-reports");
    let relative = "domains/order/client/use order.ts";
    fs::write(root.join(relative), "import '../server/checkout';\n").unwrap();
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .unwrap();
    let github = run_boundra(&root, &["check-boundaries", "--format", "github"]);
    assert_eq!(github.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&github.stdout)
        .contains("::error file=domains/order/client/use order.ts,line=1,title=BR-001::"));
    let sarif = run_boundra(&root, &["check-boundaries", "--format=sarif"]);
    assert_eq!(sarif.status.code(), Some(1));
    let report = parse_json_stdout(&sarif);
    assert_eq!(report["version"], "2.1.0");
    assert_eq!(report["runs"][0]["results"][0]["ruleId"], "BR-001");
    assert_eq!(
        report["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"]
            ["uri"],
        "domains/order/client/use%20order.ts"
    );
    fs::write(root.join(relative), "export {};\n").unwrap();
    let clean = run_boundra(&root, &["check-boundaries", "--format=sarif"]);
    assert_eq!(clean.status.code(), Some(0));
    assert_eq!(parse_json_stdout(&clean)["runs"][0]["results"], json!([]));
    let invalid = run_boundra(&root, &["check-boundaries", "--format=sarif", "--unknown"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(
        parse_json_stdout(&invalid)["runs"][0]["invocations"][0]["executionSuccessful"],
        false
    );
}

#[test]
fn check_boundaries_accepts_space_separated_json_format() {
    let root = create_fixture("json-output");
    write_domain_manifest(&root, "auth", "auth", &[]);
    write_domain_manifest(&root, "order", "order", &["auth"]);
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "import { LoginRequest } from '../../auth/shared/public';\n",
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/auth/shared/public.ts"),
        "export type LoginRequest = { email: string };\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(json["status"], "passed");
    assert_eq!(json["violations"].as_array().map(Vec::len), Some(0));
    assert_eq!(json["meta"]["command"], "check-boundaries");
    assert_eq!(json["meta"]["violation_count"], 0);
    assert!(json["meta"]["scanned_file_count"]
        .as_u64()
        .is_some_and(|count| count > 0));
    assert_eq!(json["meta"]["analyzed_domain_count"], 2);
}

#[test]
fn check_boundaries_warns_when_scan_and_domain_set_are_empty() {
    let root = create_temp_dir("empty-scan-warning");
    let init = run_boundra(&root, &["init", "--name", "empty-app"]);
    assert_eq!(init.status.code(), Some(0));

    let output = run_boundra(&root, &["check-boundaries"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("[WARNING] check-boundaries scanned no source files"));
    assert!(stdout.contains("[WARNING] check-boundaries analyzed no domains"));
    assert!(stdout.contains("check-boundaries: OK (no violations)"));
}

#[test]
fn check_boundaries_does_not_count_fully_ignored_domains_as_analyzed() {
    let root = create_temp_dir("ignored-domain-coverage");
    assert_eq!(
        run_boundra(&root, &["init", "--name", "ignored-domain-app"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["create-domain", "scrim"])
            .status
            .code(),
        Some(0)
    );
    fs::write(root.join("apps/main.ts"), "export {};\n").expect("failed to write app source");

    let config_path = root.join("boundra.config.json");
    let mut config: Value =
        serde_json::from_slice(&fs::read(&config_path).expect("failed to read config"))
            .expect("config should be JSON");
    config["checkBoundaries"]["ignore"]
        .as_array_mut()
        .expect("ignore should be an array")
        .push(Value::String("domains/**".to_string()));
    fs::write(
        &config_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&config).expect("failed to serialize config")
        ),
    )
    .expect("failed to update config");

    let json_output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&json_output);
    assert_eq!(json_output.status.code(), Some(0));
    assert_eq!(json["meta"]["scanned_file_count"], 1);
    assert_eq!(json["meta"]["analyzed_domain_count"], 0);

    let text_output = run_boundra(&root, &["check-boundaries"]);
    let stdout = String::from_utf8_lossy(&text_output.stdout);
    assert!(stdout.contains("[WARNING] check-boundaries analyzed no domains"));
    assert!(!stdout.contains("scanned no source files"));
}

#[test]
fn generated_shared_contract_is_valid_when_apps_path_is_workspace_root() {
    let root = create_temp_dir("root-app-generated-contract");
    assert_eq!(
        run_boundra(&root, &["init", "--name", "single-app"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["create-domain", "scrim"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(
            &root,
            &["generate", "query", "scrim/get-public-participation"],
        )
        .status
        .code(),
        Some(0)
    );

    let config_path = root.join("boundra.config.json");
    let mut config: Value =
        serde_json::from_slice(&fs::read(&config_path).expect("failed to read config"))
            .expect("config should be JSON");
    config["paths"]["apps"] = Value::String(".".to_string());
    fs::write(
        &config_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&config).expect("failed to serialize config")
        ),
    )
    .expect("failed to update config");

    let generated = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let generated_json = parse_json_stdout(&generated);
    assert_eq!(generated.status.code(), Some(0));
    assert_eq!(generated_json["meta"]["analyzed_domain_count"], 1);
    assert!(generated_json["meta"]["scanned_file_count"]
        .as_u64()
        .is_some_and(|count| count > 0));

    let contract_path = root.join("domains/scrim/shared/contracts/get-public-participation.ts");
    let contract = fs::read_to_string(&contract_path).expect("failed to read contract");
    fs::write(&contract_path, format!("{contract}import \"react\";\n"))
        .expect("failed to add blocked dependency");

    let blocked = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let blocked_json = parse_json_stdout(&blocked);
    assert_eq!(blocked.status.code(), Some(1));
    assert_eq!(blocked_json["violations"].as_array().map(Vec::len), Some(1));
    assert_eq!(blocked_json["violations"][0]["rule"], "BR-003");
    assert_eq!(blocked_json["violations"][0]["import"], "react");
}

#[test]
fn check_boundaries_applies_configured_br_003_capabilities_and_policy() {
    let root = create_temp_dir("configurable-br-003");
    assert_eq!(
        run_boundra(&root, &["init", "--name", "configurable-policy-app"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["create-domain", "auth"]).status.code(),
        Some(0)
    );

    fs::write(
        root.join("domains/auth/shared/public.ts"),
        "import \"drizzle-orm\";\nexport {};\n",
    )
    .expect("failed to write custom capability fixture");

    let config_path = root.join("boundra.config.json");
    let mut config: Value =
        serde_json::from_slice(&fs::read(&config_path).expect("failed to read config"))
            .expect("config should be JSON");
    config["checkBoundaries"]["capabilities"] = json!({
        "external": { "drizzle-orm": ["database"] }
    });
    fs::write(
        &config_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&config).expect("failed to serialize config")
        ),
    )
    .expect("failed to update config");

    let blocked = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let blocked_json = parse_json_stdout(&blocked);
    assert_eq!(blocked.status.code(), Some(1));
    assert_eq!(blocked_json["violations"][0]["rule"], "BR-003");
    assert_eq!(blocked_json["violations"][0]["import"], "drizzle-orm");

    config["checkBoundaries"]["policy"] = json!({
        "shared": { "denyCapabilities": ["ui", "runtime"] }
    });
    fs::write(
        &config_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&config).expect("failed to serialize config")
        ),
    )
    .expect("failed to relax shared policy");

    let allowed = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let allowed_json = parse_json_stdout(&allowed);
    assert_eq!(allowed.status.code(), Some(0));
    assert_eq!(allowed_json["violations"].as_array().map(Vec::len), Some(0));
}

#[test]
fn check_boundaries_accepts_root_option() {
    let root = create_fixture("root-option");
    let cwd = create_temp_dir("outside-root");
    let root_arg = root.to_string_lossy().to_string();

    fs::write(
        root.join("domains/order/client/use-order.ts"),
        "import { checkout } from '../server/checkout';\n",
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&cwd, &["check-boundaries", "--root", &root_arg]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(1));
    assert!(stdout.contains("[BOUNDARY_VIOLATION] BR-001"));
    assert!(stdout.contains("file: domains/order/client/use-order.ts"));
}

#[test]
fn check_boundaries_detects_multiline_import_violation() {
    let root = create_fixture("multiline-import");

    fs::write(
        root.join("domains/order/client/use-order.ts"),
        r#"import {
  checkout
} from '../server/checkout';
"#,
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["violations"][0]["rule"], "BR-001");
    assert_eq!(json["violations"][0]["line"], 1);
}

#[test]
fn check_boundaries_detects_dynamic_import_violation() {
    let root = create_fixture("dynamic-import");

    fs::write(
        root.join("domains/order/client/use-order.ts"),
        r#"export async function loadCheckout() {
  return import('../server/checkout');
}
"#,
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["violations"][0]["rule"], "BR-001");
    assert_eq!(json["violations"][0]["line"], 2);
}

#[test]
fn create_domain_scaffolds_domain_structure() {
    let root = create_temp_dir("create-domain");

    let output = run_boundra(&root, &["create-domain", "billing"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("create-domain: OK (billing)"));
    assert!(root.join("domains/billing/client/public.ts").exists());
    assert!(root.join("domains/billing/server/public.ts").exists());
    assert!(root.join("domains/billing/shared/public.ts").exists());
    assert!(root.join("domains/billing/mcp").is_dir());
    assert!(root.join("domains/billing/tests").is_dir());
    assert!(root.join("domains/billing/domain.json").exists());
}

#[test]
fn nested_domains_support_creation_generation_and_coverage() {
    let root = create_temp_dir("nested-domain-workflow");

    let create = run_boundra(
        &root,
        &["create-domain", "billing", "--path", "commerce/core"],
    );
    assert_eq!(create.status.code(), Some(0));
    assert_eq!(
        run_boundra(&root, &["create-domain", "profile"])
            .status
            .code(),
        Some(0)
    );

    let domain_root = root.join("domains/commerce/core/billing");
    assert!(domain_root.join("domain.json").exists());
    assert!(domain_root.join("shared/public.ts").exists());

    let generate = run_boundra(&root, &["generate", "route", "billing/create-invoice"]);
    assert_eq!(generate.status.code(), Some(0));
    assert!(domain_root
        .join("shared/contracts/create-invoice.ts")
        .exists());
    assert!(domain_root.join("server/routes/create-invoice.ts").exists());

    let check = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&check);
    assert_eq!(check.status.code(), Some(0));
    assert_eq!(json["meta"]["analyzed_domain_count"], 2);
}

#[test]
fn nested_domain_roots_drive_dependency_updates_and_boundary_checks() {
    let root = create_temp_dir("nested-domain-boundaries");
    assert_eq!(
        run_boundra(&root, &["create-domain", "order", "--path", "commerce"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["create-domain", "billing", "--path", "finance"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["add-dependency", "order/billing"])
            .status
            .code(),
        Some(0)
    );

    let order_manifest = fs::read_to_string(root.join("domains/commerce/order/domain.json"))
        .expect("failed to read nested order manifest");
    assert!(order_manifest.contains("\"billing\""));

    fs::write(
        root.join("domains/commerce/order/server/checkout.ts"),
        concat!(
            "import '../../billing/server/internal/charge';\n",
            "import '../../../finance/billing/server/internal/charge';\n",
        ),
    )
    .expect("failed to write nested source");
    fs::create_dir_all(root.join("domains/commerce/billing/server/internal"))
        .expect("failed to create misleading group path");
    fs::write(
        root.join("domains/commerce/billing/server/internal/charge.ts"),
        "export {};\n",
    )
    .expect("failed to write misleading target");
    fs::create_dir_all(root.join("domains/finance/billing/server/internal"))
        .expect("failed to create discovered internal directory");
    fs::write(
        root.join("domains/finance/billing/server/internal/charge.ts"),
        "export {};\n",
    )
    .expect("failed to write discovered internal target");

    let check = run_boundra(&root, &["check-boundaries"]);
    let stdout = String::from_utf8_lossy(&check.stdout);
    assert_eq!(check.status.code(), Some(1));
    assert!(stdout.contains("BR-004"));
    assert!(stdout.contains("../../../finance/billing/server/internal/charge"));
    assert!(!stdout.contains("import: ../../billing/server/internal/charge"));
}

#[cfg(unix)]
#[test]
fn create_domain_rejects_symlinked_nested_parent() {
    use std::os::unix::fs::symlink;

    let root = create_temp_dir("symlinked-domain-parent");
    let outside = create_temp_dir("symlinked-domain-parent-outside");
    fs::create_dir_all(root.join("domains")).expect("failed to create domains root");
    symlink(&outside, root.join("domains/commerce")).expect("failed to create parent symlink");

    let output = run_boundra(&root, &["create-domain", "billing", "--path", "commerce"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] DOMAIN-006"));
    assert!(!outside.join("billing").exists());
}

#[cfg(unix)]
#[test]
fn create_domain_uses_canonical_configured_domains_root() {
    use std::os::unix::fs::symlink;

    let root = create_temp_dir("symlinked-domains-root");
    let configured_target = create_temp_dir("symlinked-domains-root-target");
    symlink(&configured_target, root.join("domains")).expect("failed to link domains root");

    let output = run_boundra(&root, &["create-domain", "billing", "--path", "commerce"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(configured_target
        .join("commerce/billing/domain.json")
        .exists());
}

#[test]
fn nested_domain_internal_imports_use_discovered_roots() {
    let root = create_temp_dir("nested-domain-internal-import");
    assert_eq!(
        run_boundra(&root, &["create-domain", "order", "--path", "commerce"])
            .status
            .code(),
        Some(0)
    );
    fs::create_dir_all(root.join("apps/web/src")).expect("failed to create app source");
    fs::create_dir_all(root.join("domains/commerce/order/server/internal"))
        .expect("failed to create nested internal directory");
    fs::write(
        root.join("domains/commerce/order/server/internal/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write nested internal target");
    fs::write(
        root.join("apps/web/src/checkout.ts"),
        "import '../../../domains/commerce/order/server/internal/checkout';\n",
    )
    .expect("failed to write app source");

    let check = run_boundra(&root, &["check-boundaries"]);
    let stdout = String::from_utf8_lossy(&check.stdout);
    assert_eq!(check.status.code(), Some(1));
    assert!(stdout.contains("BR-005"));
}

#[test]
fn recursive_discovery_rejects_duplicate_names_deterministically() {
    let root = create_temp_dir("duplicate-nested-domain");
    assert_eq!(
        run_boundra(&root, &["create-domain", "order", "--path", "commerce"])
            .status
            .code(),
        Some(0)
    );
    let duplicate_root = root.join("domains/sales/order");
    fs::create_dir_all(duplicate_root.join("shared")).expect("failed to create duplicate domain");
    fs::write(duplicate_root.join("shared/public.ts"), "export {};\n")
        .expect("failed to write duplicate public API");
    fs::write(
        duplicate_root.join("domain.json"),
        r#"{
  "name": "order",
  "publicApi": { "client": [], "server": [], "shared": ["./shared/public.ts"] },
  "dependsOn": []
}
"#,
    )
    .expect("failed to write duplicate manifest");

    let check = run_boundra(&root, &["check-boundaries"]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert_eq!(check.status.code(), Some(2));
    assert!(stderr.contains("duplicate domain name 'order'"));
    assert!(stderr.contains("domains/commerce/order and domains/sales/order"));
}

#[test]
fn nested_discovery_honors_custom_manifest_filename() {
    let root = create_temp_dir("nested-custom-manifest");
    fs::write(
        root.join("boundra.config.json"),
        r#"{
  "domain": { "manifestFile": "boundra-domain.json" }
}
"#,
    )
    .expect("failed to write config");

    let create = run_boundra(&root, &["create-domain", "billing", "--path", "commerce"]);
    assert_eq!(create.status.code(), Some(0));
    assert!(root
        .join("domains/commerce/billing/boundra-domain.json")
        .exists());
    assert!(!root.join("domains/commerce/billing/domain.json").exists());
    assert_eq!(
        run_boundra(&root, &["check-boundaries"]).status.code(),
        Some(0)
    );
}

#[test]
fn create_domain_rejects_unsafe_nested_path() {
    let root = create_temp_dir("unsafe-nested-domain-path");
    let output = run_boundra(
        &root,
        &["create-domain", "billing", "--path", "commerce/../outside"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] DOMAIN-005"));
    assert!(!root.join("outside/billing").exists());
}

#[test]
fn create_domain_rejects_non_kebab_case_name() {
    let root = create_temp_dir("create-domain-invalid-name");

    let output = run_boundra(&root, &["create-domain", "Billing"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] DOMAIN-001"));
    assert!(stderr.contains("use a kebab-case name"));
}

#[test]
fn check_boundaries_uses_manifest_public_api() {
    let root = create_temp_dir("manifest-public-api");

    let create_output = run_boundra(&root, &["create-domain", "billing"]);
    assert_eq!(create_output.status.code(), Some(0));
    write_domain_manifest(&root, "order", "order", &["billing"]);

    fs::create_dir_all(root.join("domains/order/server")).expect("failed to create order server");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "import { billing } from '../../billing/server/public';\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("check-boundaries: OK (no violations)"));
}

#[test]
fn check_boundaries_rejects_manifest_name_mismatch() {
    let root = create_temp_dir("manifest-name-mismatch");
    write_domain_manifest(&root, "billing", "payments", &[]);

    let output = run_boundra(&root, &["check-boundaries"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("must match folder name"));
}

#[test]
fn check_boundaries_rejects_invalid_config_json() {
    let root = create_temp_dir("invalid-config-json");

    fs::create_dir_all(root.join("domains")).expect("failed to create domains root");
    fs::write(root.join("boundra.config.json"), "{ invalid json").expect("failed to write config");

    let output = run_boundra(&root, &["check-boundaries"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("invalid JSON in"));
    assert!(stderr.contains("boundra.config.json"));
}

#[test]
fn check_boundaries_rejects_unknown_domain_dependency() {
    let root = create_temp_dir("unknown-dependency");
    write_domain_manifest(&root, "billing", "billing", &["accounting"]);

    let output = run_boundra(&root, &["check-boundaries"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("depends on unknown domain"));
}

#[test]
fn check_boundaries_rejects_domain_dependency_cycles() {
    let root = create_temp_dir("dependency-cycle");
    write_domain_manifest(&root, "billing", "billing", &["order"]);
    write_domain_manifest(&root, "order", "order", &["billing"]);

    let output = run_boundra(&root, &["check-boundaries"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("domain dependency cycle detected"));
    assert!(stderr.contains("billing -> order -> billing"));
}

#[test]
fn check_boundaries_rejects_missing_public_api_file() {
    let root = create_temp_dir("missing-public-api");
    let domain_root = root.join("domains/billing");

    fs::create_dir_all(&domain_root).expect("failed to create domain root");
    fs::write(
        domain_root.join("domain.json"),
        r#"{
  "name": "billing",
  "publicApi": {
    "client": [],
    "server": ["./server/public.ts"],
    "shared": []
  },
  "dependsOn": []
}
"#,
    )
    .expect("failed to write domain manifest");

    let output = run_boundra(&root, &["check-boundaries"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("public API path does not exist"));
}

#[test]
fn check_boundaries_applies_config_ignore_paths() {
    let root = create_fixture("ignore-paths");

    fs::write(
        root.join("boundra.config.json"),
        r#"{
  "paths": {
    "domains": "domains"
  },
  "checkBoundaries": {
    "includeExtensions": ["ts", "tsx", "js", "jsx"],
    "ignore": ["domains/order/client/**"]
  }
}
"#,
    )
    .expect("failed to write config");
    fs::write(
        root.join("domains/order/client/use-order.ts"),
        "import { checkout } from '../server/checkout';\n",
    )
    .expect("failed to write ignored fixture file");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write server fixture file");

    let output = run_boundra(&root, &["check-boundaries"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("check-boundaries: OK (no violations)"));
}

#[test]
fn check_boundaries_ignores_framework_build_directories_by_default() {
    let root = create_fixture("default-framework-ignore");
    write_domain_manifest(&root, "order", "order", &[]);
    fs::create_dir_all(root.join("apps/web/.next")).expect("failed to create .next fixture");
    fs::create_dir_all(root.join("apps/web/.turbo")).expect("failed to create .turbo fixture");
    fs::create_dir_all(root.join("domains/order/server/internal"))
        .expect("failed to create internal fixture");

    for generated_dir in [".next", ".turbo"] {
        fs::write(
            root.join(format!("apps/web/{generated_dir}/generated.ts")),
            "import 'domains/order/server/internal/checkout';\n",
        )
        .expect("failed to write generated fixture");
    }
    fs::write(
        root.join("domains/order/server/internal/checkout.ts"),
        "export const checkout = true;\n",
    )
    .expect("failed to write internal fixture");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(json["status"], "passed");
}

#[test]
fn check_boundaries_accepts_equals_json_format() {
    let root = create_fixture("equals-json-output");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "import { stock } from '../../auth/server/internal';\n",
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/auth/shared/public.ts"),
        "export type LoginRequest = { email: string };\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries", "--format=json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["status"], "failed");
    assert_eq!(json["violations"][0]["rule"], "BR-004");
    assert_eq!(json["meta"]["command"], "check-boundaries");
    assert_eq!(json["meta"]["violation_count"], 1);
}

#[test]
fn check_boundaries_rejects_invalid_format() {
    let root = create_fixture("invalid-format");

    let output = run_boundra(&root, &["check-boundaries", "--format", "yaml"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("invalid --format value: yaml"));
}

#[test]
fn check_boundaries_resolves_tsconfig_path_aliases() {
    let root = create_fixture("path-aliases");

    fs::write(
        root.join("tsconfig.json"),
        r#"{
  "compilerOptions": {
    // TypeScript accepts JSONC in tsconfig files.
    "paths": {
      "@domains/*": ["domains/*"],
    },
  },
}
"#,
    )
    .expect("failed to write tsconfig");
    fs::write(
        root.join("domains/order/client/use-order.ts"),
        "import { checkout } from '@domains/order/server/checkout';\n",
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["violations"][0]["rule"], "BR-001");
}

#[test]
fn check_boundaries_resolves_package_import_aliases() {
    let root = create_temp_dir("package-import-aliases");
    assert_eq!(
        run_boundra(&root, &["create-domain", "order"])
            .status
            .code(),
        Some(0)
    );
    fs::create_dir_all(root.join("apps/web/src")).expect("failed to create app source");
    fs::create_dir_all(root.join("domains/order/server/internal"))
        .expect("failed to create internal domain path");
    fs::write(
        root.join("domains/order/server/internal/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write internal domain target");
    fs::write(
        root.join("package.json"),
        r###"{
  "imports": {
    "#order-internal": "./domains/order/server/internal/checkout.ts",
    "#domain/*.js": "./domains/*/server/internal/checkout.ts",
    "#conditional": { "default": "./domains/order/shared/public.ts" }
  }
}
"###,
    )
    .expect("failed to write package manifest");
    fs::write(
        root.join("apps/web/src/checkout.ts"),
        concat!(
            "import '#order-internal';\n",
            "import '#domain/order.js';\n",
            "import '#order-internal-extra';\n",
            "import '#conditional';\n",
        ),
    )
    .expect("failed to write aliased imports");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);
    let violations = json["violations"]
        .as_array()
        .expect("violations should be an array");

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(violations.len(), 2);
    assert!(violations
        .iter()
        .all(|violation| violation["rule"] == "BR-005"));
    assert!(violations
        .iter()
        .any(|violation| violation["import"] == "#order-internal"));
    assert!(violations
        .iter()
        .any(|violation| violation["import"] == "#domain/order.js"));
}

#[test]
fn check_boundaries_rejects_package_import_target_outside_workspace() {
    let root = create_temp_dir("package-import-outside-workspace");
    assert_eq!(
        run_boundra(&root, &["create-domain", "order"])
            .status
            .code(),
        Some(0)
    );
    fs::write(
        root.join("package.json"),
        r###"{
  "imports": {
    "#outside": "./../outside.ts"
  }
}
"###,
    )
    .expect("failed to write package manifest");

    let output = run_boundra(&root, &["check-boundaries"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("package import alias target must remain inside the workspace"));
}

#[test]
fn check_boundaries_resolves_extended_tsconfig_aliases() {
    let root = create_fixture("extended-path-aliases");
    fs::create_dir_all(root.join(".framework")).expect("failed to create framework config dir");
    fs::write(
        root.join(".framework/tsconfig.json"),
        r#"{
  "compilerOptions": {
    "baseUrl": "..",
    "paths": {
      "@domains/*": ["domains/*"]
    }
  }
}
"#,
    )
    .expect("failed to write parent tsconfig");
    fs::write(
        root.join("tsconfig.json"),
        r#"{
  "extends": "./.framework/tsconfig.json"
}
"#,
    )
    .expect("failed to write root tsconfig");
    fs::write(
        root.join("domains/order/client/use-order.ts"),
        "import { checkout } from '@domains/order/server/checkout';\n",
    )
    .expect("failed to write fixture file");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "export {};\n",
    )
    .expect("failed to write fixture file");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["violations"][0]["rule"], "BR-001");
}

#[test]
fn check_boundaries_scans_svelte_under_a_configured_domain_root() {
    let root = create_temp_dir("svelte-custom-domains");
    fs::create_dir_all(root.join("src/lib/domains/order/client"))
        .expect("failed to create custom client layer");
    fs::create_dir_all(root.join("src/lib/domains/order/server"))
        .expect("failed to create custom server layer");
    fs::write(
        root.join("boundra.config.json"),
        r#"{
  "paths": {
    "apps": "src/routes",
    "domains": "src/lib/domains",
    "packages": "src/lib/packages"
  }
}
"#,
    )
    .expect("failed to write Boundra config");
    fs::write(
        root.join("src/lib/domains/order/client/+page.svelte"),
        r#"<script lang="ts">
  import { checkout } from '../server/checkout';
</script>
"#,
    )
    .expect("failed to write Svelte fixture");
    fs::write(
        root.join("src/lib/domains/order/server/checkout.ts"),
        "export const checkout = true;\n",
    )
    .expect("failed to write server fixture");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["violations"][0]["rule"], "BR-001");
    assert_eq!(
        json["violations"][0]["file"],
        "src/lib/domains/order/client/+page.svelte"
    );
}

#[test]
fn check_boundaries_rejects_undeclared_domain_public_import() {
    let root = create_temp_dir("undeclared-domain-import");
    write_domain_manifest(&root, "billing", "billing", &[]);
    write_domain_manifest(&root, "order", "order", &[]);
    fs::create_dir_all(root.join("domains/order/server"))
        .expect("failed to create order server layer");
    fs::write(
        root.join("domains/order/server/checkout.ts"),
        "import '../../billing/shared/public';\n",
    )
    .expect("failed to write order import");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["violations"][0]["rule"], "BR-006");
    assert!(json["violations"][0]["suggestion"]
        .as_str()
        .is_some_and(|value| value.contains("add-dependency order/billing")));
}

#[test]
fn check_boundaries_rejects_non_jsonc_tsconfig_syntax() {
    let root = create_fixture("invalid-tsconfig-jsonc");
    fs::write(
        root.join("tsconfig.json"),
        "{'compilerOptions': {'paths': {}}}\n",
    )
    .expect("failed to write invalid tsconfig");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(json["errors"][0]["code"], "PROJECT-001");
    assert!(json["errors"][0]["message"]
        .as_str()
        .expect("error message should be a string")
        .contains("invalid JSONC"));
}

#[test]
fn check_boundaries_rejects_cyclic_tsconfig_extends() {
    let root = create_fixture("cyclic-tsconfig-extends");
    fs::write(
        root.join("tsconfig.json"),
        r#"{ "extends": "./tsconfig.base.json" }
"#,
    )
    .expect("failed to write root tsconfig");
    fs::write(
        root.join("tsconfig.base.json"),
        r#"{ "extends": "./tsconfig.json" }
"#,
    )
    .expect("failed to write base tsconfig");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(2));
    assert!(json["errors"][0]["message"]
        .as_str()
        .is_some_and(|value| value.contains("cyclic tsconfig extends chain")));
}

#[test]
fn check_boundaries_rejects_app_to_domain_internal_import() {
    let root = create_fixture("app-domain-internal");
    write_domain_manifest(&root, "order", "order", &[]);
    fs::create_dir_all(root.join("apps/web/src")).expect("failed to create app source");
    fs::create_dir_all(root.join("domains/order/server/internal"))
        .expect("failed to create order internal server path");
    fs::write(
        root.join("tsconfig.json"),
        r#"{
  "compilerOptions": {
    "paths": {
      "@domains/*": ["domains/*"]
    }
  }
}
"#,
    )
    .expect("failed to write tsconfig");
    fs::write(
        root.join("apps/web/src/checkout.ts"),
        "import { checkout } from '@domains/order/server/internal/checkout';\n",
    )
    .expect("failed to write app fixture");
    fs::write(
        root.join("domains/order/server/internal/checkout.ts"),
        "export const checkout = true;\n",
    )
    .expect("failed to write domain fixture");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json["violations"][0]["rule"], "BR-005");
    assert_eq!(json["violations"][0]["file"], "apps/web/src/checkout.ts");
}

#[test]
fn check_boundaries_allows_app_to_declared_domain_public_api() {
    let root = create_fixture("app-domain-public");
    write_domain_manifest(&root, "order", "order", &[]);
    fs::create_dir_all(root.join("apps/web/src")).expect("failed to create app source");
    fs::write(
        root.join("tsconfig.json"),
        r#"{
  "compilerOptions": {
    "paths": {
      "@domains/*": ["domains/*"]
    }
  }
}
"#,
    )
    .expect("failed to write tsconfig");
    fs::write(
        root.join("apps/web/src/main.ts"),
        "import '@domains/order/shared/public';\n",
    )
    .expect("failed to write app fixture");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(json["status"], "passed");
}

#[test]
fn generate_resource_scaffolds_crud_contracts_and_client_api() {
    let root = create_fixture("generate-resource");
    write_domain_manifest(&root, "order", "order", &[]);

    let output = run_boundra(&root, &["generate", "resource", "order/task"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("generate resource: OK (order/task)"));
    let contract = fs::read_to_string(root.join("domains/order/shared/contracts/task.ts"))
        .expect("resource contract should exist");
    let client = fs::read_to_string(root.join("domains/order/client/resources/task.ts"))
        .expect("resource client should exist");
    assert!(contract.contains("listTasksQuery"));
    assert!(contract.contains("createTaskMutation"));
    assert!(contract.contains("updateTaskMutation"));
    assert!(contract.contains("deleteTaskMutation"));
    assert!(client.contains("export const listTasks"));
    assert!(client.contains("BoundraCallOptions"));
    assert!(client.contains("client.query(listTasksQuery, {}, options)"));
    let client_public = fs::read_to_string(root.join("domains/order/client/public.ts"))
        .expect("client public API should exist");
    assert_eq!(
        client_public
            .matches("export * from \"./resources/task\";")
            .count(),
        1
    );

    let manifest =
        fs::read_to_string(root.join("domains/order/domain.json")).expect("manifest should exist");
    assert!(manifest.contains("./shared/contracts/task.ts"));
}

#[test]
fn graph_domains_outputs_json_dependency_graph() {
    let root = create_temp_dir("graph-json");
    write_domain_manifest(&root, "billing", "billing", &[]);
    write_domain_manifest(&root, "order", "order", &["billing"]);

    let output = run_boundra(&root, &["graph-domains", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(json["meta"]["command"], "graph-domains");
    assert_eq!(json["meta"]["domain_count"], 2);
    assert_eq!(json["meta"]["edge_count"], 1);
    assert_eq!(json["edges"][0]["from"], "order");
    assert_eq!(json["edges"][0]["to"], "billing");
}

#[test]
fn graph_domains_writes_output_file() {
    let root = create_temp_dir("graph-output");
    let output_path = root.join("artifacts/domain-graph.md");
    let output_arg = output_path.to_string_lossy().to_string();

    write_domain_manifest(&root, "billing", "billing", &[]);
    write_domain_manifest(&root, "order", "order", &["billing"]);

    let output = run_boundra(
        &root,
        &[
            "graph-domains",
            "--format",
            "mermaid",
            "--output",
            &output_arg,
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let graph = fs::read_to_string(output_path).expect("failed to read graph output");

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("graph-domains: OK"));
    assert!(graph.contains("graph TD"));
    assert!(graph.contains("order --> billing"));
}

#[test]
fn generate_route_scaffolds_contract_and_server_route() {
    let root = create_temp_dir("generate-route");

    let create_output = run_boundra(&root, &["create-domain", "billing"]);
    assert_eq!(create_output.status.code(), Some(0));

    let output = run_boundra(&root, &["generate", "route", "billing/create-invoice"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("generate route: OK (billing/create-invoice)"));
    assert!(root
        .join("domains/billing/shared/contracts/create-invoice.ts")
        .exists());
    assert!(root
        .join("domains/billing/server/routes/create-invoice.ts")
        .exists());

    let contract =
        fs::read_to_string(root.join("domains/billing/shared/contracts/create-invoice.ts"))
            .expect("failed to read generated route contract");
    assert!(contract.contains("from \"boundra\";"));
    assert!(contract.contains("defineRoute, type InferSchema"));
    assert!(contract.contains("import { z } from \"zod\";"));
    assert!(contract.contains("createInvoiceInputSchema = z.object({})"));
    assert!(contract.contains("export const createInvoiceRoute"));
    assert!(contract.contains("input: createInvoiceInputSchema"));

    let route = fs::read_to_string(root.join("domains/billing/server/routes/create-invoice.ts"))
        .expect("failed to read generated route implementation");
    assert!(route.contains("implementRoute"));
    assert!(route.contains("createInvoiceRoute"));

    let public_api = fs::read_to_string(root.join("domains/billing/shared/public.ts"))
        .expect("failed to read shared public API");
    assert!(public_api.contains("export * from \"./contracts/create-invoice\";"));

    let manifest = fs::read_to_string(root.join("domains/billing/domain.json"))
        .expect("failed to read domain manifest");
    let manifest_json: Value = serde_json::from_str(&manifest).expect("manifest should be JSON");
    assert!(manifest_json["publicApi"]["shared"]
        .as_array()
        .expect("shared public API should be an array")
        .iter()
        .any(|value| value.as_str() == Some("./shared/contracts/create-invoice.ts")));
}

#[test]
fn generate_query_and_mutation_scaffold_client_adapters() {
    let root = create_temp_dir("generate-client-adapters");

    let create_output = run_boundra(&root, &["create-domain", "billing"]);
    assert_eq!(create_output.status.code(), Some(0));
    fs::write(
        root.join("domains/billing/client/public.ts"),
        concat!(
            "export const existingClientApi = true;\n",
            "export * from './queries/list-invoices' // predeclared\n",
            "export * from \"./mutations/pay-invoice\" // predeclared\n",
        ),
    )
    .expect("failed to seed existing client public API");

    let query_output = run_boundra(&root, &["generate", "query", "billing/list-invoices"]);
    let mutation_output = run_boundra(&root, &["generate", "mutation", "billing/pay-invoice"]);

    assert_eq!(query_output.status.code(), Some(0));
    assert_eq!(mutation_output.status.code(), Some(0));
    assert!(root
        .join("domains/billing/client/queries/list-invoices.ts")
        .exists());
    assert!(root
        .join("domains/billing/client/mutations/pay-invoice.ts")
        .exists());
    assert!(root
        .join("domains/billing/shared/contracts/list-invoices.ts")
        .exists());
    assert!(root
        .join("domains/billing/shared/contracts/pay-invoice.ts")
        .exists());

    let query_contract =
        fs::read_to_string(root.join("domains/billing/shared/contracts/list-invoices.ts"))
            .expect("failed to read generated query contract");
    let mutation_contract =
        fs::read_to_string(root.join("domains/billing/shared/contracts/pay-invoice.ts"))
            .expect("failed to read generated mutation contract");

    assert!(query_contract.contains("defineQuery, type InferSchema"));
    assert!(query_contract.contains("from \"boundra\";"));
    assert!(query_contract.contains("listInvoicesInputSchema = z.object({})"));
    assert!(query_contract.contains("export const listInvoicesQuery"));
    assert!(mutation_contract.contains("defineMutation, type InferSchema"));
    assert!(mutation_contract.contains("from \"boundra\";"));
    assert!(mutation_contract.contains("payInvoiceResultSchema = z.object({})"));
    assert!(mutation_contract.contains("export const payInvoiceMutation"));

    let query_adapter =
        fs::read_to_string(root.join("domains/billing/client/queries/list-invoices.ts"))
            .expect("failed to read generated query adapter");
    let mutation_adapter =
        fs::read_to_string(root.join("domains/billing/client/mutations/pay-invoice.ts"))
            .expect("failed to read generated mutation adapter");
    assert!(query_adapter.contains("from \"boundra\";"));
    assert!(mutation_adapter.contains("from \"boundra\";"));
    assert!(query_adapter.contains("BoundraCallOptions"));
    assert!(mutation_adapter.contains("BoundraCallOptions"));
    assert!(query_adapter.contains("client.query(listInvoicesQuery, input, options)"));
    assert!(mutation_adapter.contains("client.mutation(payInvoiceMutation, input, options)"));

    let client_public = fs::read_to_string(root.join("domains/billing/client/public.ts"))
        .expect("failed to read client public API");
    assert!(client_public.contains("export const existingClientApi = true;"));
    assert_eq!(client_public.matches("./queries/list-invoices").count(), 1);
    assert_eq!(client_public.matches("./mutations/pay-invoice").count(), 1);

    let public_api = fs::read_to_string(root.join("domains/billing/shared/public.ts"))
        .expect("failed to read shared public API");
    assert!(public_api.contains("export * from \"./contracts/list-invoices\";"));
    assert!(public_api.contains("export * from \"./contracts/pay-invoice\";"));

    let manifest = fs::read_to_string(root.join("domains/billing/domain.json"))
        .expect("failed to read domain manifest");
    let manifest_json: Value = serde_json::from_str(&manifest).expect("manifest should be JSON");
    let shared = manifest_json["publicApi"]["shared"]
        .as_array()
        .expect("shared public API should be an array");

    assert!(shared
        .iter()
        .any(|value| value.as_str() == Some("./shared/contracts/list-invoices.ts")));
    assert!(shared
        .iter()
        .any(|value| value.as_str() == Some("./shared/contracts/pay-invoice.ts")));
}

#[test]
fn generate_rolls_back_when_client_public_api_cannot_be_updated() {
    let root = create_temp_dir("generate-client-public-rollback");
    assert_eq!(
        run_boundra(&root, &["create-domain", "billing"])
            .status
            .code(),
        Some(0)
    );
    let manifest_path = root.join("domains/billing/domain.json");
    let shared_public_path = root.join("domains/billing/shared/public.ts");
    let client_public_path = root.join("domains/billing/client/public.ts");
    let original_manifest = fs::read(&manifest_path).expect("failed to read manifest");
    let original_shared_public =
        fs::read(&shared_public_path).expect("failed to read shared public API");

    fs::remove_file(&client_public_path).expect("failed to remove client public file");
    fs::create_dir(&client_public_path).expect("failed to create conflicting directory");

    let failed = run_boundra(&root, &["generate", "query", "billing/list-invoices"]);
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert_eq!(failed.status.code(), Some(3));
    assert!(stderr.contains("[ERROR] GEN-004"));
    assert!(stderr.contains("file:"));
    assert!(stderr.contains("client/public.ts"));
    assert!(!root
        .join("domains/billing/shared/contracts/list-invoices.ts")
        .exists());
    assert!(!root
        .join("domains/billing/client/queries/list-invoices.ts")
        .exists());
    assert_eq!(
        fs::read(&manifest_path).expect("failed to reread manifest"),
        original_manifest
    );
    assert_eq!(
        fs::read(&shared_public_path).expect("failed to reread shared public API"),
        original_shared_public
    );

    fs::remove_dir(&client_public_path).expect("failed to remove conflicting directory");
    fs::write(&client_public_path, "export {};\n").expect("failed to restore client public API");
    let retried = run_boundra(&root, &["generate", "query", "billing/list-invoices"]);
    assert_eq!(retried.status.code(), Some(0));
}

#[test]
fn generate_rejects_unsafe_resource_paths_without_creating_files() {
    for resource in ["Order/task", "../task", "order/task/extra"] {
        let root = create_temp_dir("generate-invalid-resource");
        let output = run_boundra(&root, &["generate", "resource", resource]);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(output.status.code(), Some(2), "resource: {resource}");
        assert!(stderr.contains("[ERROR] CLI-001"), "resource: {resource}");
        assert!(!root.join("domains").exists(), "resource: {resource}");
    }
}

#[test]
fn generate_rejects_unknown_domain() {
    let root = create_temp_dir("generate-unknown-domain");

    fs::create_dir_all(root.join("domains")).expect("failed to create domains root");

    let output = run_boundra(&root, &["generate", "query", "billing/invoices"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] DOMAIN-004"));
    assert!(stderr.contains("unknown domain 'billing'"));
    assert!(stderr.contains("boundra create-domain billing"));
}

#[test]
fn generate_conflict_does_not_leave_partial_contract() {
    let root = create_temp_dir("generate-conflict");
    assert_eq!(
        run_boundra(&root, &["create-domain", "billing"])
            .status
            .code(),
        Some(0)
    );
    let adapter_path = root.join("domains/billing/client/queries/list-invoices.ts");
    fs::create_dir_all(adapter_path.parent().expect("adapter should have a parent"))
        .expect("failed to create adapter directory");
    fs::write(&adapter_path, "export {};\n").expect("failed to write conflicting adapter");

    let output = run_boundra(&root, &["generate", "query", "billing/list-invoices"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] GEN-001"));
    assert!(stderr.contains("never overwrites"));
    assert!(!root
        .join("domains/billing/shared/contracts/list-invoices.ts")
        .exists());

    let public_api = fs::read_to_string(root.join("domains/billing/shared/public.ts"))
        .expect("failed to read shared public API");
    assert_eq!(public_api, "export {};\n");
}

#[test]
fn add_dependency_updates_manifest_idempotently() {
    let root = create_temp_dir("add-dependency");
    assert_eq!(
        run_boundra(&root, &["create-domain", "billing"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["create-domain", "order"])
            .status
            .code(),
        Some(0)
    );

    let manifest_path = root.join("domains/billing/domain.json");
    let original = fs::read(&manifest_path).unwrap();
    let preview = run_boundra(&root, &["add-dependency", "billing/order", "--dry-run"]);
    assert!(preview.status.success());
    let plan = String::from_utf8(preview.stdout).unwrap();
    assert!(plan.contains("before dependsOn: []"));
    assert!(plan.contains(r#"after dependsOn:  ["order"]"#));
    assert_eq!(fs::read(&manifest_path).unwrap(), original);

    let first = run_boundra(&root, &["add-dependency", "billing/order"]);
    let second = run_boundra(&root, &["add-dependency", "billing/order"]);
    let second_stdout = String::from_utf8_lossy(&second.stdout);

    assert_eq!(first.status.code(), Some(0));
    assert_eq!(second.status.code(), Some(0));
    assert!(second_stdout.contains("already declared"));

    let manifest = fs::read_to_string(root.join("domains/billing/domain.json"))
        .expect("failed to read billing manifest");
    let manifest_json: Value = serde_json::from_str(&manifest).expect("manifest should be JSON");
    assert_eq!(manifest_json["dependsOn"], serde_json::json!(["order"]));
}

#[test]
fn add_dependency_rejects_self_dependency() {
    let root = create_temp_dir("self-dependency");
    assert_eq!(
        run_boundra(&root, &["create-domain", "billing"])
            .status
            .code(),
        Some(0)
    );

    let output = run_boundra(&root, &["add-dependency", "billing/billing"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] DEPENDENCY-001"));
    assert!(stderr.contains("cannot depend on itself"));
}

#[test]
fn add_dependency_rejects_an_edge_that_would_create_a_cycle() {
    let root = create_temp_dir("add-dependency-cycle");
    assert_eq!(
        run_boundra(&root, &["create-domain", "billing"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["create-domain", "order"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_boundra(&root, &["add-dependency", "order/billing"])
            .status
            .code(),
        Some(0)
    );

    let preview = run_boundra(&root, &["add-dependency", "billing/order", "--dry-run"]);
    assert_eq!(preview.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&preview.stderr).contains("DEPENDENCY-003"));

    let output = run_boundra(&root, &["add-dependency", "billing/order"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("[ERROR] DEPENDENCY-003"));
    assert!(stderr.contains("billing -> order -> billing"));

    let manifest = fs::read_to_string(root.join("domains/billing/domain.json"))
        .expect("failed to read billing manifest");
    let manifest_json: Value = serde_json::from_str(&manifest).expect("manifest should be JSON");
    assert_eq!(manifest_json["dependsOn"], serde_json::json!([]));
}

#[test]
fn check_boundaries_keeps_project_errors_machine_readable() {
    let root = create_temp_dir("json-project-error");
    fs::create_dir_all(root.join("domains")).expect("failed to create domains root");
    fs::write(root.join("boundra.config.json"), "{ invalid json")
        .expect("failed to write invalid config");

    let output = run_boundra(&root, &["check-boundaries", "--format", "json"]);
    let json = parse_json_stdout(&output);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(json["status"], "error");
    assert_eq!(json["errors"][0]["code"], "PROJECT-001");
    assert!(json["errors"][0]["suggestion"]
        .as_str()
        .is_some_and(|value| value.contains("fix the reported config")));
    assert_eq!(json["meta"]["command"], "check-boundaries");
}

#[test]
fn ci_template_prints_a_workflow_without_writing_files() {
    let root = create_temp_dir("ci-template");
    let output = run_boundra(&root, &["ci-template"]);
    assert!(output.status.success());
    let workflow = String::from_utf8(output.stdout).unwrap();
    assert!(workflow.contains("pnpm install --frozen-lockfile"));
    assert!(workflow.contains("check-boundaries --format github --min-domains 1"));
    assert!(fs::read_dir(&root).unwrap().next().is_none());
    assert_eq!(
        run_boundra(&root, &["ci-template", "--apply"])
            .status
            .code(),
        Some(2)
    );
}
