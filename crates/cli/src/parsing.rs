use std::path::PathBuf;

use crate::commands::add_dependency::AddDependencyOptions;
use crate::commands::audit::query::{Query, QueryOptions};
use crate::commands::audit::{AuditFormat, AuditOptions};
use crate::commands::baseline::{BaselineAction, BaselineOptions};
use crate::commands::changed::ChangedOptions;
use crate::commands::check_boundaries::CheckBoundariesOptions;
use crate::commands::create_domain::CreateDomainOptions;
use crate::commands::doctor::DoctorOptions;
use crate::commands::explain::ExplainOptions;
use crate::commands::generate::{GenerateKind, GenerateOptions};
use crate::commands::graph_domains::{GraphDomainsOptions, GraphFormat};
use crate::commands::impact::ImpactOptions;
use crate::commands::init::InitOptions;
use crate::commands::migrate::MigrateOptions;
use crate::commands::watch::WatchOptions;
use crate::output::{BoundaryFormat, OutputFormat};
use crate::util::is_kebab_case;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    AddDependency(AddDependencyOptions),
    Audit(AuditOptions),
    Query(QueryOptions),
    Baseline(BaselineOptions),
    Changed(ChangedOptions),
    CiTemplate,
    CheckBoundaries(CheckBoundariesOptions),
    CreateDomain(CreateDomainOptions),
    GraphDomains(GraphDomainsOptions),
    Generate(GenerateOptions),
    Init(InitOptions),
    Migrate(MigrateOptions),
    Doctor(DoctorOptions),
    Explain(ExplainOptions),
    Impact(ImpactOptions),
    Watch(WatchOptions),
    Mcp(PathBuf),
    Completions(crate::commands::completions::Shell),
    Help,
    Version,
}

pub(crate) fn parse_command(args: &[String]) -> Result<Command, String> {
    let Some(command) = args.first() else {
        return Err("missing command".to_string());
    };

    match command.as_str() {
        "add-dependency" => {
            let options = parse_add_dependency_options(&args[1..])?;
            Ok(Command::AddDependency(options))
        }
        "check-boundaries" => {
            let options = parse_check_boundaries_options(&args[1..])?;
            Ok(Command::CheckBoundaries(options))
        }
        "create-domain" => {
            let options = parse_create_domain_options(&args[1..])?;
            Ok(Command::CreateDomain(options))
        }
        "graph-domains" => {
            let options = parse_graph_domains_options(&args[1..])?;
            Ok(Command::GraphDomains(options))
        }
        "generate" => {
            let options = parse_generate_options(&args[1..])?;
            Ok(Command::Generate(options))
        }
        "init" => Ok(Command::Init(parse_init_options(&args[1..])?)),
        "audit" => Ok(Command::Audit(parse_audit_options(&args[1..])?)),
        "stats" | "why" | "diff" => parse_query_options(command, &args[1..]).map(Command::Query),
        "doctor" => Ok(Command::Doctor(parse_doctor_options(&args[1..])?)),
        "explain" => Ok(Command::Explain(parse_explain_options(&args[1..])?)),
        "impact" => Ok(Command::Impact(parse_impact_options(&args[1..])?)),
        "watch" => Ok(Command::Watch(parse_watch_options(&args[1..])?)),
        "baseline" => Ok(Command::Baseline(parse_baseline_options(&args[1..])?)),
        "migrate" => Ok(Command::Migrate(parse_migrate_options(&args[1..])?)),
        "check-changed" => Ok(Command::Changed(parse_changed_options(&args[1..])?)),
        "mcp" => match &args[1..] {
            [flag, root] if flag == "--root" && !root.is_empty() => Ok(Command::Mcp(root.into())),
            _ => Err("mcp requires --root <workspace-path>".into()),
        },
        "ci-template" if args.len() == 1 => Ok(Command::CiTemplate),
        "ci-template" => Err("ci-template does not accept options".into()),
        "completions" => match &args[1..] {
            [shell] => crate::commands::completions::Shell::parse(shell).map(Command::Completions),
            _ => Err("completions requires exactly one shell: bash, zsh or fish".into()),
        },
        "help" | "--help" | "-h" => Ok(Command::Help),
        "--version" | "-V" => Ok(Command::Version),
        _ => Err(format!("unknown command: {command}")),
    }
}

fn parse_query_options(command: &str, args: &[String]) -> Result<QueryOptions, String> {
    let mut format = OutputFormat::Text;
    let mut root = PathBuf::from(".");
    let mut operands = Vec::new();
    let mut arguments = args.iter().map(String::as_str);
    while let Some(argument) = arguments.next() {
        if !argument.starts_with('-') {
            operands.push(argument);
            continue;
        }
        let (flag, inline) = argument
            .split_once('=')
            .map_or((argument, None), |(flag, value)| (flag, Some(value)));
        if flag != "--format" && (flag != "--root" || command == "diff") {
            return Err(format!("unknown option: {flag}"));
        }
        let value = inline
            .or_else(|| arguments.next())
            .filter(|value| !value.is_empty() && !value.starts_with("--"))
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag {
            "--root" => root = value.into(),
            _ => format = parse_output_format(value)?,
        }
    }
    let query = match (command, operands.as_slice()) {
        ("stats", []) => Query::Stats { root },
        ("why", [from, to]) if is_kebab_case(from) && is_kebab_case(to) && from != to => {
            Query::Why {
                root,
                from: (*from).into(),
                to: (*to).into(),
            }
        }
        ("diff", [before, after]) if !before.is_empty() && !after.is_empty() => Query::Diff {
            before: (*before).into(),
            after: (*after).into(),
        },
        ("stats", _) => return Err("stats does not accept positional arguments".into()),
        ("why", _) => return Err("why requires two distinct kebab-case domain names".into()),
        _ => return Err("diff requires before and after audit JSON snapshot paths".into()),
    };
    Ok(QueryOptions { query, format })
}

fn parse_audit_options(args: &[String]) -> Result<AuditOptions, String> {
    let mut options = AuditOptions {
        file_cycles: false,
        dependency_plan: false,
        apply_dependency_plan: false,
        root: PathBuf::from("."),
        format: AuditFormat::Text,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        if argument == "--apply" {
            options.apply_dependency_plan = true;
            index += 1;
            continue;
        }
        if argument == "--dependency-plan" {
            options.dependency_plan = true;
            index += 1;
            continue;
        }
        if argument == "--file-cycles" {
            options.file_cycles = true;
            index += 1;
            continue;
        }
        let (key, value) = match argument.split_once('=') {
            Some(pair) => pair,
            None => {
                if !matches!(argument.as_str(), "--root" | "--format") {
                    return Err(format!("unknown option: {argument}"));
                }
                index += 1;
                (
                    argument.as_str(),
                    args.get(index)
                        .map(String::as_str)
                        .ok_or_else(|| format!("missing value for {argument}"))?,
                )
            }
        };
        if value.is_empty() || value.starts_with("--") {
            return Err(format!("missing value for {key}"));
        }
        match key {
            "--root" => options.root = PathBuf::from(value),
            "--format" => {
                options.format = match value {
                    "html" => AuditFormat::Html,
                    _ => match parse_output_format(value)? {
                        OutputFormat::Text => AuditFormat::Text,
                        OutputFormat::Json => AuditFormat::Json,
                    },
                };
            }
            _ => return Err(format!("unknown option: {key}")),
        }
        index += 1;
    }
    if options.file_cycles && options.dependency_plan {
        return Err("--file-cycles and --dependency-plan are mutually exclusive".into());
    }
    if options.dependency_plan && options.format == AuditFormat::Html {
        return Err("--dependency-plan supports text and JSON formats".into());
    }
    if options.apply_dependency_plan && !options.dependency_plan {
        return Err("--apply requires --dependency-plan".into());
    }
    Ok(options)
}

fn parse_doctor_options(args: &[String]) -> Result<DoctorOptions, String> {
    let mut options = DoctorOptions {
        root: None,
        format: OutputFormat::Text,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        let (key, value) = match argument.split_once('=') {
            Some(pair) => pair,
            None => {
                if !matches!(argument.as_str(), "--root" | "--format") {
                    return Err(format!("unknown option: {argument}"));
                }
                index += 1;
                (
                    argument.as_str(),
                    args.get(index)
                        .map(String::as_str)
                        .ok_or_else(|| format!("missing value for {argument}"))?,
                )
            }
        };
        if value.is_empty() || value.starts_with("--") {
            return Err(format!("missing value for {key}"));
        }
        match key {
            "--root" => options.root = Some(PathBuf::from(value)),
            "--format" => options.format = parse_output_format(value)?,
            _ => return Err(format!("unknown option: {key}")),
        }
        index += 1;
    }
    Ok(options)
}

fn parse_impact_options(args: &[String]) -> Result<ImpactOptions, String> {
    let domain = args
        .first()
        .filter(|name| is_kebab_case(name))
        .ok_or("expected a kebab-case domain name")?
        .clone();
    let mut options = ImpactOptions {
        domain,
        root: PathBuf::from("."),
        format: OutputFormat::Text,
    };
    let mut index = 1;
    while index < args.len() {
        let arg = &args[index];
        let (key, value) = if let Some((key, value)) = arg.split_once('=') {
            (key, value)
        } else {
            if arg != "--root" && arg != "--format" {
                return Err(format!("unknown option: {arg}"));
            }
            index += 1;
            (
                arg.as_str(),
                args.get(index)
                    .map(String::as_str)
                    .ok_or_else(|| format!("missing value for {arg}"))?,
            )
        };
        if value.is_empty() || value.starts_with("--") {
            return Err(format!("missing value for {key}"));
        }
        match key {
            "--root" => options.root = PathBuf::from(value),
            "--format" => options.format = parse_output_format(value)?,
            _ => return Err(format!("unknown option: {key}")),
        }
        index += 1;
    }
    Ok(options)
}

fn parse_watch_options(args: &[String]) -> Result<WatchOptions, String> {
    let mut options = WatchOptions {
        root: PathBuf::from("."),
        format: OutputFormat::Text,
        interval_ms: 1500,
        once: false,
        min_domains: None,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        if argument == "--once" {
            options.once = true;
            index += 1;
            continue;
        }
        let (key, value) = if let Some(pair) = argument.split_once('=') {
            pair
        } else {
            if !matches!(
                argument.as_str(),
                "--root" | "--format" | "--interval-ms" | "--min-domains"
            ) {
                return Err(format!("unknown option: {argument}"));
            }
            index += 1;
            (
                argument.as_str(),
                args.get(index)
                    .map(String::as_str)
                    .ok_or_else(|| format!("missing value for {argument}"))?,
            )
        };
        if value.is_empty() || value.starts_with("--") {
            return Err(format!("missing value for {key}"));
        }
        match key {
            "--root" => options.root = PathBuf::from(value),
            "--format" => options.format = parse_output_format(value)?,
            "--interval-ms" => {
                options.interval_ms = value
                    .parse::<u64>()
                    .ok()
                    .filter(|interval| *interval >= 250)
                    .ok_or("--interval-ms must be an integer of at least 250")?
            }
            "--min-domains" => options.min_domains = Some(parse_min_domains(value)?),
            _ => return Err(format!("unknown option: {key}")),
        }
        index += 1;
    }
    Ok(options)
}

fn parse_explain_options(args: &[String]) -> Result<ExplainOptions, String> {
    let rule = args
        .first()
        .filter(|value| !value.starts_with('-') && !value.is_empty())
        .ok_or("expected a boundary rule code")?
        .clone();
    let format = match &args[1..] {
        [] => OutputFormat::Text,
        [option, value] if option == "--format" => parse_output_format(value)?,
        [option] if option.starts_with("--format=") => parse_output_format(&option[9..])?,
        _ => return Err("expected --format text|json after the rule code".to_string()),
    };
    Ok(ExplainOptions { rule, format })
}

fn parse_changed_options(args: &[String]) -> Result<ChangedOptions, String> {
    let mut root = PathBuf::from(".");
    let mut base = None;
    let mut format = OutputFormat::Text;
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        let (key, value) = match argument.split_once('=') {
            Some(pair) => pair,
            None => {
                if !matches!(argument.as_str(), "--root" | "--base" | "--format") {
                    return Err(format!("unknown option: {argument}"));
                }
                index += 1;
                (
                    argument.as_str(),
                    args.get(index)
                        .map(String::as_str)
                        .ok_or_else(|| format!("missing value for {argument}"))?,
                )
            }
        };
        if value.is_empty() || value.starts_with('-') {
            return Err(format!("invalid value for {key}"));
        }
        match key {
            "--root" => root = PathBuf::from(value),
            "--base" => base = Some(value.to_string()),
            "--format" => format = parse_output_format(value)?,
            _ => return Err(format!("unknown option: {key}")),
        }
        index += 1;
    }
    Ok(ChangedOptions {
        root,
        base: base.ok_or("check-changed requires --base <ref>")?,
        format,
    })
}

fn parse_migrate_options(args: &[String]) -> Result<MigrateOptions, String> {
    let mut options = MigrateOptions {
        root: PathBuf::from("."),
        from: None,
        format: OutputFormat::Text,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        let (key, value) = match argument.split_once('=') {
            Some(pair) => pair,
            None => {
                if !matches!(argument.as_str(), "--root" | "--from" | "--format") {
                    return Err(format!("unknown option: {argument}"));
                }
                index += 1;
                (
                    argument.as_str(),
                    args.get(index)
                        .map(String::as_str)
                        .ok_or_else(|| format!("missing value for {argument}"))?,
                )
            }
        };
        if value.is_empty() || value.starts_with("--") {
            return Err(format!("missing value for {key}"));
        }
        match key {
            "--root" => options.root = PathBuf::from(value),
            "--from" => options.from = Some(PathBuf::from(value)),
            "--format" => options.format = parse_output_format(value)?,
            _ => return Err(format!("unknown option: {key}")),
        }
        index += 1;
    }
    Ok(options)
}

fn parse_baseline_options(args: &[String]) -> Result<BaselineOptions, String> {
    let action = match args.first().map(String::as_str) {
        Some("create") => BaselineAction::Create,
        Some("check") => BaselineAction::Check,
        _ => return Err("expected baseline create or check".to_string()),
    };
    let mut options = BaselineOptions {
        action,
        root: PathBuf::from("."),
        baseline: None,
        format: if action == BaselineAction::Create {
            OutputFormat::Json
        } else {
            OutputFormat::Text
        },
    };
    let mut index = 1;
    while index < args.len() {
        let arg = &args[index];
        let (key, value) = match arg.split_once('=') {
            Some(pair) => pair,
            None => {
                if !matches!(arg.as_str(), "--root" | "--baseline" | "--format") {
                    return Err(format!("unknown option: {arg}"));
                }
                index += 1;
                (
                    arg.as_str(),
                    args.get(index)
                        .map(String::as_str)
                        .ok_or_else(|| format!("missing value for {arg}"))?,
                )
            }
        };
        if value.is_empty() || value.starts_with("--") {
            return Err(format!("missing value for {key}"));
        }
        match key {
            "--root" => options.root = PathBuf::from(value),
            "--baseline" => options.baseline = Some(PathBuf::from(value)),
            "--format" => options.format = parse_output_format(value)?,
            _ => return Err(format!("unknown option: {key}")),
        }
        index += 1;
    }
    match action {
        BaselineAction::Create
            if options.baseline.is_some() || options.format != OutputFormat::Json =>
        {
            return Err(
                "baseline create emits JSON to stdout; redirect it to the intended file".into(),
            )
        }
        BaselineAction::Check if options.baseline.is_none() => {
            return Err("baseline check requires --baseline <path>".into())
        }
        _ => {}
    }
    Ok(options)
}

fn parse_init_options(args: &[String]) -> Result<InitOptions, String> {
    let mut options = InitOptions {
        name: None,
        root: PathBuf::from("."),
    };
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];
        if arg == "--root" || arg == "--name" {
            let Some(value) = args.get(index + 1) else {
                return Err(format!("missing value for {arg}"));
            };
            if arg == "--root" {
                options.root = PathBuf::from(value);
            } else {
                options.name = Some(value.clone());
            }
            index += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--root=") {
            options.root = PathBuf::from(value);
            index += 1;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--name=") {
            options.name = Some(value.to_string());
            index += 1;
            continue;
        }
        return Err(format!("unknown option: {arg}"));
    }

    Ok(options)
}

fn parse_add_dependency_options(args: &[String]) -> Result<AddDependencyOptions, String> {
    let Some(resource) = args.first() else {
        return Err("missing dependency resource".to_string());
    };
    let (domain, dependency) = parse_dependency_resource(resource)?;
    let mut options = AddDependencyOptions {
        domain,
        dependency,
        root: PathBuf::from("."),
        dry_run: false,
    };
    let mut index = 1;

    while index < args.len() {
        let arg = &args[index];
        if arg == "--dry-run" {
            options.dry_run = true;
            index += 1;
            continue;
        }
        if arg == "--root" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --root".to_string());
            };
            options.root = PathBuf::from(value);
            index += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--root=") {
            options.root = PathBuf::from(value);
            index += 1;
            continue;
        }
        return Err(format!("unknown option: {arg}"));
    }

    Ok(options)
}

fn parse_check_boundaries_options(args: &[String]) -> Result<CheckBoundariesOptions, String> {
    let mut options = CheckBoundariesOptions {
        format: BoundaryFormat::Text,
        root: PathBuf::from("."),
        min_domains: None,
    };
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];

        if arg == "--min-domains" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --min-domains".to_string());
            };
            options.min_domains = Some(parse_min_domains(value)?);
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--min-domains=") {
            options.min_domains = Some(parse_min_domains(value)?);
            index += 1;
            continue;
        }

        if arg == "--format" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --format".to_string());
            };
            options.format = parse_boundary_format(value)?;
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--format=") {
            options.format = parse_boundary_format(value)?;
            index += 1;
            continue;
        }

        if arg == "--root" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --root".to_string());
            };
            options.root = PathBuf::from(value);
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--root=") {
            options.root = PathBuf::from(value);
            index += 1;
            continue;
        }

        return Err(format!("unknown option: {arg}"));
    }

    Ok(options)
}

fn parse_min_domains(value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(count) if count > 0 => Ok(count),
        _ => Err(format!(
            "invalid --min-domains value: {value}; expected a positive integer"
        )),
    }
}

fn parse_create_domain_options(args: &[String]) -> Result<CreateDomainOptions, String> {
    let Some(name) = args.first() else {
        return Err("missing domain name".to_string());
    };

    if name.starts_with('-') {
        return Err("missing domain name".to_string());
    }

    let mut options = CreateDomainOptions {
        name: name.clone(),
        path: None,
        root: PathBuf::from("."),
    };
    let mut index = 1;

    while index < args.len() {
        let arg = &args[index];

        if arg == "--root" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --root".to_string());
            };
            options.root = PathBuf::from(value);
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--root=") {
            options.root = PathBuf::from(value);
            index += 1;
            continue;
        }

        if arg == "--path" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --path".to_string());
            };
            options.path = Some(PathBuf::from(value));
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--path=") {
            options.path = Some(PathBuf::from(value));
            index += 1;
            continue;
        }

        return Err(format!("unknown option: {arg}"));
    }

    Ok(options)
}

fn parse_graph_domains_options(args: &[String]) -> Result<GraphDomainsOptions, String> {
    let mut options = GraphDomainsOptions {
        format: GraphFormat::Mermaid,
        output: None,
        root: PathBuf::from("."),
    };
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];

        if arg == "--format" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --format".to_string());
            };
            options.format = parse_graph_format(value)?;
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--format=") {
            options.format = parse_graph_format(value)?;
            index += 1;
            continue;
        }

        if arg == "--output" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --output".to_string());
            };
            options.output = Some(PathBuf::from(value));
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--output=") {
            options.output = Some(PathBuf::from(value));
            index += 1;
            continue;
        }

        if arg == "--root" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --root".to_string());
            };
            options.root = PathBuf::from(value);
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--root=") {
            options.root = PathBuf::from(value);
            index += 1;
            continue;
        }

        return Err(format!("unknown option: {arg}"));
    }

    Ok(options)
}

fn parse_generate_options(args: &[String]) -> Result<GenerateOptions, String> {
    let Some(kind) = args.first() else {
        return Err("missing generate kind".to_string());
    };
    let Some(resource) = args.get(1) else {
        return Err("missing generate resource".to_string());
    };

    let kind = parse_generate_kind(kind)?;
    let (domain, name) = parse_generate_resource(resource)?;
    let mut options = GenerateOptions {
        kind,
        domain,
        name,
        root: PathBuf::from("."),
    };
    let mut index = 2;

    while index < args.len() {
        let arg = &args[index];

        if arg == "--root" {
            let Some(value) = args.get(index + 1) else {
                return Err("missing value for --root".to_string());
            };
            options.root = PathBuf::from(value);
            index += 2;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--root=") {
            options.root = PathBuf::from(value);
            index += 1;
            continue;
        }

        return Err(format!("unknown option: {arg}"));
    }

    Ok(options)
}

fn parse_output_format(value: &str) -> Result<OutputFormat, String> {
    match value {
        "text" => Ok(OutputFormat::Text),
        "json" => Ok(OutputFormat::Json),
        _ => Err(format!("invalid --format value: {value}")),
    }
}

fn parse_boundary_format(value: &str) -> Result<BoundaryFormat, String> {
    match value {
        "text" => Ok(BoundaryFormat::Text),
        "json" => Ok(BoundaryFormat::Json),
        "github" => Ok(BoundaryFormat::Github),
        "sarif" => Ok(BoundaryFormat::Sarif),
        _ => Err(format!("invalid --format value: {value}")),
    }
}

fn parse_graph_format(value: &str) -> Result<GraphFormat, String> {
    match value {
        "mermaid" => Ok(GraphFormat::Mermaid),
        "dot" => Ok(GraphFormat::Dot),
        "json" => Ok(GraphFormat::Json),
        "html" => Ok(GraphFormat::Html),
        _ => Err(format!("invalid --format value: {value}")),
    }
}

fn parse_generate_kind(value: &str) -> Result<GenerateKind, String> {
    match value {
        "route" => Ok(GenerateKind::Route),
        "query" => Ok(GenerateKind::Query),
        "mutation" => Ok(GenerateKind::Mutation),
        "resource" => Ok(GenerateKind::Resource),
        _ => Err(format!("invalid generate kind: {value}")),
    }
}

fn parse_generate_resource(value: &str) -> Result<(String, String), String> {
    let mut parts = value.split('/');
    let Some(domain) = parts.next() else {
        return Err("generate resource must be <domain>/<name>".to_string());
    };
    let Some(name) = parts.next() else {
        return Err("generate resource must be <domain>/<name>".to_string());
    };

    if parts.next().is_some() || !is_kebab_case(domain) || !is_kebab_case(name) {
        return Err("generate resource must be <kebab-domain>/<kebab-name>".to_string());
    }

    Ok((domain.to_string(), name.to_string()))
}

fn parse_dependency_resource(value: &str) -> Result<(String, String), String> {
    let mut parts = value.split('/');
    let Some(domain) = parts.next() else {
        return Err("dependency resource must be <domain>/<dependency>".to_string());
    };
    let Some(dependency) = parts.next() else {
        return Err("dependency resource must be <domain>/<dependency>".to_string());
    };

    if parts.next().is_some() || !is_kebab_case(domain) || !is_kebab_case(dependency) {
        return Err("dependency resource must be <kebab-domain>/<kebab-dependency>".to_string());
    }

    Ok((domain.to_string(), dependency.to_string()))
}
