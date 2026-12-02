use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Component, Path};

use boundra_core::normalize_workspace_path;
use boundra_parser::ImportScanReport;
use boundra_rules::{resolve_import_path_with_context, BoundaryContext};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(super) struct FileCycleReport {
    pub(super) scanned_file_count: usize,
    pub(super) resolved_import_count: usize,
    pub(super) ambiguous_import_count: usize,
    pub(super) unresolved_or_external_import_count: usize,
    pub(super) groups: Vec<CycleGroup>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(super) struct CycleGroup {
    pub(super) files: Vec<String>,
    pub(super) edges: Vec<CycleEdge>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(super) struct CycleEdge {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) evidence: Vec<SourceEvidence>,
}

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SourceEvidence {
    pub(super) line: usize,
    pub(super) import: String,
}

enum Resolution {
    Found(usize),
    Ambiguous,
    Unresolved,
}

fn resolve_scanned(
    path: &str,
    files: &BTreeMap<&str, usize>,
    extensions: &[String],
    unscanned_file_exists: &impl Fn(&str) -> bool,
) -> Resolution {
    if let Some(&id) = files.get(path) {
        return Resolution::Found(id);
    }
    let explicit_extension = extensions
        .iter()
        .any(|extension| path.ends_with(&format!(".{extension}")));
    let mut candidates = Vec::new();
    for extension in extensions {
        if !explicit_extension {
            candidates.push(format!("{path}.{extension}"));
        }
        candidates.push(format!("{path}/index.{extension}"));
    }
    let scanned: BTreeSet<_> = candidates
        .iter()
        .filter_map(|candidate| files.get(candidate.as_str()).copied())
        .collect();
    match scanned.len() {
        0 => Resolution::Unresolved,
        1 if unscanned_file_exists(path)
            || candidates.iter().any(|candidate| {
                !files.contains_key(candidate.as_str()) && unscanned_file_exists(candidate)
            }) =>
        {
            Resolution::Unresolved
        }
        1 => Resolution::Found(*scanned.first().expect("one candidate")),
        _ => Resolution::Ambiguous,
    }
}

fn leaves_workspace(source_dir: &str, import: &str) -> bool {
    if !import.starts_with('.') {
        return false;
    }
    let mut depth = source_dir
        .split('/')
        .filter(|part| !part.is_empty())
        .count();
    for part in import.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." if depth == 0 => return true,
            ".." => depth -= 1,
            _ => depth += 1,
        }
    }
    false
}

fn could_shadow_fallback(root: &Path, candidate: &str) -> bool {
    let mut components = Path::new(candidate).components().peekable();
    let mut path = root.to_path_buf();
    while let Some(component) = components.next() {
        let Component::Normal(name) = component else {
            return false;
        };
        path.push(name);
        match path.symlink_metadata() {
            Ok(metadata) if metadata.file_type().is_symlink() => return true,
            Ok(metadata) if components.peek().is_none() => return metadata.is_file(),
            Ok(metadata) if !metadata.is_dir() => return false,
            Ok(_) => {}
            Err(error) => {
                return !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory);
            }
        }
    }
    false
}

pub(super) fn analyze(
    scan: &ImportScanReport,
    context: &BoundaryContext,
    extensions: &[String],
    root: &Path,
) -> FileCycleReport {
    let files: Vec<_> = scan
        .scanned_files
        .iter()
        .map(|file| normalize_workspace_path(file))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let index: BTreeMap<_, _> = files
        .iter()
        .enumerate()
        .map(|(id, path)| (path.as_str(), id))
        .collect();
    let mut edges: BTreeMap<(usize, usize), Vec<SourceEvidence>> = BTreeMap::new();
    let mut ambiguous = 0;
    let mut unresolved = 0;
    let mut resolved = 0;
    let unscanned_file_exists = |candidate: &str| could_shadow_fallback(root, candidate);
    for record in &scan.imports {
        let source = normalize_workspace_path(&record.source_file);
        let Some(&from) = index.get(source.as_str()) else {
            unresolved += 1;
            continue;
        };
        if leaves_workspace(&record.source_dir, &record.import_path) {
            unresolved += 1;
            continue;
        }
        let Some(path) =
            resolve_import_path_with_context(&record.source_dir, &record.import_path, context)
        else {
            unresolved += 1;
            continue;
        };
        match resolve_scanned(&path, &index, extensions, &unscanned_file_exists) {
            Resolution::Found(to) => {
                resolved += 1;
                edges.entry((from, to)).or_default().push(SourceEvidence {
                    line: record.line,
                    import: record.import_path.clone(),
                });
            }
            Resolution::Ambiguous => ambiguous += 1,
            Resolution::Unresolved => unresolved += 1,
        }
    }
    let mut graph = vec![Vec::new(); files.len()];
    let mut reverse = vec![Vec::new(); files.len()];
    for &(from, to) in edges.keys() {
        graph[from].push(to);
        reverse[to].push(from);
    }
    let components = strongly_connected(&graph, &reverse);
    let mut membership = vec![None; files.len()];
    let mut groups = Vec::new();
    for mut component in components {
        component.sort_unstable();
        if component.len() == 1 && !edges.contains_key(&(component[0], component[0])) {
            continue;
        }
        let group_id = groups.len();
        for &node in &component {
            membership[node] = Some(group_id);
        }
        groups.push(CycleGroup {
            files: component
                .into_iter()
                .map(|node| files[node].clone())
                .collect(),
            edges: Vec::new(),
        });
    }
    for ((from, to), mut evidence) in edges {
        if let Some(group) = membership[from].filter(|&group| membership[to] == Some(group)) {
            evidence.sort_unstable();
            groups[group].edges.push(CycleEdge {
                from: files[from].clone(),
                to: files[to].clone(),
                evidence,
            });
        }
    }
    groups.sort_by(|a, b| a.files.cmp(&b.files));
    FileCycleReport {
        scanned_file_count: files.len(),
        resolved_import_count: resolved,
        ambiguous_import_count: ambiguous,
        unresolved_or_external_import_count: unresolved,
        groups,
    }
}

fn strongly_connected(graph: &[Vec<usize>], reverse: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; graph.len()];
    let mut order = Vec::with_capacity(graph.len());
    for root in 0..graph.len() {
        if seen[root] {
            continue;
        }
        let mut stack = vec![(root, false)];
        while let Some((node, exiting)) = stack.pop() {
            if exiting {
                order.push(node);
            } else if !seen[node] {
                seen[node] = true;
                stack.push((node, true));
                stack.extend(graph[node].iter().rev().map(|&next| (next, false)));
            }
        }
    }
    seen.fill(false);
    let mut components = Vec::new();
    for root in order.into_iter().rev() {
        if seen[root] {
            continue;
        }
        let mut component = Vec::new();
        let mut stack = vec![root];
        seen[root] = true;
        while let Some(node) = stack.pop() {
            component.push(node);
            for &next in &reverse[node] {
                if !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        components.push(component);
    }
    components
}

#[cfg(test)]
mod tests {
    use super::*;
    use boundra_parser::ImportRecord;

    #[test]
    fn reports_cycles_self_edges_and_ambiguous_targets_deterministically() {
        let record = |source: &str, import: &str, line| ImportRecord {
            source_file: format!("src/{source}"),
            source_dir: "src".into(),
            import_path: import.into(),
            line,
        };
        let mut scan = ImportScanReport {
            scanned_files: [
                "a.ts",
                "b.ts",
                "c.ts",
                "d.ts",
                "ambiguous.ts",
                "ambiguous/index.ts",
            ]
            .iter()
            .map(|file| format!("src/{file}"))
            .collect(),
            scanned_file_count: 6,
            imports: vec![
                record("a.ts", "./b", 1),
                record("b.ts", "./a", 2),
                record("c.ts", "./c.ts", 3),
                record("d.ts", "./ambiguous", 4),
                record("d.ts", "react", 5),
                record("d.ts", "./missing", 6),
            ],
        };
        let extensions = vec!["ts".to_string()];
        let report = analyze(
            &scan,
            &BoundaryContext::default(),
            &extensions,
            Path::new("."),
        );
        assert_eq!(report.resolved_import_count, 3);
        assert_eq!(report.ambiguous_import_count, 1);
        assert_eq!(report.unresolved_or_external_import_count, 2);
        assert_eq!(report.groups.len(), 2);
        assert_eq!(report.groups[0].files, ["src/a.ts", "src/b.ts"]);
        assert_eq!(report.groups[0].edges[1].evidence[0].line, 2);
        assert_eq!(report.groups[1].files, ["src/c.ts"]);
        scan.imports.reverse();
        scan.scanned_files.reverse();
        assert_eq!(
            report,
            analyze(
                &scan,
                &BoundaryContext::default(),
                &extensions,
                Path::new(".")
            )
        );
    }

    #[test]
    fn iterative_search_handles_long_graph() {
        let count = 100_000;
        let mut graph = vec![Vec::new(); count];
        let mut reverse = vec![Vec::new(); count];
        for (node, outgoing) in graph.iter_mut().enumerate() {
            let target = (node + 1) % count;
            outgoing.push(target);
            reverse[target].push(node);
        }
        let components = strongly_connected(&graph, &reverse);
        assert_eq!(components.len(), 1);
        assert_eq!(components[0].len(), count);
    }
}
