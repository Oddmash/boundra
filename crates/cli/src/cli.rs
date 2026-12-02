use crate::commands;
use crate::output::{
    print_error, print_error_json, print_github_error, print_sarif_error, CliDiagnostic,
};
use crate::parsing::{parse_command, Command};

pub fn run(args: &[String]) -> i32 {
    if let [command, flag] = args {
        if matches!(flag.as_str(), "--help" | "-h") {
            if let Some(usage) = HELP_COMMANDS
                .iter()
                .find(|usage| usage.split_whitespace().next() == Some(command.as_str()))
            {
                println!("Usage: boundra {usage}");
                if command == "audit" {
                    println!("\n--dependency-plan previews declarations in text or JSON. Use it separately from --file-cycles. Review the plan before applying it.");
                    println!("--apply updates domain manifests under an exclusive workspace lock. It stops if any edge needs manual review or the original access controls cannot be preserved.");
                }
                return 0;
            }
        }
    }
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(err) => {
            let command = args.first().map(String::as_str).unwrap_or("boundra");
            let diagnostic = CliDiagnostic::new(
                "CLI-001",
                err,
                "run 'boundra --help' to see valid commands and options",
            )
            .with_context("command", command);
            if command == "check-boundaries" && requests_format(args, "sarif") {
                print_sarif_error(&diagnostic);
            } else if command == "check-boundaries" && requests_format(args, "github") {
                print_github_error(&diagnostic);
            } else if requests_format(args, "json") {
                print_error_json(command, &diagnostic);
            } else {
                print_error(&diagnostic);
            }
            return 2;
        }
    };

    match command {
        Command::AddDependency(options) => commands::add_dependency::run(&options),
        Command::Audit(options) => commands::audit::run(&options),
        Command::Query(options) => commands::audit::query::run(&options),
        Command::Baseline(options) => commands::baseline::run(&options),
        Command::Changed(options) => commands::changed::run(&options),
        Command::CiTemplate => {
            print!("{}", include_str!("commands/github-ci-template.yml"));
            0
        }
        Command::Completions(shell) => commands::completions::run(shell),
        Command::CheckBoundaries(options) => commands::check_boundaries::run(&options),
        Command::CreateDomain(options) => commands::create_domain::run(&options),
        Command::GraphDomains(options) => commands::graph_domains::run(&options),
        Command::Generate(options) => commands::generate::run(&options),
        Command::Init(options) => commands::init::run(&options),
        Command::Migrate(options) => commands::migrate::run(&options),
        Command::Doctor(options) => commands::doctor::run(&options),
        Command::Explain(options) => commands::explain::run(&options),
        Command::Impact(options) => commands::impact::run(&options),
        Command::Watch(options) => commands::watch::run(&options),
        Command::Mcp(root) => commands::mcp::run(&root),
        Command::Help => {
            print_help();
            0
        }
        Command::Version => {
            println!("boundra {}", env!("CARGO_PKG_VERSION"));
            0
        }
    }
}

fn requests_format(args: &[String], format: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == "--format" && pair[1] == format)
        || args
            .iter()
            .any(|arg| arg.strip_prefix("--format=") == Some(format))
}

pub(crate) const HELP_COMMANDS: &[&str] = &[
    "add-dependency <domain>/<dependency> [--root <path>] [--dry-run]",
    "ci-template",
    "check-changed --base <ref> [--root <path>] [--format text|json]",
    "audit [--root <path>] [--format text|json|html] [--file-cycles | --dependency-plan [--apply]]",
    "stats [--root <path>] [--format text|json]",
    "why <from> <to> [--root <path>] [--format text|json]",
    "diff <before-audit.json> <after-audit.json> [--format text|json]",
    "baseline create|check [--root <path>] [--baseline <path>] [--format text|json]",
    "check-boundaries [--root <path>] [--format text|json|github|sarif] [--min-domains <n>]",
    "doctor [--root <path>] [--format text|json]",
    "explain <rule> [--format text|json]",
    "impact <domain> [--root <path>] [--format text|json]",
    "watch [--root <path>] [--format text|json] [--interval-ms <n>] [--min-domains <n>] [--once]",
    "create-domain <name> [--path <parent-path>] [--root <path>]",
    "init [--root <path>] [--name <kebab-case>]",
    "migrate [--root <path>] [--from <relative-path>] [--format text|json]",
    "graph-domains [--root <path>] [--format mermaid|dot|json|html] [--output <path>]",
    "generate route|query|mutation|resource <domain>/<name> [--root <path>]",
    "completions bash|zsh|fish",
    "mcp --root <path>",
    "help",
    "--help",
    "--version",
];

fn print_help() {
    println!("Boundra CLI\n\nUsage:");
    for command in HELP_COMMANDS {
        println!("  boundra {command}");
    }
}
