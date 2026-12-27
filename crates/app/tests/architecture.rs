//! Architecture tests gating structural constraints using `arch-lint` and LOC bounds.

arch_lint::check!();

const MAX_PROD_LOC: usize = 400;

#[cfg(test)]
/// The workspace root, two levels above this package, which every path below is resolved from.
fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("The package sits two levels below the workspace root")
        .to_path_buf()
}

/// `path` relative to the workspace root, as a slash-separated string.
fn relative(path: &std::path::Path) -> String {
    path.strip_prefix(workspace_root())
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

const ALLOWLIST: &[&str] = &[];

/// Opening braces minus closing braces on `line`.
fn brace_delta(line: &str) -> i32 {
    line.chars()
        .fold(0, |depth: i32, character| match character {
            '{' => depth.saturating_add(1),
            '}' => depth.saturating_sub(1),
            _ => depth,
        })
}

#[cfg(test)]
fn count_prod_lines(path: &std::path::Path) -> usize {
    let content = std::fs::read_to_string(path).expect("Failed to read file");
    let mut in_test = false;
    let mut brace_depth: i32 = 0;
    let mut prod_lines: usize = 0;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("#[cfg(test)]") {
            in_test = true;
            brace_depth = brace_delta(line);
            continue;
        }

        if in_test {
            brace_depth = brace_depth.saturating_add(brace_delta(line));
            in_test = brace_depth > 0 || !(line.contains('}') || line.contains(';'));
            continue;
        }

        prod_lines = prod_lines.saturating_add(1);
    }

    prod_lines
}

/// Whether `path` is a test-only file: inside a `tests/` directory, or named
/// `tests.rs` or `tests_*.rs`. Its whole body sits behind the `#[cfg(test)]` on
/// its `mod` line, so it is exempt like an inline `#[cfg(test)]` block.
fn is_test_only(path: &std::path::Path) -> bool {
    let in_tests_dir = path
        .parent()
        .is_some_and(|parent| parent.components().any(|part| part.as_os_str() == "tests"));
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    in_tests_dir || stem == "tests" || stem.starts_with("tests_")
}

/// Whether `path` names a Rust source file.
fn is_rust_source(path: &std::path::Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some("rs")
}

#[cfg(test)]
fn collect_rs_files(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    if !dir.exists() {
        return;
    }
    for entry in std::fs::read_dir(dir).expect("Failed to read dir") {
        let entry = entry.expect("Valid dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, files);
            continue;
        }
        if is_rust_source(&path) {
            files.push(path);
        }
    }
}

#[test]
fn verify_file_loc_limits() {
    let mut files = Vec::new();
    collect_rs_files(&workspace_root().join("crates/shared"), &mut files);
    collect_rs_files(&workspace_root().join("crates/features"), &mut files);
    collect_rs_files(&workspace_root().join("crates/adapters"), &mut files);

    let mut violations = Vec::new();

    for file in files.into_iter().filter(|file| !is_test_only(file)) {
        let normalized = relative(&file);
        let loc = count_prod_lines(&file);

        let is_allowed = ALLOWLIST.iter().any(|&allowed| allowed == normalized);
        if loc > MAX_PROD_LOC && !is_allowed {
            violations.push(format!("{normalized}: {loc} LOC (limit: {MAX_PROD_LOC})"));
        }
    }

    assert!(
        violations.is_empty(),
        "The following files exceed the {MAX_PROD_LOC} production LOC limit:\n{}",
        violations.join("\n")
    );
}

/// Every attribute in `source` that lowers a lint, with the line it starts on.
///
/// Reads whole attributes, not lines, so one split over several lines or
/// written after other tokens is still found. Comment lines are ignored.
fn lint_suppressions(source: &str) -> Vec<(usize, String)> {
    let code = without_comment_lines(source);
    let mut found = Vec::new();
    for (start, _) in code.match_indices('#') {
        let rest = code.get(start.saturating_add(1)..).unwrap_or_default();
        let rest = rest.strip_prefix('!').unwrap_or(rest);
        if !rest.starts_with('[') {
            continue;
        }
        let attribute = bracketed_without_whitespace(rest);
        if attribute.contains("allow(") || attribute.contains("expect(") {
            found.push((line_number_at(&code, start), attribute));
        }
    }
    found
}

/// `source` with every comment line emptied, so line numbers stay the same.
fn without_comment_lines(source: &str) -> String {
    source
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("//") {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text from the `[` that starts `rest` to the `]` that closes it, with
/// the whitespace taken out.
fn bracketed_without_whitespace(rest: &str) -> String {
    let mut depth: usize = 0;
    let mut attribute = String::new();
    for character in rest.chars() {
        match character {
            '[' => depth = depth.saturating_add(1),
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if !character.is_whitespace() {
            attribute.push(character);
        }
        if depth == 0 {
            break;
        }
    }
    attribute
}

/// The 1-based line of `code` that byte `start` is on.
fn line_number_at(code: &str, start: usize) -> usize {
    code.get(..start)
        .unwrap_or_default()
        .matches('\n')
        .count()
        .saturating_add(1)
}

#[test]
fn suppression_scan_finds_single_line_multi_line_and_inline_attributes() {
    // Built from pieces so that this file does not contain an attribute the
    // scan would report.
    let hash = '#';
    for suppression in [
        format!("{hash}[allow(dead_code)]"),
        format!("    {hash}![allow(clippy::unwrap_used)]"),
        format!("{hash}[expect(unused, reason = \"x\")]"),
        format!("{hash}![expect(clippy::panic)]"),
        format!("{hash}[cfg_attr(test, allow(clippy::too_many_lines))]"),
        format!(
            "{hash}[cfg_attr(\n    test,\n    expect(clippy::too_many_lines, reason = \"x\")\n)]"
        ),
        format!("{hash}[allow(\n    dead_code\n)]"),
        format!("fn f({hash}[expect(unused_variables)] x: u8) {{}}"),
    ] {
        assert_eq!(lint_suppressions(&suppression).len(), 1, "{suppression}");
    }
    for ordinary in [
        format!("{hash}[test]"),
        format!("{hash}[should_panic(expected = \"boom\")]"),
        "let value = result.expect(\"present\");".to_string(),
        format!("// {hash}[allow(dead_code)] is not permitted here"),
        format!("{hash}[derive(Debug)]\nstruct Allow(u8);"),
    ] {
        assert_eq!(lint_suppressions(&ordinary), [], "{ordinary}");
    }
}

#[test]
fn suppression_scan_reports_the_line_an_attribute_starts_on() {
    let hash = '#';
    let source = format!("fn a() {{}}\n\n{hash}[allow(\n    dead_code\n)]\nfn b() {{}}\n");
    assert_eq!(
        lint_suppressions(&source),
        [(3, "[allow(dead_code)]".to_string())]
    );
}

/// Zero lint exceptions: a rule that cannot be met is changed in `Cargo.toml`
/// for everyone, never silenced where it fires.
#[test]
fn no_source_file_suppresses_a_lint() {
    let mut files = Vec::new();
    collect_rs_files(&workspace_root().join("crates"), &mut files);
    assert!(!files.is_empty(), "the scan found no source files");

    let mut suppressions = Vec::new();
    for file in files {
        let content = std::fs::read_to_string(&file).expect("Failed to read file");
        for (line, attribute) in lint_suppressions(&content) {
            suppressions.push(format!("{}:{line}: #{attribute}", relative(&file)));
        }
    }

    assert!(
        suppressions.is_empty(),
        "lint suppressions are not allowed:\n{}",
        suppressions.join("\n")
    );
}

/// Builtin modules and styles are loaded from the binary, so nothing in the sources names the
/// folder older versions deployed them to.
#[test]
fn no_source_file_names_the_old_deployment_folder() {
    let mut files = Vec::new();
    collect_rs_files(&workspace_root().join("crates"), &mut files);
    assert!(!files.is_empty(), "the scan found no source files");

    let naming: Vec<String> = files
        .into_iter()
        .filter(|file| !relative(file).starts_with("crates/app/tests/"))
        .filter(|file| {
            std::fs::read_to_string(file)
                .expect("Failed to read file")
                .contains(".local/share")
        })
        .map(|file| relative(&file))
        .collect();

    assert!(
        naming.is_empty(),
        "the old ~/.local/share/cranky folder must not be used:\n{}",
        naming.join("\n")
    );
}

#[cfg(test)]
fn manifest_table(manifest: &str) -> toml::Table {
    let content =
        std::fs::read_to_string(workspace_root().join(manifest)).expect("Failed to read manifest");
    content.parse().expect("Manifest is valid TOML")
}

#[cfg(test)]
/// The `[lints]` table of a member crate's manifest.
fn lints_table(manifest: &str) -> toml::Table {
    manifest_table(manifest)
        .get("lints")
        .and_then(toml::Value::as_table)
        .cloned()
        .expect("Manifest has a [lints] table")
}

#[cfg(test)]
/// The `[workspace.lints]` table of the root manifest, which every member inherits.
fn workspace_lints_table() -> toml::Table {
    manifest_table("Cargo.toml")
        .get("workspace")
        .and_then(toml::Value::as_table)
        .and_then(|workspace| workspace.get("lints"))
        .and_then(toml::Value::as_table)
        .cloned()
        .expect("The root manifest has a [workspace.lints] table")
}

/// The member crate holding the unsafe code follows every rule of the workspace
/// except the two that are the reason it exists.
#[test]
fn member_crate_lints_differ_only_where_unsafe_requires() {
    let mut expected = workspace_lints_table();
    let rust = expected
        .get_mut("rust")
        .and_then(toml::Value::as_table_mut)
        .expect("[lints.rust]");
    assert_eq!(
        rust.remove("unsafe_code"),
        Some(toml::Value::from("forbid")),
        "the workspace must forbid unsafe code"
    );
    expected
        .get_mut("clippy")
        .and_then(toml::Value::as_table_mut)
        .expect("[lints.clippy]")
        .insert(
            "non_send_fields_in_send_ty".to_string(),
            toml::Value::from("allow"),
        );

    assert_eq!(lints_table("crates/shared/unsafe/Cargo.toml"), expected);
}

/// The test-helper crate follows every rule of the workspace except the seven a test may break,
/// which `clippy.toml` already relaxes inside tests.
#[test]
fn test_utils_lints_differ_only_by_test_relaxations() {
    let mut expected = workspace_lints_table();
    let clippy = expected
        .get_mut("clippy")
        .and_then(toml::Value::as_table_mut)
        .expect("[lints.clippy]");
    for lint in [
        "unwrap_used",
        "expect_used",
        "panic",
        "indexing_slicing",
        "print_stdout",
        "print_stderr",
        "dbg_macro",
    ] {
        assert_eq!(
            clippy.remove(lint),
            Some(toml::Value::from("forbid")),
            "the workspace must forbid {lint}"
        );
    }

    assert_eq!(lints_table("crates/shared/test-utils/Cargo.toml"), expected);
}

/// The members whose lint table is their own, each guarded by a test of its own; every other
/// member inherits the workspace table.
const DEVIATING_MEMBERS: [&str; 2] = [
    "crates/shared/unsafe/Cargo.toml",
    "crates/shared/test-utils/Cargo.toml",
];

/// Every `Cargo.toml` under `dir`, however deep.
fn manifests_under(dir: &std::path::Path, manifests: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            manifests_under(&path, manifests);
        } else if path.file_name().is_some_and(|name| name == "Cargo.toml") {
            manifests.push(std::path::PathBuf::from(relative(&path)));
        }
    }
}

/// A member that is not declared as deviating inherits the workspace lint table whole, so a
/// crate cannot quietly weaken a lint for itself.
#[test]
fn every_other_member_inherits_the_workspace_lints() {
    let mut manifests = Vec::new();
    manifests_under(&workspace_root().join("crates"), &mut manifests);
    let inheriting: toml::Table =
        std::iter::once(("workspace".to_string(), toml::Value::from(true))).collect();
    for manifest in manifests {
        let path = manifest.display().to_string();
        if DEVIATING_MEMBERS.contains(&path.as_str()) {
            continue;
        }
        assert_eq!(
            lints_table(&path),
            inheriting,
            "{path} must inherit the workspace lints with `[lints] workspace = true`"
        );
    }
}

/// The test helpers relax lints a shipped crate must keep, so no member may depend on them
/// outside its `[dev-dependencies]`.
#[test]
fn test_utils_is_only_a_dev_dependency() {
    let mut manifests = Vec::new();
    manifests_under(&workspace_root().join("crates"), &mut manifests);
    for manifest in manifests {
        let path = manifest.display().to_string();
        let table = manifest_table(&path);
        let listed = table
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .is_some_and(|dependencies| dependencies.contains_key("cranky-test-utils"));
        assert!(
            !listed,
            "{path} lists cranky-test-utils under [dependencies]; it belongs under [dev-dependencies]"
        );
    }
}

/// The targets of the inline links of `markdown` that point into the repository, without their
/// `#fragment`; web addresses and links within the same page are left out.
fn relative_link_targets(markdown: &str) -> Vec<&str> {
    markdown
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split([')', '#']).next())
        .filter(|target| !target.is_empty() && !target.contains(':'))
        .collect()
}

#[cfg(test)]
/// Every Markdown file in `docs/agents/`, the files `AGENTS.md` sends a reader to.
fn agent_docs() -> Vec<std::path::PathBuf> {
    let docs: Vec<_> = std::fs::read_dir(workspace_root().join("docs/agents"))
        .expect("docs/agents exists")
        .map(|entry| entry.expect("Valid dir entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .collect();
    assert!(!docs.is_empty(), "the scan found no agent docs");
    docs
}

#[cfg(test)]
/// The relative links of the file at `path` that name nothing on disk.
fn broken_links(path: &std::path::Path) -> Vec<String> {
    let markdown = std::fs::read_to_string(path).expect("Failed to read file");
    let folder = path.parent().expect("A file has a folder");
    relative_link_targets(&markdown)
        .into_iter()
        .filter(|target| !folder.join(target).exists())
        .map(|target| format!("{}: {target}", relative(path)))
        .collect()
}

#[test]
fn link_scan_keeps_repository_targets_only() {
    let markdown = "[a](docs/a.md) [b](../b.md#part) [c](https://example.com/c.md) [d](#part)";
    assert_eq!(relative_link_targets(markdown), ["docs/a.md", "../b.md"]);
}

/// An agent follows the pointers of `AGENTS.md` and of the files behind it, so none may be dead.
#[test]
fn every_relative_link_of_the_agent_docs_resolves() {
    let broken: Vec<String> = agent_docs()
        .into_iter()
        .chain([workspace_root().join("AGENTS.md")])
        .flat_map(|path| broken_links(&path))
        .collect();
    assert!(broken.is_empty(), "broken links:\n{}", broken.join("\n"));
}

/// A file `AGENTS.md` does not link is one no session is told to read.
#[test]
fn agents_md_links_every_agent_doc() {
    let agents = std::fs::read_to_string(workspace_root().join("AGENTS.md"))
        .expect("Failed to read AGENTS.md");
    let linked = relative_link_targets(&agents);
    let unlinked: Vec<String> = agent_docs()
        .iter()
        .map(|path| relative(path))
        .filter(|path| !linked.contains(&path.as_str()))
        .collect();
    assert!(
        unlinked.is_empty(),
        "AGENTS.md does not link:\n{}",
        unlinked.join("\n")
    );
}
