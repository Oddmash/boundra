use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{load_report, AuditReport, Classification, DependencyEdge, DomainCoverage};
use crate::output::{print_error, print_error_json, CliDiagnostic, OutputFormat};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Query {
    Stats {
        root: PathBuf,
    },
    Why {
        root: PathBuf,
        from: String,
        to: String,
    },
    Diff {
        before: PathBuf,
        after: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueryOptions {
    pub(crate) query: Query,
    pub(crate) format: OutputFormat,
}

pub(crate) fn run(options: &QueryOptions) -> i32 {
    let (command, result) = match &options.query {
        Query::Stats { root } => (
            "stats",
            load_report(root, false).map(|report| stats(&report, options.format)),
        ),
        Query::Why { root, from, to } => (
            "why",
            load_report(root, false).and_then(|report| {
                why(&report, from, to, options.format).map_err(|error| (2, error))
            }),
        ),
        Query::Diff { before, after } => (
            "diff",
            diff(before, after, options.format).map_err(|error| (2, error)),
        ),
    };
    match result {
        Ok(()) => 0,
        Err((exit, error)) => {
            match options.format {
                OutputFormat::Text => print_error(&error),
                OutputFormat::Json => print_error_json(command, &error),
            }
            exit
        }
    }
}

#[derive(Default, Serialize)]
struct Coupling {
    scanned_files: usize,
    declared_incoming: usize,
    declared_outgoing: usize,
    observed_incoming: usize,
    observed_outgoing: usize,
}

fn stats(report: &AuditReport, format: OutputFormat) {
    let mut domains: BTreeMap<_, _> = report
        .domains
        .iter()
        .map(|domain| {
            (
                domain.name.as_str(),
                Coupling {
                    scanned_files: domain.scanned_file_count,
                    ..Coupling::default()
                },
            )
        })
        .collect();
    let (mut declared_only, mut observed_only, mut declared_and_observed) = (0, 0, 0);
    for edge in &report.edges {
        match edge.classification {
            Classification::DeclaredOnly => declared_only += 1,
            Classification::ObservedOnly => observed_only += 1,
            Classification::DeclaredAndObserved => declared_and_observed += 1,
        }
        if let Some(from) = domains.get_mut(edge.from.as_str()) {
            from.declared_outgoing +=
                usize::from(edge.classification != Classification::ObservedOnly);
            from.observed_outgoing +=
                usize::from(edge.classification != Classification::DeclaredOnly);
        }
        if let Some(to) = domains.get_mut(edge.to.as_str()) {
            to.declared_incoming +=
                usize::from(edge.classification != Classification::ObservedOnly);
            to.observed_incoming +=
                usize::from(edge.classification != Classification::DeclaredOnly);
        }
    }
    match format {
        OutputFormat::Json => print_json(&serde_json::json!({
            "command": "stats",
            "scanned_file_count": report.meta.scanned_file_count,
            "analyzed_domain_count": report.meta.analyzed_domain_count,
            "domain_count": domains.len(),
            "relationships": { "declared_only": declared_only, "observed_only": observed_only, "declared_and_observed": declared_and_observed },
            "domains": domains,
        })),
        OutputFormat::Text => {
            println!(
                "Architecture stats: {} files, {}/{} domains analyzed",
                report.meta.scanned_file_count,
                report.meta.analyzed_domain_count,
                domains.len()
            );
            println!("{declared_only} declared-only, {observed_only} observed-only, {declared_and_observed} declared and observed");
            for (name, counts) in domains {
                println!(
                    "{name}: {} files, declared in/out {}/{}, observed in/out {}/{}",
                    counts.scanned_files,
                    counts.declared_incoming,
                    counts.declared_outgoing,
                    counts.observed_incoming,
                    counts.observed_outgoing
                );
            }
        }
    }
}

fn why(
    report: &AuditReport,
    from: &str,
    to: &str,
    format: OutputFormat,
) -> Result<(), CliDiagnostic> {
    for domain in [from, to] {
        if !report.domains.iter().any(|entry| entry.name == domain) {
            return Err(CliDiagnostic::new(
                "PROJECT-001",
                format!("unknown domain '{domain}'"),
                "choose two domain names from boundra stats",
            ));
        }
    }
    let mut outgoing = BTreeMap::<&str, Vec<&DependencyEdge>>::new();
    for edge in &report.edges {
        outgoing.entry(&edge.from).or_default().push(edge);
    }
    let mut visited = BTreeSet::from([from]);
    let mut previous = BTreeMap::new();
    let mut queue = VecDeque::from([from]);
    while let Some(name) = queue.pop_front() {
        if name == to {
            break;
        }
        for &edge in outgoing.get(name).into_iter().flatten() {
            if visited.insert(edge.to.as_str()) {
                previous.insert(edge.to.as_str(), edge);
                queue.push_back(&edge.to);
            }
        }
    }
    let mut path = Vec::new();
    let mut name = to;
    while let Some(&edge) = previous.get(name) {
        path.push(edge);
        name = &edge.from;
    }
    path.reverse();
    match format {
        OutputFormat::Json => print_json(&serde_json::json!({
            "command": "why", "from": from, "to": to, "path": path,
        })),
        OutputFormat::Text => {
            if path.is_empty() {
                println!("No scanned or declared path from {from} to {to}.");
            }
            for edge in path {
                println!(
                    "{} -> {} [{}]",
                    edge.from,
                    edge.to,
                    edge.classification.label()
                );
                for evidence in &edge.evidence {
                    println!(
                        "  {}:{} {} -> {}",
                        evidence.file, evidence.line, evidence.import, evidence.resolved_path
                    );
                }
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Snapshot {
    domains: Vec<DomainCoverage>,
    edges: Vec<DependencyEdge>,
    meta: SnapshotMeta,
}

#[derive(Deserialize)]
struct SnapshotMeta {
    command: String,
    edge_count: usize,
}

#[derive(Serialize)]
struct EdgeChange<'a> {
    from: &'a str,
    to: &'a str,
    before: Option<Classification>,
    after: Option<Classification>,
}

fn snapshot(path: &Path) -> Result<Snapshot, CliDiagnostic> {
    let input_error = |message: String| {
        CliDiagnostic::new(
            "CLI-001",
            message,
            "save a report with boundra audit --format json",
        )
        .with_context("snapshot", path.display().to_string())
    };
    let file = File::open(path)
        .map_err(|err| input_error(format!("failed to open audit snapshot: {err}")))?;
    let snapshot: Snapshot = serde_json::from_reader(BufReader::new(file))
        .map_err(|err| input_error(format!("invalid audit snapshot: {err}")))?;
    let domains: BTreeSet<_> = snapshot
        .domains
        .iter()
        .map(|domain| domain.name.as_str())
        .collect();
    let mut edges = BTreeSet::new();
    if snapshot.meta.command != "audit"
        || snapshot.meta.edge_count != snapshot.edges.len()
        || snapshot.domains.len() != domains.len()
        || domains.iter().any(|name| !crate::util::is_kebab_case(name))
        || snapshot.edges.iter().any(|edge| {
            !domains.contains(edge.from.as_str())
                || !domains.contains(edge.to.as_str())
                || !edges.insert((&edge.from, &edge.to))
                || (edge.classification == Classification::DeclaredOnly) != edge.evidence.is_empty()
        })
    {
        return Err(input_error(
            "inconsistent audit snapshot domains or relationships".into(),
        ));
    }
    Ok(snapshot)
}

fn edge_index(snapshot: &Snapshot) -> BTreeMap<(&str, &str), Classification> {
    snapshot
        .edges
        .iter()
        .map(|edge| ((edge.from.as_str(), edge.to.as_str()), edge.classification))
        .collect()
}

fn diff(before: &Path, after: &Path, format: OutputFormat) -> Result<(), CliDiagnostic> {
    let before = snapshot(before)?;
    let after = snapshot(after)?;
    let before_domains: BTreeSet<_> = before.domains.iter().map(|entry| &entry.name).collect();
    let after_domains: BTreeSet<_> = after.domains.iter().map(|entry| &entry.name).collect();
    let added: Vec<_> = after_domains.difference(&before_domains).copied().collect();
    let removed: Vec<_> = before_domains.difference(&after_domains).copied().collect();
    let old = edge_index(&before);
    let new = edge_index(&after);
    let keys: BTreeSet<_> = old.keys().chain(new.keys()).copied().collect();
    let edges: Vec<_> = keys
        .into_iter()
        .filter_map(|key @ (from, to)| {
            let before = old.get(&key).copied();
            let after = new.get(&key).copied();
            (before != after).then_some(EdgeChange {
                from,
                to,
                before,
                after,
            })
        })
        .collect();
    match format {
        OutputFormat::Json => print_json(&serde_json::json!({
            "command": "diff", "added_domains": added, "removed_domains": removed, "edges": edges,
        })),
        OutputFormat::Text => {
            println!(
                "Architecture diff: {} added domains, {} removed domains, {} changed relationships",
                added.len(),
                removed.len(),
                edges.len()
            );
            for domain in added {
                println!("+ {domain}");
            }
            for domain in removed {
                println!("- {domain}");
            }
            for change in edges {
                println!(
                    "{} -> {}: {} to {}",
                    change.from,
                    change.to,
                    change
                        .before
                        .as_ref()
                        .map_or("absent", Classification::label),
                    change
                        .after
                        .as_ref()
                        .map_or("absent", Classification::label)
                );
            }
        }
    }
    Ok(())
}

fn print_json(report: &impl Serialize) {
    println!(
        "{}",
        serde_json::to_string_pretty(report).expect("serialize architecture query")
    );
}
