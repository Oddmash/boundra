use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use boundra_core::DEFAULT_BOUNDARY_IGNORE_PATTERNS;

#[cfg(feature = "incremental-experiment")]
#[path = "incremental-experiment.rs"]
pub mod incremental_experiment;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRecord {
    pub source_file: String,
    pub source_dir: String,
    pub line: usize,
    pub import_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanOptions {
    pub include_extensions: Vec<String>,
    pub ignore: Vec<String>,
}

/// Imports and source-file coverage collected during one workspace scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportScanReport {
    /// Import statements extracted from all included source files.
    pub imports: Vec<ImportRecord>,
    /// Workspace-relative paths for every included source file.
    pub scanned_files: Vec<String>,
    /// Total number of included source files.
    pub scanned_file_count: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            include_extensions: vec![
                "ts".to_string(),
                "tsx".to_string(),
                "js".to_string(),
                "jsx".to_string(),
                "svelte".to_string(),
            ],
            ignore: DEFAULT_BOUNDARY_IGNORE_PATTERNS
                .iter()
                .map(|pattern| (*pattern).to_string())
                .collect(),
        }
    }
}

pub fn collect_imports(root: &Path) -> io::Result<Vec<ImportRecord>> {
    collect_imports_with_options(root, &ScanOptions::default())
}

pub fn collect_imports_with_options(
    root: &Path,
    options: &ScanOptions,
) -> io::Result<Vec<ImportRecord>> {
    Ok(collect_imports_with_report(root, options)?.imports)
}

/// Collect imports and coverage metadata using the configured scan options.
pub fn collect_imports_with_report(
    root: &Path,
    options: &ScanOptions,
) -> io::Result<ImportScanReport> {
    let mut files = Vec::new();
    collect_ts_like_files(root, root, options, &mut files)?;
    files.sort_unstable();
    let scanned_file_count = files.len();

    let mut imports = Vec::new();
    let mut scanned_files = Vec::with_capacity(scanned_file_count);
    for file in files {
        let content = fs::read_to_string(&file)?;
        let relative = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        scanned_files.push(relative.clone());
        let source_dir = Path::new(&relative)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();

        let scan_content = source_for_import_scan(&relative, &content);
        for (line, import_path) in extract_imports_from_content(&scan_content) {
            imports.push(ImportRecord {
                source_file: relative.clone(),
                source_dir: source_dir.clone(),
                line,
                import_path,
            });
        }
    }

    Ok(ImportScanReport {
        imports,
        scanned_files,
        scanned_file_count,
    })
}

fn source_for_import_scan<'a>(path: &str, content: &'a str) -> Cow<'a, str> {
    if Path::new(path).extension().and_then(|value| value.to_str()) == Some("svelte") {
        Cow::Owned(mask_svelte_markup(content))
    } else {
        Cow::Borrowed(content)
    }
}

fn mask_svelte_markup(content: &str) -> String {
    let mut masked = content
        .as_bytes()
        .iter()
        .map(|byte| if *byte == b'\n' { b'\n' } else { b' ' })
        .collect::<Vec<_>>();
    let mut cursor = 0;

    while let Some(open) = find_svelte_script_open(content, cursor) {
        let Some(tag_end_offset) = content[open..].find('>') else {
            break;
        };
        let body_start = open + tag_end_offset + 1;
        let Some(close_offset) = content[body_start..].find("</script>") else {
            masked[body_start..].copy_from_slice(&content.as_bytes()[body_start..]);
            break;
        };
        let body_end = body_start + close_offset;
        masked[body_start..body_end].copy_from_slice(&content.as_bytes()[body_start..body_end]);
        cursor = body_end + "</script>".len();
    }

    String::from_utf8(masked).expect("masking valid UTF-8 must preserve valid UTF-8")
}

fn find_svelte_script_open(content: &str, from: usize) -> Option<usize> {
    let mut cursor = from;
    loop {
        let offset = content[cursor..].find("<script")?;
        let index = cursor + offset;
        let next = content.as_bytes().get(index + "<script".len()).copied();
        if next.is_none()
            || next == Some(b'>')
            || next.is_some_and(|byte| byte.is_ascii_whitespace())
        {
            return Some(index);
        }
        cursor = index + "<script".len();
    }
}

fn extract_imports_from_content(content: &str) -> Vec<(usize, String)> {
    let mut imports = Vec::new();
    let mut pending_statement: Option<PendingStatement> = None;
    let content = strip_comments_preserving_strings(content);

    let mut lines = content.lines().enumerate();
    while let Some((idx, line)) = lines.next() {
        let line_number = idx + 1;
        let trimmed = line.trim();

        // 여러 줄 import/export/require/import()는 한 줄씩 이어 붙인 뒤
        // 실제 import path를 찾을 수 있을 때 한 번만 기록한다.
        if let Some(pending) = pending_statement.as_mut() {
            let after_from = || {
                lines
                    .clone()
                    .map(|(_, line)| line.trim())
                    .find(|line| !line.is_empty())
            };
            if pending.named_export_ended_before(trimmed, after_from) {
                pending_statement = None;
            } else {
                pending.statement.push(' ');
                pending.statement.push_str(trimmed);

                if let Some(import_path) = pending.extract_import_path() {
                    imports.push((pending.start_line, import_path));
                    pending_statement = None;
                }
                continue;
            }
        }

        // 정적 import/export는 가장 흔한 형태라 먼저 처리한다.
        // 예: import { x } from './x', export { x } from './x'
        if starts_static_import_or_export(trimmed) {
            if let Some(import_path) = extract_static_import_path(trimmed) {
                imports.push((line_number, import_path));
            } else {
                pending_statement = Some(PendingStatement::new(
                    line_number,
                    trimmed.to_string(),
                    PendingStatementKind::Static,
                ));
            }
            continue;
        }

        // CommonJS require도 boundary 위반을 만들 수 있어서 import처럼 수집한다.
        let require_paths = extract_call_paths(trimmed, "require(");
        if require_paths.is_empty() {
            if call_may_continue(trimmed, "require(") {
                pending_statement = Some(PendingStatement::new(
                    line_number,
                    trimmed.to_string(),
                    PendingStatementKind::RequireCall,
                ));
                continue;
            }
        } else {
            imports.extend(
                require_paths
                    .into_iter()
                    .map(|import_path| (line_number, import_path)),
            );
        }

        // dynamic import('../x')도 client/server 경계를 우회할 수 있으므로 검사 대상이다.
        let dynamic_import_paths = extract_call_paths(trimmed, "import(");
        if dynamic_import_paths.is_empty() {
            if call_may_continue(trimmed, "import(") {
                pending_statement = Some(PendingStatement::new(
                    line_number,
                    trimmed.to_string(),
                    PendingStatementKind::DynamicImportCall,
                ));
            }
        } else {
            imports.extend(
                dynamic_import_paths
                    .into_iter()
                    .map(|import_path| (line_number, import_path)),
            );
        }
    }

    imports
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingStatement {
    start_line: usize,
    statement: String,
    kind: PendingStatementKind,
}

impl PendingStatement {
    fn new(start_line: usize, statement: String, kind: PendingStatementKind) -> Self {
        Self {
            start_line,
            statement,
            kind,
        }
    }

    fn named_export_ended_before<'a>(
        &self,
        line: &str,
        after_from: impl FnOnce() -> Option<&'a str>,
    ) -> bool {
        if self.kind != PendingStatementKind::Static || !is_named_export(&self.statement) {
            return false;
        }
        let statement = self.statement.trim_end();
        let begins_from_clause = line.strip_prefix("from").is_some_and(|rest| {
            if rest.is_empty() {
                after_from().is_some_and(starts_module_string)
            } else {
                starts_module_string(rest.trim_start())
            }
        });
        statement.ends_with(';')
            || (statement.ends_with('}') && !line.is_empty() && !begins_from_clause)
    }

    fn extract_import_path(&self) -> Option<String> {
        match self.kind {
            PendingStatementKind::Static => extract_static_import_path(&self.statement),
            PendingStatementKind::RequireCall => extract_require_path(&self.statement),
            PendingStatementKind::DynamicImportCall => extract_dynamic_import_path(&self.statement),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingStatementKind {
    Static,
    RequireCall,
    DynamicImportCall,
}

fn starts_static_import_or_export(line: &str) -> bool {
    // export async function 같은 일반 export는 import path가 없으므로 제외한다.
    line.starts_with("import ")
        || (line.starts_with("export ")
            && (line.contains(" from ") || is_named_export(line) || line.starts_with("export *")))
}

fn starts_module_string(value: &str) -> bool {
    value.starts_with(['\'', '"'])
}

fn is_named_export(line: &str) -> bool {
    line.starts_with("export {") || line.starts_with("export type {")
}

fn extract_static_import_path(statement: &str) -> Option<String> {
    let trimmed = statement.trim();

    if starts_static_import_or_export(trimmed) {
        if let Some(path) = extract_path_after_keyword(trimmed, " from ") {
            return Some(path);
        }
        if trimmed.starts_with("import ") {
            return extract_first_quoted(trimmed);
        }
    }

    None
}

fn extract_require_path(line: &str) -> Option<String> {
    extract_path_after_call(line, "require(")
}

fn extract_dynamic_import_path(line: &str) -> Option<String> {
    extract_path_after_call(line, "import(")
}

fn extract_path_after_call(line: &str, needle: &str) -> Option<String> {
    extract_call_paths(line, needle).into_iter().next()
}

fn extract_call_paths(line: &str, needle: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut offset = 0;

    while offset < line.len() {
        let Some(relative_index) = find_code_needle(&line[offset..], needle) else {
            break;
        };
        let index = offset + relative_index;
        let rest = &line[index + needle.len()..];
        if let Some((quote, path)) = extract_leading_quoted_with_delimiter(rest) {
            if quote != '`' || !path.contains("${") {
                paths.push(path);
            }
        }
        offset = index + needle.len();
    }

    paths
}

fn call_may_continue(line: &str, needle: &str) -> bool {
    let Some(index) = find_code_needle(line, needle) else {
        return false;
    };
    !line[index + needle.len()..].contains(')')
}

fn find_code_needle(line: &str, needle: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut index = 0;
    let mut quote: Option<u8> = None;
    let mut escaped = false;

    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active_quote {
                quote = None;
            }
            index += 1;
            continue;
        }

        if matches!(byte, b'\'' | b'"' | b'`') {
            quote = Some(byte);
            index += 1;
            continue;
        }
        if bytes[index..].starts_with(needle.as_bytes()) && is_call_boundary(bytes, index) {
            return Some(index);
        }
        index += 1;
    }

    None
}

fn is_call_boundary(bytes: &[u8], index: usize) -> bool {
    let Some(previous) = index
        .checked_sub(1)
        .and_then(|value| bytes.get(value))
        .copied()
    else {
        return true;
    };
    previous != b'.' && !previous.is_ascii_alphanumeric() && !matches!(previous, b'_' | b'$')
}

fn strip_comments_preserving_strings(content: &str) -> String {
    let bytes = content.as_bytes();
    let mut output = Vec::with_capacity(content.len());
    let mut index = 0;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut block_comment = false;

    while index < bytes.len() {
        let byte = bytes[index];
        let next = bytes.get(index + 1).copied();

        if block_comment {
            if byte == b'*' && next == Some(b'/') {
                output.extend_from_slice(b"  ");
                index += 2;
                block_comment = false;
            } else {
                output.push(if byte == b'\n' { b'\n' } else { b' ' });
                index += 1;
            }
            continue;
        }

        if let Some(active_quote) = quote {
            output.push(byte);
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active_quote {
                quote = None;
            }
            index += 1;
            continue;
        }

        if matches!(byte, b'\'' | b'"' | b'`') {
            quote = Some(byte);
            output.push(byte);
            index += 1;
            continue;
        }
        if byte == b'/' && next == Some(b'/') {
            output.extend_from_slice(b"  ");
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                output.push(b' ');
                index += 1;
            }
            continue;
        }
        if byte == b'/' && next == Some(b'*') {
            output.extend_from_slice(b"  ");
            index += 2;
            block_comment = true;
            continue;
        }

        output.push(byte);
        index += 1;
    }

    String::from_utf8(output).expect("comment masking must preserve valid UTF-8")
}

fn collect_ts_like_files(
    root: &Path,
    dir: &Path,
    options: &ScanOptions,
    acc: &mut Vec<PathBuf>,
) -> io::Result<()> {
    let ignore = options
        .ignore
        .iter()
        .map(|pattern| CompiledIgnorePattern::new(pattern))
        .collect::<Vec<_>>();
    collect_files_with_matcher(root, dir, options, &ignore, acc)
}

fn collect_files_with_matcher(
    root: &Path,
    dir: &Path,
    options: &ScanOptions,
    ignore: &[CompiledIgnorePattern<'_>],
    acc: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        if matches_ignored_path(&relative, ignore) {
            continue;
        }

        if path.is_dir() {
            collect_files_with_matcher(root, &path, options, ignore, acc)?;
            continue;
        }

        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if options
                .include_extensions
                .iter()
                .any(|include_ext| include_ext == ext)
            {
                acc.push(path);
            }
        }
    }
    Ok(())
}

enum CompiledIgnorePattern<'a> {
    Segment {
        exact: &'a str,
        prefix: String,
        suffix: String,
        interior: String,
    },
    Prefix {
        exact: &'a str,
        prefix: String,
    },
}

impl<'a> CompiledIgnorePattern<'a> {
    fn new(pattern: &'a str) -> Self {
        let pattern = pattern.trim_matches('/');
        if pattern.starts_with("**/") && pattern.ends_with("/**") {
            let segment = pattern.trim_start_matches("**/").trim_end_matches("/**");
            Self::Segment {
                exact: segment,
                prefix: format!("{segment}/"),
                suffix: format!("/{segment}"),
                interior: format!("/{segment}/"),
            }
        } else {
            let exact = pattern.strip_suffix("/**").unwrap_or(pattern);
            Self::Prefix {
                exact,
                prefix: format!("{exact}/"),
            }
        }
    }

    fn matches(&self, path: &str) -> bool {
        match self {
            Self::Segment {
                exact,
                prefix,
                suffix,
                interior,
            } => {
                path == *exact
                    || path.starts_with(prefix)
                    || path.ends_with(suffix)
                    || path.contains(interior)
            }
            Self::Prefix { exact, prefix } => path == *exact || path.starts_with(prefix),
        }
    }
}

fn matches_ignored_path(relative_path: &str, patterns: &[CompiledIgnorePattern<'_>]) -> bool {
    let normalized = relative_path.trim_matches('/');
    patterns.iter().any(|pattern| pattern.matches(normalized))
}

fn extract_path_after_keyword(line: &str, needle: &str) -> Option<String> {
    let (_, rest) = line.split_once(needle)?;
    extract_first_quoted(rest)
}

fn extract_first_quoted(input: &str) -> Option<String> {
    extract_first_quoted_with_delimiter(input).map(|(_, value)| value)
}

fn extract_first_quoted_with_delimiter(input: &str) -> Option<(char, String)> {
    let start = input.find(['\'', '"', '`'])?;
    extract_quoted_with_delimiter(&input[start..])
}

fn extract_leading_quoted_with_delimiter(input: &str) -> Option<(char, String)> {
    extract_quoted_with_delimiter(input.trim_start())
}

fn extract_quoted_with_delimiter(input: &str) -> Option<(char, String)> {
    let quote = input.chars().next()?;
    if !matches!(quote, '\'' | '"' | '`') {
        return None;
    }

    let mut escaped = false;
    for (index, current) in input[1..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if current == '\\' {
            escaped = true;
            continue;
        }
        if current == quote {
            return Some((quote, input[1..index + 1].to_string()));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::{
        extract_imports_from_content, matches_ignored_path, source_for_import_scan,
        CompiledIgnorePattern, ScanOptions,
    };

    fn legacy_should_ignore(relative_path: &str, patterns: &[String]) -> bool {
        let normalized = relative_path.trim_matches('/');

        patterns
            .iter()
            .any(|pattern| legacy_matches_ignore_pattern(normalized, pattern))
    }

    fn legacy_matches_ignore_pattern(path: &str, pattern: &str) -> bool {
        let normalized_pattern = pattern.trim_matches('/');

        if normalized_pattern.starts_with("**/") && normalized_pattern.ends_with("/**") {
            let segment = normalized_pattern
                .trim_start_matches("**/")
                .trim_end_matches("/**");
            return path == segment
                || path.starts_with(&format!("{segment}/"))
                || path.ends_with(&format!("/{segment}"))
                || path.contains(&format!("/{segment}/"));
        }

        if let Some(prefix) = normalized_pattern.strip_suffix("/**") {
            return path == prefix || path.starts_with(&format!("{prefix}/"));
        }

        path == normalized_pattern || path.starts_with(&format!("{normalized_pattern}/"))
    }

    #[test]
    fn compiled_ignore_patterns_match_original_semantics() {
        let patterns = [
            "**/node_modules/**",
            "**/.claude/worktrees/**",
            "dist/**",
            "foo",
            "/",
            "**/**",
            "**/a/a/**",
            "/src/generated/",
        ]
        .map(str::to_owned);
        let paths = [
            "node_modules",
            "a/node_modules/b.ts",
            "a/node_modules",
            "node_modules-extra",
            "dist/a.ts",
            "a/dist/a.ts",
            "foo/bar",
            "foobar",
            "src/generated/a.ts",
            "a/.claude/worktrees/b",
            "a/a/a",
            "",
            "a/**/b",
            "/foo/",
        ];
        for pattern in patterns {
            let one = [pattern];
            let compiled = [CompiledIgnorePattern::new(&one[0])];
            for path in paths {
                assert_eq!(
                    matches_ignored_path(path, &compiled),
                    legacy_should_ignore(path, &one),
                    "{path} {one:?}"
                );
            }
        }
    }

    #[test]
    #[ignore = "run explicitly in release mode to compare matcher CPU cost"]
    fn compare_ignore_matcher_performance() {
        use std::{hint::black_box, time::Instant};
        let patterns = ScanOptions::default().ignore;
        let compiled = patterns
            .iter()
            .map(|p| CompiledIgnorePattern::new(p))
            .collect::<Vec<_>>();
        let paths = (0..100_000)
            .map(|i| {
                if i % 17 == 0 {
                    format!("apps/web/node_modules/lib-{i}/index.ts")
                } else {
                    format!("domains/catalog-{}/shared/module-{i}.ts", i % 100)
                }
            })
            .collect::<Vec<_>>();
        for _ in 0..5 {
            let start = Instant::now();
            let legacy = paths
                .iter()
                .filter(|p| legacy_should_ignore(black_box(p), &patterns))
                .count();
            let legacy_ms = start.elapsed().as_secs_f64() * 1000.0;
            let start = Instant::now();
            let candidate = paths
                .iter()
                .filter(|p| matches_ignored_path(black_box(p), &compiled))
                .count();
            let candidate_ms = start.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(legacy, candidate);
            println!("legacy_ms={legacy_ms:.3} compiled_ms={candidate_ms:.3} ignored={candidate}");
        }
    }

    fn import_paths(content: &str) -> Vec<String> {
        extract_imports_from_content(content)
            .into_iter()
            .map(|(_, import_path)| import_path)
            .collect()
    }

    #[test]
    fn extracts_from_import_from() {
        let line = "import { x } from './server/usecase'";
        assert_eq!(import_paths(line), vec!["./server/usecase"]);
    }

    #[test]
    fn extracts_from_side_effect_import() {
        let line = "import './polyfill'";
        assert_eq!(import_paths(line), vec!["./polyfill"]);
    }

    #[test]
    fn extracts_from_require() {
        let line = "const x = require('../server/x')";
        assert_eq!(import_paths(line), vec!["../server/x"]);
    }

    #[test]
    fn extracts_from_multiline_import_from() {
        let content = r#"import {
  checkout
} from '../server/checkout';
"#;

        let imports = extract_imports_from_content(content);
        assert_eq!(imports, vec![(1, "../server/checkout".to_string())]);
    }

    #[test]
    fn preserves_line_numbers_after_local_named_exports() {
        let content = "export {};
import './side-effect';
export { local }

import { other } from './other';
export type {
  LocalType,
};
const lazy = import('./lazy');
";
        assert_eq!(
            extract_imports_from_content(content),
            [
                (2, "./side-effect".into()),
                (5, "./other".into()),
                (9, "./lazy".into())
            ],
        );
    }

    #[test]
    fn treats_from_identifier_as_a_separate_statement() {
        let content = concat!(
            "let from = 0;\n",
            "export {}\n",
            "from = 1\n",
            "import './side-effect'\n",
            "export {}\n",
            "from\n",
            "import './another-side-effect'\n",
        );
        assert_eq!(
            extract_imports_from_content(content),
            [
                (4, "./side-effect".into()),
                (7, "./another-side-effect".into())
            ],
        );
    }

    #[test]
    fn accepts_from_after_a_closed_named_export_list() {
        let content = "export {
  shared,
}

from
  './remote';
export type { Shape }
from './shape';
";
        assert_eq!(
            extract_imports_from_content(content),
            [(1, "./remote".into()), (7, "./shape".into())],
        );
    }

    #[test]
    fn extracts_from_multiline_export_from() {
        let content = r#"export {
  checkout
} from '../server/checkout';
"#;

        let imports = extract_imports_from_content(content);
        assert_eq!(imports, vec![(1, "../server/checkout".to_string())]);
    }

    #[test]
    fn extracts_from_dynamic_import() {
        let content = "const mod = await import('../server/checkout');";
        assert_eq!(import_paths(content), vec!["../server/checkout"]);
    }

    #[test]
    fn extracts_from_multiline_dynamic_import() {
        let content = r#"const mod = await import(
  '../server/checkout'
);
"#;

        let imports = extract_imports_from_content(content);
        assert_eq!(imports, vec![(1, "../server/checkout".to_string())]);
    }

    #[test]
    fn ignores_imports_inside_comments() {
        let content = r#"// import '../server/commented';
/*
import { hidden } from '../server/hidden';
const alsoHidden = require('../server/hidden-require');
*/
import { visible } from '../shared/visible';
"#;

        assert_eq!(import_paths(content), vec!["../shared/visible"]);
    }

    #[test]
    fn ignores_import_calls_inside_strings() {
        let content = r#"const first = "require('../server/not-real')";
const second = `import('../server/not-real-either')`;
const actual = require('../shared/actual');
"#;

        assert_eq!(import_paths(content), vec!["../shared/actual"]);
    }

    #[test]
    fn ignores_non_literal_dynamic_import_without_swallowing_next_statement() {
        let content = r#"const selected = import(moduleName);
import { visible } from '../shared/visible';
"#;

        assert_eq!(import_paths(content), vec!["../shared/visible"]);
    }

    #[test]
    fn extracts_multiple_require_calls_on_one_line() {
        let content = "const values = [require('./first'), require('./second')];";
        assert_eq!(import_paths(content), vec!["./first", "./second"]);
    }

    #[test]
    fn extracts_multiple_dynamic_import_calls_on_one_line() {
        let content = "const values = Promise.all([import('./first'), import('./second')]);";
        assert_eq!(import_paths(content), vec!["./first", "./second"]);
    }

    #[test]
    fn ignores_string_after_non_literal_dynamic_import() {
        let content = "const value = import(moduleName); const text = './not-an-import';";
        assert!(import_paths(content).is_empty());
    }

    #[test]
    fn masks_svelte_markup_while_preserving_script_line_numbers() {
        let content = r#"<div>import('./markup')</div>
<script lang="ts">
  const feature = import('./feature');
</script>
"#;
        let masked = source_for_import_scan("component.svelte", content);
        let imports = extract_imports_from_content(&masked);
        assert_eq!(imports, vec![(3, "./feature".to_string())]);
    }

    #[test]
    fn extracts_static_template_literal_dynamic_import() {
        let content = "const selected = import(`../shared/visible`);";
        assert_eq!(import_paths(content), vec!["../shared/visible"]);
    }

    #[test]
    fn ignores_interpolated_template_literal_dynamic_import() {
        let content = "const selected = import(`../shared/${moduleName}`);";
        assert!(import_paths(content).is_empty());
    }

    #[test]
    fn reports_scanned_files_and_imports_in_stable_path_order() {
        use super::collect_imports_with_report;
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "boundra-parser-order-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("z")).unwrap();
        fs::create_dir(root.join("a")).unwrap();
        fs::write(root.join("z/second.ts"), "import './second';").unwrap();
        fs::write(root.join("a/first.ts"), "import './first';").unwrap();

        let report = collect_imports_with_report(&root, &ScanOptions::default());
        fs::remove_dir_all(&root).unwrap();
        let report = report.unwrap();
        assert_eq!(report.scanned_files, vec!["a/first.ts", "z/second.ts"]);
        assert_eq!(
            report
                .imports
                .iter()
                .map(|record| record.source_file.as_str())
                .collect::<Vec<_>>(),
            vec!["a/first.ts", "z/second.ts"]
        );
        assert_eq!(report.scanned_file_count, 2);
    }

    #[test]
    fn default_scan_ignores_generated_and_agent_worktree_directories() {
        let ignore = ScanOptions::default().ignore;
        let compiled = ignore
            .iter()
            .map(|pattern| CompiledIgnorePattern::new(pattern))
            .collect::<Vec<_>>();

        for path in [
            "apps/web/.next",
            "apps/web/.turbo",
            ".claude/worktrees/task",
        ] {
            assert!(
                matches_ignored_path(path, &compiled),
                "should ignore {path}"
            );
        }
    }
}
