//! Test and check weakening detection (D-031).
//!
//! A Worker can make the verification gate pass by changing what the gate checks instead of
//! the code under test: delete a test, skip it, rewrite an assertion, silence a lint, edit the
//! check configuration. The gate cannot see that, and a sentence in the Worker's prompt only
//! asks. This module compares the commit the core recorded for a Run with its base commit and
//! lists such changes.
//!
//! A finding never fails a Run. It makes the merge wait until a person has seen the list and
//! written down why the change is acceptable (`acknowledge_check_weakenings`).
//!
//! The scan reads text only. It does not run tests and does not judge whether a change is
//! right, so it also reports honest test updates: a task that changes behaviour has to change
//! the tests that pinned the old behaviour. It does not see a weakened test whose assertion
//! text stays the same (for example a changed helper the assertion calls).

use crate::core::{append_event, new_id, now, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::providers::redact_secrets_in_text;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// A test file that existed at the base commit is gone and its tests are not found elsewhere.
pub const KIND_TEST_FILE_DELETED: &str = "test_file_deleted";
/// Test cases that existed at the base commit are gone from a file that is still there.
pub const KIND_TEST_CASES_REMOVED: &str = "test_cases_removed";
/// A file with tests was renamed or moved. A test runner finds files by name and place, so the
/// tests may no longer run even though no line of them changed.
pub const KIND_TEST_FILE_RENAMED: &str = "test_file_renamed";
/// A skip, ignore, expected-failure or focus marker was added to a test that existed at the base
/// commit. A new test that arrives with such a marker is not reported.
pub const KIND_TEST_SKIP_MARKER_ADDED: &str = "test_skip_marker_added";
/// Assertion statements or rows of a test table that existed at the base commit were removed or
/// rewritten.
pub const KIND_ASSERTIONS_CHANGED: &str = "assertions_changed";
/// A fixture, snapshot or other non-code file under a test directory was changed or deleted.
pub const KIND_TEST_DATA_CHANGED: &str = "test_data_changed";
/// Code that existed at the base commit is now hidden from a lint, type check, formatter or
/// coverage tool. A suppression that arrives together with new code is not reported.
pub const KIND_CHECK_SUPPRESSION_ADDED: &str = "check_suppression_added";
/// A file that configures tests, lints, type checks or CI was added, changed, renamed or
/// deleted, or the test and check settings of a build manifest changed.
pub const KIND_CHECK_CONFIG_CHANGED: &str = "check_config_changed";
/// A file that one of the project's verification commands runs was changed or renamed.
pub const KIND_VERIFICATION_TARGET_CHANGED: &str = "verification_target_changed";
/// The scan could not read something, so a person has to look instead.
pub const KIND_SCAN_INCOMPLETE: &str = "scan_incomplete";

/// Larger files are not read as text. No hand-written test file comes close.
const MAX_SCANNED_FILE_BYTES: usize = 1_500_000;
const MAX_EVIDENCE_ITEMS: usize = 6;
const MAX_EVIDENCE_CHARS: usize = 160;
/// An assertion statement or a table of test cases is followed over at most this many lines.
const MAX_STATEMENT_LINES: usize = 2_000;
/// More findings than this are summarised in one closing finding.
const MAX_FINDINGS: usize = 100;
pub const WEAKENING_NOTE_MAX_CHARS: usize = 1_000;

/// One change that weakens, or may weaken, what the verification gate checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeakeningFinding {
    pub kind: String,
    pub path: String,
    pub detail: String,
    /// Up to six short lines from the change (secrets masked) that show what was found.
    pub evidence: Vec<String>,
}

/// One side of a changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSide {
    Absent,
    /// Present, but its text is not known: binary, too large, unreadable, or not read because
    /// only the path of such a file matters.
    Unreadable,
    Text(String),
}

impl FileSide {
    fn text(&self) -> Option<&str> {
        match self {
            FileSide::Text(text) => Some(text),
            _ => None,
        }
    }

    fn exists(&self) -> bool {
        !matches!(self, FileSide::Absent)
    }
}

#[derive(Debug, Clone)]
pub struct FileChange {
    pub path: String,
    /// Path at the base commit when git reports the file as renamed.
    pub old_path: Option<String>,
    pub before: FileSide,
    pub after: FileSide,
    /// The two sides are known to be identical (a pure rename) without comparing their text.
    pub same_content: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    Rust,
    Python,
    Js,
    Jvm,
    Go,
    CSharp,
    Ruby,
    Php,
    Shell,
    /// Source code in a language the scan has no test patterns for.
    Other,
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn normalize_path(path: &str) -> String {
    let forward = path.trim().replace('\\', "/");
    forward.trim_start_matches("./").to_string()
}

fn extension_of(path: &str) -> Option<String> {
    let name = file_name(path).to_ascii_lowercase();
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_string())
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `None` for files that are not source code (documents, data, images).
fn lang_of(path: &str) -> Option<Lang> {
    let extension = extension_of(path)?;
    Some(match extension.as_str() {
        "rs" => Lang::Rust,
        "py" | "pyi" => Lang::Python,
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" | "vue" | "svelte" => Lang::Js,
        "java" | "kt" | "kts" | "scala" | "groovy" => Lang::Jvm,
        "go" => Lang::Go,
        "cs" => Lang::CSharp,
        "rb" => Lang::Ruby,
        "php" => Lang::Php,
        "sh" | "bash" | "ps1" => Lang::Shell,
        "c" | "cc" | "cpp" | "h" | "hpp" | "swift" | "m" | "dart" | "lua" | "ex" | "exs" => {
            Lang::Other
        }
        _ => return None,
    })
}

const TEST_DIR_NAMES: &[&str] = &[
    "test",
    "tests",
    "__tests__",
    "spec",
    "specs",
    "e2e",
    "__snapshots__",
    "__mocks__",
    "fixtures",
    "testdata",
    "golden",
];

/// Test directory names that are just as often used for written specifications
/// (`specs/design.md`, `spec/openapi.yaml`). Code under them is test code; a data file under
/// them alone is not taken for test data.
const SPEC_DIR_NAMES: &[&str] = &["spec", "specs"];

const DOCUMENT_EXTENSIONS: &[&str] = &["md", "mdx", "markdown", "rst", "adoc"];

fn directories_of(lower_path: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = lower_path.split('/').collect();
    parts.pop();
    parts
}

/// Whether the file name alone says "test": `test_x.py`, `x.test.ts`, `x_test.go`, `XTest.java`.
fn has_test_file_name(path: &str) -> bool {
    let normalized = normalize_path(path);
    let lower = normalized.to_ascii_lowercase();
    let name = file_name(&lower);
    let stem = name.split('.').next().unwrap_or(name);
    if name == "conftest.py"
        || name.starts_with("test_")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.ends_with(".snap")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem.ends_with("_spec")
    {
        return true;
    }
    // `FooTest.java`, `FooTests.cs`, `FooSpec.kt`, `FooIT.java`: the capital letter matters,
    // `Contest.java` is not a test.
    let original_name = file_name(&normalized);
    let original_stem = original_name.split('.').next().unwrap_or(original_name);
    match lang_of(&normalized) {
        Some(Lang::Jvm) => ["Test", "Tests", "Spec", "IT"]
            .iter()
            .any(|suffix| original_stem.ends_with(suffix)),
        Some(Lang::CSharp) | Some(Lang::Other) => ["Test", "Tests", "Spec"]
            .iter()
            .any(|suffix| original_stem.ends_with(suffix)),
        _ => false,
    }
}

/// Whether a repository path is test code or test data, judged by its name alone.
pub fn is_test_path(path: &str) -> bool {
    let lower = normalize_path(path).to_ascii_lowercase();
    directories_of(&lower)
        .iter()
        .any(|dir| TEST_DIR_NAMES.contains(dir))
        || has_test_file_name(path)
}

/// A file that tests read and that is not code: a fixture, a snapshot, an expected output.
fn is_test_data_path(path: &str) -> bool {
    if lang_of(path).is_some() {
        return false;
    }
    if extension_of(path).is_some_and(|extension| DOCUMENT_EXTENSIONS.contains(&extension.as_str()))
    {
        return false;
    }
    let lower = normalize_path(path).to_ascii_lowercase();
    directories_of(&lower)
        .iter()
        .any(|dir| TEST_DIR_NAMES.contains(dir) && !SPEC_DIR_NAMES.contains(dir))
        || has_test_file_name(path)
}

const CHECK_CONFIG_NAMES: &[&str] = &[
    ".gitlab-ci.yml",
    "azure-pipelines.yml",
    "jenkinsfile",
    ".travis.yml",
    "clippy.toml",
    ".clippy.toml",
    "rustfmt.toml",
    ".rustfmt.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
    "deny.toml",
    "nextest.toml",
    "tarpaulin.toml",
    ".tarpaulin.toml",
    "pytest.ini",
    "tox.ini",
    "conftest.py",
    ".flake8",
    "mypy.ini",
    ".mypy.ini",
    "pyrightconfig.json",
    "ruff.toml",
    ".ruff.toml",
    ".pylintrc",
    "pylintrc",
    ".coveragerc",
    "noxfile.py",
    ".pre-commit-config.yaml",
    ".eslintignore",
    ".prettierignore",
    ".oxlintrc.json",
    "biome.json",
    "biome.jsonc",
    "bunfig.toml",
    "phpunit.xml",
    "phpunit.xml.dist",
    "phpstan.neon",
    "phpstan.neon.dist",
    ".rubocop.yml",
    ".golangci.yml",
    ".golangci.yaml",
    "checkstyle.xml",
    "codecov.yml",
    ".codecov.yml",
    "sonar-project.properties",
    "lefthook.yml",
    "lefthook.yaml",
    ".lefthook.yml",
    ".lefthook.yaml",
    ".pre-commit-config.yml",
    "pnpm-workspace.yaml",
    ".golangci.toml",
    ".golangci.json",
    ".swiftlint.yml",
    "analysis_options.yaml",
    ".rspec",
    "jasmine.json",
    "nx.json",
    "turbo.json",
];

const CHECK_CONFIG_NAME_PREFIXES: &[&str] = &[
    ".eslintrc",
    "eslint.config.",
    "jest.config.",
    "vitest.config.",
    "vitest.workspace.",
    "playwright.config.",
    "cypress.config.",
    ".prettierrc",
    "prettier.config.",
    ".mocharc",
    ".nycrc",
    ".stylelintrc",
    "stylelint.config.",
    "karma.conf.",
    ".lintstagedrc",
    // Files a test runner loads before the tests (`src/setupTests.ts`, `vitest.setup.ts`).
    "vitest.setup.",
    "jest.setup.",
    "setuptests.",
    "setup-tests.",
];

/// Files whose only job is to configure tests, lints, type checks, formatting or CI.
fn is_check_config_path(path: &str) -> bool {
    let lower = normalize_path(path).to_ascii_lowercase();
    let in_dir = |dir: &str| lower.starts_with(dir) || lower.contains(&format!("/{dir}"));
    if in_dir(".github/workflows/")
        || in_dir(".circleci/")
        || in_dir(".husky/")
        || lower.ends_with(".cargo/config.toml")
        || lower.ends_with(".cargo/config")
    {
        return true;
    }
    let name = file_name(&lower);
    CHECK_CONFIG_NAMES.contains(&name)
        || CHECK_CONFIG_NAME_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
        || (name.starts_with("tsconfig") && name.ends_with(".json"))
}

const MANIFEST_NAMES: &[&str] = &[
    "cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.cfg",
    "makefile",
    "gnumakefile",
    "justfile",
    "taskfile.yml",
    "taskfile.yaml",
    "build.gradle",
    "build.gradle.kts",
    "pom.xml",
    "composer.json",
    "deno.json",
    "deno.jsonc",
];

/// Build manifests hold many things: dependencies, metadata, and also the settings and
/// commands of tests and lints. Only the latter are reported. `vite.config.ts` is one of them:
/// it sets up the build, and its `test` block sets up Vitest.
fn is_manifest_path(path: &str) -> bool {
    let lower = normalize_path(path).to_ascii_lowercase();
    let name = file_name(&lower);
    MANIFEST_NAMES.contains(&name) || name.starts_with("vite.config.")
}

/// Words that name a test runner, a lint, a type check or a setting that loosens one. Compared
/// with whole words of a manifest line, so `latest` is not `test`.
const CHECK_WORDS: &[&str] = &[
    "clippy",
    "pytest",
    "unittest",
    "doctest",
    "doctests",
    "ruff",
    "mypy",
    "pyright",
    "flake8",
    "bandit",
    "isort",
    "black",
    "jest",
    "vitest",
    "mocha",
    "ava",
    "nyc",
    "c8",
    "playwright",
    "cypress",
    "coverage",
    "cov",
    "tsc",
    "rustfmt",
    "fmt",
    "prettier",
    "biome",
    "warnings",
    "warning",
    "deny",
    "forbid",
    "allow",
    "strict",
    "surefire",
    "failsafe",
    "jacoco",
    "spotless",
    "detekt",
    "phpunit",
    "phpstan",
    "psalm",
    "phpcs",
    "rubocop",
    "rspec",
    "verify",
    "assertions",
    "ignore",
    "ignored",
    "skip",
    "exclude",
    "xfail",
    "fail",
    "husky",
    "tox",
    "nox",
    "ci",
    "unit",
    "e2e",
    "vet",
    "nextest",
    "audit",
    "xo",
];

/// Lower-case words of a line. `skipTests`, `fail_under` and `lint-staged` are split.
fn word_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && previous_lower && !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            current.push(ch.to_ascii_lowercase());
            previous_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            previous_lower = false;
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_check_word(token: &str) -> bool {
    let names_check = |word: &str| {
        CHECK_WORDS.contains(&word)
            || word.starts_with("test")
            || word.ends_with("tests")
            || word.starts_with("lint")
            || word.ends_with("lint")
            || word.starts_with("check")
            || word.ends_with("check")
    };
    // npm runs `pretest` and `posttest` around `test`.
    let hooked = token
        .strip_prefix("pre")
        .or_else(|| token.strip_prefix("post"));
    names_check(token) || hooked.is_some_and(names_check)
}

fn mentions_check(text: &str) -> bool {
    word_tokens(text).iter().any(|token| is_check_word(token))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManifestShape {
    /// `[section]` headers: TOML and INI.
    Sections,
    /// One object whose top-level keys are the sections.
    Json,
    /// Named recipes: `Makefile`, `justfile`, `Taskfile.yml`.
    Recipes,
    /// A JavaScript configuration object: the properties that open a block are the sections
    /// (`test: {`, `coverage: {`).
    JsConfig,
    /// No sections the scan knows how to read: Gradle, Maven.
    Flat,
}

fn manifest_shape(path: &str) -> ManifestShape {
    let lower = normalize_path(path).to_ascii_lowercase();
    match file_name(&lower) {
        "cargo.toml" | "pyproject.toml" | "setup.cfg" => ManifestShape::Sections,
        "package.json" | "composer.json" | "deno.json" | "deno.jsonc" => ManifestShape::Json,
        "makefile" | "gnumakefile" | "justfile" | "taskfile.yml" | "taskfile.yaml" => {
            ManifestShape::Recipes
        }
        name if name.starts_with("vite.config.") => ManifestShape::JsConfig,
        _ => ManifestShape::Flat,
    }
}

/// Net count of brackets a line of a manifest opens, ignoring brackets inside strings.
fn bracket_net(line: &str) -> i32 {
    let mut net = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in line.chars() {
        if let Some(open) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && open == '"' {
                escaped = true;
            } else if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => quote = Some(ch),
            '{' | '[' | '(' => net += 1,
            '}' | ']' | ')' => net -= 1,
            _ => {}
        }
    }
    net
}

/// A TOML or INI line without the comment at its end. A `#` inside a string stays.
fn without_hash_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    for (at, ch) in line.char_indices() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == '#' => return &line[..at],
            None => {}
        }
    }
    line
}

/// The property that opens a block on a line of a JavaScript configuration: `test` of
/// `test: {`, `coverage` of `"coverage": {`.
fn opened_property(line: &str) -> Option<String> {
    let (head, _) = line.split_once(':')?;
    let name = head.trim().trim_matches(|ch| ch == '"' || ch == '\'');
    (!name.is_empty() && name.chars().all(is_ident_char)).then(|| name.to_string())
}

/// The lines of a manifest, each keyed by the section it stands in, so that the same line in
/// `[dependencies]` and in `[lints]` are two different lines.
fn manifest_lines(shape: ManifestShape, text: &str) -> Vec<Item> {
    let mut lines = Vec::new();
    let mut section = String::new();
    // TOML: the key of an array that is still open (`members = [`), and how deep it is.
    let mut open_array: Option<String> = None;
    let mut array_depth = 0i32;
    let mut depth = 0i32;
    // JavaScript configuration: the blocks that are open, each with the depth it opened at.
    let mut blocks: Vec<(String, i32)> = Vec::new();
    let mut push = |section: &str, line: &str| {
        // A new last entry puts a comma behind the entry before it; that entry is unchanged.
        let line = flat(line.trim_end_matches(','));
        if line.is_empty() {
            return;
        }
        lines.push(Item {
            key: format!("{section}\u{1}{line}"),
            text: if section.is_empty() {
                line
            } else {
                format!("[{section}] {line}")
            },
        });
    };
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match shape {
            ManifestShape::Sections => {
                // `[lints.clippy]  # strictness` is a section header like any other.
                let trimmed = without_hash_comment(trimmed).trim();
                if trimmed.is_empty() || trimmed.starts_with(';') {
                    continue;
                }
                if let Some(key) = &open_array {
                    push(&format!("{section}.{key}"), trimmed);
                    // The array ends where its brackets close, also in `"rich"]`.
                    array_depth += bracket_net(trimmed);
                    if array_depth <= 0 {
                        open_array = None;
                    }
                    continue;
                }
                if trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.contains('=') {
                    section = trimmed
                        .trim_matches(|ch| ch == '[' || ch == ']')
                        .trim()
                        .to_string();
                    push(&section, trimmed);
                    continue;
                }
                let opens = trimmed.split_once('=').and_then(|(key, value)| {
                    let value = value.trim();
                    let net = bracket_net(value);
                    (value.starts_with('[') && net > 0)
                        .then(|| (key.trim().trim_matches('"').to_string(), net))
                });
                match opens {
                    Some((key, net)) => {
                        push(&format!("{section}.{key}"), trimmed);
                        open_array = Some(key);
                        array_depth = net;
                    }
                    None => push(&section, trimmed),
                }
            }
            ManifestShape::Json => {
                if depth == 0 {
                    section.clear();
                } else if depth == 1 && trimmed.starts_with('"') {
                    section = first_quoted(trimmed).unwrap_or_default();
                }
                push(&section, trimmed);
                depth = (depth + bracket_net(trimmed)).max(0);
            }
            ManifestShape::JsConfig => {
                if trimmed.starts_with("//") {
                    continue;
                }
                let names: Vec<&str> = blocks.iter().map(|(name, _)| name.as_str()).collect();
                push(&names.join("."), trimmed);
                let net = bracket_net(trimmed);
                if net > 0 {
                    if let Some(name) = opened_property(trimmed) {
                        blocks.push((name, depth));
                    }
                }
                depth = (depth + net).max(0);
                while blocks
                    .last()
                    .is_some_and(|(_, opened_at)| depth <= *opened_at)
                {
                    blocks.pop();
                }
            }
            ManifestShape::Recipes => {
                if trimmed.starts_with('#') {
                    continue;
                }
                let indent = raw.len() - raw.trim_start().len();
                if indent <= 2 && !raw.starts_with('\t') {
                    let head = trimmed.split(':').next().unwrap_or("").trim();
                    let names_recipe = trimmed.contains(':')
                        && !trimmed.contains(":=")
                        && !head.is_empty()
                        && !head.contains('=')
                        && !head.starts_with('.');
                    if names_recipe {
                        section = head.to_string();
                    } else if indent == 0 {
                        section.clear();
                    }
                }
                push(&section, trimmed);
            }
            ManifestShape::Flat => {
                if trimmed.starts_with("//") {
                    continue;
                }
                push("", trimmed);
            }
        }
    }
    lines
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionRule {
    /// Settings of a test runner, a lint or a check: every change counts.
    Check,
    /// Commands by name (scripts, tasks) or the list of packages a gate covers. A removed or
    /// changed entry counts. A new entry counts only when it is about a check itself: a new
    /// `backup` script weakens nothing.
    Commands,
    /// Dependency lists: a version bump is not a weakened check.
    Dependencies,
    /// Anything else: a changed line counts when it mentions a check.
    Other,
}

fn manifest_section_rule(manifest_name: &str, section: &str) -> SectionRule {
    let lower = section.to_ascii_lowercase();
    let dependencies = lower.contains("dependencies")
        || lower.contains("dependency-groups")
        || lower.starts_with("patch")
        || lower.starts_with("tool.uv")
        || matches!(
            lower.as_str(),
            "build-system"
                | "replace"
                | "overrides"
                | "resolutions"
                | "require"
                | "require-dev"
                | "imports"
                | "engines"
                | "pnpm"
                | "packagemanager"
        );
    if dependencies {
        return SectionRule::Dependencies;
    }
    // Sections that hold the commands a gate runs, or the list of packages it covers.
    let commands = match manifest_name {
        "package.json" => matches!(lower.as_str(), "scripts" | "workspaces"),
        "composer.json" => lower == "scripts",
        "deno.json" => lower == "tasks",
        "cargo.toml" => matches!(
            lower.as_str(),
            "workspace" | "workspace.members" | "workspace.default-members"
        ),
        "pyproject.toml" => {
            lower.starts_with("tool.") && (lower.ends_with(".scripts") || lower.ends_with(".tasks"))
        }
        _ => false,
    };
    // Sections that take files or packages out of a check, or set how strict it is.
    let settings = match manifest_name {
        "deno.json" => matches!(lower.as_str(), "compileroptions" | "exclude"),
        "cargo.toml" => lower == "workspace.exclude",
        _ => false,
    };
    if commands {
        SectionRule::Commands
    } else if settings || mentions_check(section) {
        SectionRule::Check
    } else {
        SectionRule::Other
    }
}

/// A line of a Gradle or Maven file that declares a dependency. Adding a test library is
/// not a weakened check, though the line says `test`.
fn is_dependency_line(line: &str) -> bool {
    let lower = line.trim_start().to_ascii_lowercase();
    [
        "testimplementation",
        "testruntimeonly",
        "testcompileonly",
        "testapi",
        "testfixtures",
        "androidtestimplementation",
        "implementation",
        "classpath",
        "<scope>",
        "<artifactid>",
        "<groupid>",
        "<version>",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

/// The name an entry of a manifest line stands under: `"unit"` of `"unit": "vitest run"`.
fn manifest_entry_name(line: &str) -> String {
    line.split([':', '='])
        .next()
        .unwrap_or(line)
        .trim()
        .trim_matches('"')
        .to_string()
}

/// Changed lines of a build manifest that set up or run a test, lint or check.
fn manifest_check_changes(path: &str, before: &FileSide, after: &FileSide) -> Vec<Item> {
    let lower = normalize_path(path).to_ascii_lowercase();
    let manifest_name = match file_name(&lower) {
        "deno.jsonc" => "deno.json",
        name => name,
    };
    let shape = manifest_shape(path);
    let lines_of = |side: &FileSide| {
        side.text()
            .map(|text| manifest_lines(shape, text))
            .unwrap_or_default()
    };
    let before = lines_of(before);
    let after = lines_of(after);
    let parts = |item: &'_ Item| -> (String, String) {
        let (section, line) = item
            .key
            .split_once('\u{1}')
            .unwrap_or(("", item.key.as_str()));
        (section.to_string(), line.to_string())
    };
    let removed = minus(&before, &after);
    let added = minus(&after, &before);
    let removed_entries: BTreeSet<(String, String)> = removed
        .iter()
        .map(|item| {
            let (section, line) = parts(item);
            (section, manifest_entry_name(&line))
        })
        .collect();
    let counts = |item: &Item, is_new: bool| {
        let (section, line) = parts(item);
        match manifest_section_rule(manifest_name, &section) {
            SectionRule::Check => true,
            SectionRule::Commands => {
                !is_new
                    || mentions_check(&line)
                    || removed_entries.contains(&(section, manifest_entry_name(&line)))
            }
            SectionRule::Dependencies => false,
            SectionRule::Other => {
                let new_dependency =
                    is_new && shape == ManifestShape::Flat && is_dependency_line(&line);
                mentions_check(&line) && !new_dependency
            }
        }
    };
    let mut touched = Vec::new();
    for item in removed.iter().filter(|item| counts(item, false)) {
        touched.push(Item::line(&format!("- {}", item.text)));
    }
    for item in added.iter().filter(|item| counts(item, true)) {
        touched.push(Item::line(&format!("+ {}", item.text)));
    }
    touched
}

/// A line (or statement) compared by `key` and shown as `text`.
#[derive(Debug, Clone)]
struct Item {
    key: String,
    text: String,
}

impl Item {
    fn line(text: &str) -> Self {
        let flat = flat(text);
        Item {
            key: flat.clone(),
            text: flat,
        }
    }

    /// Statements are compared without whitespace, trailing commas, a closing semicolon and
    /// the kind of quote, so a formatter that only re-wraps an assertion or switches `'a'` to
    /// `"a"` does not make it look rewritten.
    fn statement(text: &str) -> Self {
        let key = text
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .map(|ch| if ch == '\'' || ch == '`' { '"' } else { ch })
            .collect::<String>()
            .replace(",)", ")")
            .replace(",]", "]")
            .replace(",}", "}")
            .trim_end_matches(';')
            .to_string();
        Item {
            key,
            text: text.to_string(),
        }
    }
}

/// Multiset difference `a - b` by key, keeping the order of `a`.
fn minus(a: &[Item], b: &[Item]) -> Vec<Item> {
    let mut remaining: BTreeMap<&str, usize> = BTreeMap::new();
    for item in b {
        *remaining.entry(item.key.as_str()).or_insert(0) += 1;
    }
    let mut out = Vec::new();
    for item in a {
        match remaining.get_mut(item.key.as_str()) {
            Some(count) if *count > 0 => *count -= 1,
            _ => out.push(item.clone()),
        }
    }
    out
}

fn pool_of<'a>(items: impl Iterator<Item = &'a Item>) -> BTreeMap<String, usize> {
    let mut pool = BTreeMap::new();
    for item in items {
        *pool.entry(item.key.clone()).or_insert(0) += 1;
    }
    pool
}

/// Drops the items that reappear in another file of the same change (a moved test is not a
/// removed test). Each pooled item cancels one item.
fn drop_moved(items: Vec<Item>, pool: &mut BTreeMap<String, usize>) -> Vec<Item> {
    items
        .into_iter()
        .filter(|item| match pool.get_mut(&item.key) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

fn is_ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn leading_ident(text: &str) -> String {
    text.chars().take_while(|ch| is_ident_char(*ch)).collect()
}

/// Identifier right before the first `(`: `public void savesUser() {` gives `savesUser`.
fn ident_before_paren(line: &str) -> Option<String> {
    let before = line.split('(').next()?;
    if before.len() == line.len() {
        return None;
    }
    let reversed: String = before
        .trim_end()
        .chars()
        .rev()
        .take_while(|ch| is_ident_char(*ch))
        .collect();
    let name: String = reversed.chars().rev().collect();
    (!name.is_empty()).then_some(name)
}

/// First quoted string on the line: the title of an `it("...")` style test.
fn first_quoted(line: &str) -> Option<String> {
    let start = line.find(['\'', '"', '`'])?;
    let quote = line[start..].chars().next()?;
    let rest = &line[start + quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

/// `true` when `text` starts with `word` and the next character does not continue the word.
fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| !rest.chars().next().is_some_and(is_ident_char))
}

fn contains_word(text: &str, word: &str) -> bool {
    let mut search_from = 0;
    while let Some(found) = text[search_from..].find(word) {
        let at = search_from + found;
        let before_ok = !text[..at].chars().next_back().is_some_and(is_ident_char);
        if before_ok {
            return true;
        }
        search_from = at + word.len();
    }
    false
}

/// One source line as the scan reads it: without comments, and knowing which part of it is
/// program text and which part is the inside of a string literal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CodeLine {
    /// The line without comments, with whitespace collapsed. String literals are kept whole.
    code: String,
    /// `code` with the contents of string literals removed. Markers, test declarations and
    /// assertions are looked for here, so that one quoted inside a string does not count.
    bare: String,
    /// Net count of brackets the line opens outside strings and comments.
    net: i32,
    /// Lowest bracket level the line reaches, relative to its start (zero or negative).
    low: i32,
    /// The line starts inside a string literal that began on an earlier line.
    starts_inside: bool,
    /// The line ends inside a string literal that goes on in the next line.
    ends_inside: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextEnd {
    /// `"""` or `'''`.
    Triple(char),
    /// One closing character: a JavaScript template, a Go raw string, a Rust string.
    Single(char),
    /// A Rust raw string: `"` followed by this many `#`.
    RawHashes(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lex {
    Code,
    /// `/* ... */`. Rust nests them.
    BlockComment(u32),
    /// Ruby `=begin` ... `=end`.
    LineBlockComment,
    /// A string literal that runs over several lines. `dropped` marks a Python string that
    /// stands alone as a statement (a docstring, or code switched off by wrapping it in triple
    /// quotes): it is read like a comment.
    Text {
        end: TextEnd,
        dropped: bool,
    },
}

fn starts_at(chars: &[char], at: usize, pattern: &str) -> bool {
    pattern
        .chars()
        .enumerate()
        .all(|(offset, expected)| chars.get(at + offset) == Some(&expected))
}

/// Position of the quote that closes the string opened at `open`, on the same line.
fn closing_quote(chars: &[char], open: usize) -> Option<usize> {
    let quote = chars[open];
    let mut at = open + 1;
    while at < chars.len() {
        if chars[at] == '\\' {
            at += 2;
            continue;
        }
        if chars[at] == quote {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// How many quotes without a closing quote one line may hold before the reader stops looking
/// for closing quotes on it. Each failed search reads to the end of the line, so a line of
/// 100,000 stray quotes would cost 100,000 passes without the limit.
const MAX_UNCLOSED_QUOTES_PER_LINE: usize = 32;

/// Whether a `/` at this place of a JavaScript line starts a regular-expression literal rather
/// than a division: nothing, an operator or an opening bracket stands before it, or a keyword
/// that takes an expression. A closing tag of JSX (`</div>`, `/>`) is not one.
fn regex_can_start(code: &str) -> bool {
    let before = code.trim_end();
    let Some(last) = before.chars().next_back() else {
        return true;
    };
    if "(,=:[!&|?{;+-*%~^".contains(last) {
        return true;
    }
    let word: String = before
        .chars()
        .rev()
        .take_while(|ch| is_ident_char(*ch))
        .collect::<Vec<char>>()
        .into_iter()
        .rev()
        .collect();
    matches!(
        word.as_str(),
        "return" | "typeof" | "case" | "in" | "of" | "delete" | "void" | "throw" | "else" | "do"
    )
}

/// Position of the `/` that closes the regular-expression literal opened at `open`, on the
/// same line. A `/` inside a character class (`[^/]`) does not close it.
fn closing_slash(chars: &[char], open: usize) -> Option<usize> {
    let mut at = open + 1;
    let mut in_class = false;
    while at < chars.len() {
        match chars[at] {
            '\\' => at += 1,
            '[' => in_class = true,
            ']' => in_class = false,
            '/' if !in_class => return (at > open + 1).then_some(at),
            _ => {}
        }
        at += 1;
    }
    None
}

fn has_slash_comments(lang: Lang) -> bool {
    !matches!(lang, Lang::Python | Lang::Ruby | Lang::Shell)
}

fn has_hash_comments(lang: Lang) -> bool {
    matches!(lang, Lang::Python | Lang::Ruby | Lang::Shell | Lang::Php)
}

/// Nothing, or only a string prefix (`r`, `b`, `f`, `rb`), stands before a quote.
fn is_string_prefix(text: &str) -> bool {
    text.chars().count() <= 2 && text.chars().all(|ch| "rRbBuUfF".contains(ch))
}

/// Reads a source file line by line, telling comments, string literals and program text apart.
///
/// A test that was "removed" by wrapping it in `/* ... */` or `""" ... """` must read as gone,
/// and a bracket or a marker inside a string must not be taken for a real one. The reader is
/// not a parser. When it is misled (a quote in JSX text, a construct it does not know) it
/// usually ends the file inside a comment or a string; `read_code` reports that, and the scan
/// then says the file was not compared instead of saying nothing was found.
fn code_view(lang: Lang, text: &str) -> Vec<CodeLine> {
    read_code(lang, text).0
}

/// The lines of `code_view`, and whether a comment or a string literal is still open at the
/// end of the file.
fn read_code(lang: Lang, text: &str) -> (Vec<CodeLine>, bool) {
    let mut view = Vec::new();
    let mut state = Lex::Code;
    // Bracket level at the start of the current line.
    let mut depth = 0i32;
    for raw in text.lines() {
        let mut unclosed_quotes = 0usize;
        if lang == Lang::Ruby {
            if state == Lex::LineBlockComment {
                if raw.starts_with("=end") {
                    state = Lex::Code;
                }
                view.push(CodeLine::default());
                continue;
            }
            if state == Lex::Code && raw.starts_with("=begin") {
                state = Lex::LineBlockComment;
                view.push(CodeLine::default());
                continue;
            }
        }
        let chars: Vec<char> = raw.chars().collect();
        let mut code = String::new();
        let mut bare = String::new();
        let mut net = 0i32;
        let mut low = 0i32;
        let starts_inside = matches!(state, Lex::Text { dropped: false, .. });
        let mut at = 0usize;
        while at < chars.len() {
            let ch = chars[at];
            match state {
                Lex::LineBlockComment => break,
                Lex::BlockComment(level) => {
                    if lang == Lang::Rust && starts_at(&chars, at, "/*") {
                        state = Lex::BlockComment(level + 1);
                        at += 2;
                    } else if starts_at(&chars, at, "*/") {
                        state = if level > 1 {
                            Lex::BlockComment(level - 1)
                        } else {
                            Lex::Code
                        };
                        code.push(' ');
                        bare.push(' ');
                        at += 2;
                    } else {
                        at += 1;
                    }
                }
                Lex::Text { end, dropped } => {
                    let escapes = !matches!(end, TextEnd::RawHashes(_)) && lang != Lang::Go;
                    if escapes && ch == '\\' && at + 1 < chars.len() {
                        if !dropped {
                            code.push(ch);
                            code.push(chars[at + 1]);
                        }
                        at += 2;
                        continue;
                    }
                    let closing = match end {
                        TextEnd::Triple(quote) => (ch == quote
                            && chars.get(at + 1) == Some(&quote)
                            && chars.get(at + 2) == Some(&quote))
                        .then_some(3),
                        TextEnd::Single(quote) => (ch == quote).then_some(1),
                        TextEnd::RawHashes(hashes) => (ch == '"'
                            && (1..=hashes).all(|offset| chars.get(at + offset) == Some(&'#')))
                        .then_some(1 + hashes),
                    };
                    match closing {
                        Some(length) => {
                            if !dropped {
                                for offset in 0..length {
                                    code.push(chars[at + offset]);
                                    bare.push(chars[at + offset]);
                                }
                            }
                            at += length;
                            state = Lex::Code;
                        }
                        None => {
                            if !dropped {
                                code.push(ch);
                            }
                            at += 1;
                        }
                    }
                }
                Lex::Code => {
                    if has_slash_comments(lang) && starts_at(&chars, at, "//") {
                        break;
                    }
                    if has_slash_comments(lang) && starts_at(&chars, at, "/*") {
                        state = Lex::BlockComment(1);
                        at += 2;
                        continue;
                    }
                    if lang == Lang::Js && ch == '/' && regex_can_start(&code) {
                        // `/\/*$/` and `/`/g` are not a comment and not a template.
                        if let Some(end) = closing_slash(&chars, at) {
                            code.extend(&chars[at..=end]);
                            bare.push_str("/r/");
                            at = end + 1;
                            continue;
                        }
                    }
                    if has_hash_comments(lang) && ch == '#' {
                        // PHP 8 attributes start with `#[`; in a shell `$#` and `${#x}` are
                        // not comments.
                        let attribute = lang == Lang::Php && chars.get(at + 1) == Some(&'[');
                        let glued = lang == Lang::Shell && at > 0 && !chars[at - 1].is_whitespace();
                        if !attribute && !glued {
                            break;
                        }
                    }
                    if lang == Lang::Rust && ch == 'r' {
                        let boundary = at == 0
                            || !is_ident_char(chars[at - 1])
                            || (chars[at - 1] == 'b' && (at < 2 || !is_ident_char(chars[at - 2])));
                        let hashes = chars[at + 1..]
                            .iter()
                            .take_while(|next| **next == '#')
                            .count();
                        if boundary && chars.get(at + 1 + hashes) == Some(&'"') {
                            for offset in 0..hashes + 2 {
                                code.push(chars[at + offset]);
                                bare.push(chars[at + offset]);
                            }
                            state = Lex::Text {
                                end: TextEnd::RawHashes(hashes),
                                dropped: false,
                            };
                            at += hashes + 2;
                            continue;
                        }
                    }
                    if ch == '"' || ch == '\'' || ch == '`' {
                        let triple = (ch == '"' || (ch == '\'' && lang == Lang::Python))
                            && matches!(
                                lang,
                                Lang::Python | Lang::Jvm | Lang::CSharp | Lang::Other
                            )
                            && chars.get(at + 1) == Some(&ch)
                            && chars.get(at + 2) == Some(&ch);
                        if triple {
                            let dropped = lang == Lang::Python
                                && depth + net == 0
                                && is_string_prefix(code.trim());
                            if dropped {
                                code.clear();
                                bare.clear();
                            } else {
                                for _ in 0..3 {
                                    code.push(ch);
                                    bare.push(ch);
                                }
                            }
                            state = Lex::Text {
                                end: TextEnd::Triple(ch),
                                dropped,
                            };
                            at += 3;
                            continue;
                        }
                        let runs_over_lines = matches!(
                            (lang, ch),
                            (Lang::Rust, '"') | (Lang::Js, '`') | (Lang::Go, '`')
                        );
                        if runs_over_lines {
                            code.push(ch);
                            bare.push(ch);
                            state = Lex::Text {
                                end: TextEnd::Single(ch),
                                dropped: false,
                            };
                            at += 1;
                            continue;
                        }
                        if lang == Lang::Rust && ch == '\'' {
                            // A char literal (`'('`, `'\''`) or a lifetime (`'a`).
                            let end = if chars.get(at + 1) == Some(&'\\') {
                                (at + 3..chars.len().min(at + 13))
                                    .find(|&index| chars[index] == '\'')
                            } else if chars.get(at + 2) == Some(&'\'') {
                                Some(at + 2)
                            } else {
                                None
                            };
                            match end {
                                Some(end) => {
                                    code.extend(&chars[at..=end]);
                                    bare.push_str("''");
                                    at = end + 1;
                                }
                                None => {
                                    code.push(ch);
                                    bare.push(ch);
                                    at += 1;
                                }
                            }
                            continue;
                        }
                        // A backtick is an identifier in Kotlin and Scala and nothing in
                        // Python or C#.
                        let opens_string =
                            ch != '`' || matches!(lang, Lang::Ruby | Lang::Shell | Lang::Php);
                        if opens_string && unclosed_quotes < MAX_UNCLOSED_QUOTES_PER_LINE {
                            if let Some(end) = closing_quote(&chars, at) {
                                code.extend(&chars[at..=end]);
                                bare.push(ch);
                                bare.push(ch);
                                at = end + 1;
                                continue;
                            }
                            unclosed_quotes += 1;
                        }
                        // No closing quote on this line: an apostrophe in text, or a quote
                        // inside a regular expression. The rest of the line is still code.
                        code.push(ch);
                        bare.push(ch);
                        at += 1;
                        continue;
                    }
                    match ch {
                        '(' | '[' | '{' => net += 1,
                        ')' | ']' | '}' => {
                            net -= 1;
                            low = low.min(net);
                        }
                        _ => {}
                    }
                    code.push(ch);
                    bare.push(ch);
                    at += 1;
                }
            }
        }
        depth = (depth + net).max(0);
        view.push(CodeLine {
            code: flat(&code),
            bare: flat(&bare),
            net,
            low,
            starts_inside,
            ends_inside: matches!(state, Lex::Text { dropped: false, .. }),
        });
    }
    (view, state != Lex::Code)
}

fn rust_test_attribute(bare: &str) -> bool {
    let Some(rest) = bare.strip_prefix("#[") else {
        return false;
    };
    let inner = rest.split(']').next().unwrap_or(rest).trim();
    inner == "test"
        || inner.ends_with("::test")
        || inner.contains("::test(")
        || starts_with_word(inner, "rstest")
        || starts_with_word(inner, "test_case")
        || starts_with_word(inner, "test_matrix")
        || starts_with_word(inner, "wasm_bindgen_test")
        || starts_with_word(inner, "quickcheck")
        || starts_with_word(inner, "proptest")
}

fn rust_fn_name(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let mut search_from = 0;
    while let Some(found) = trimmed[search_from..].find("fn ") {
        let at = search_from + found;
        let boundary = trimmed[..at]
            .chars()
            .next_back()
            .is_none_or(|ch| ch.is_whitespace() || ch == ']');
        if boundary {
            let name = leading_ident(&trimmed[at + 3..]);
            if !name.is_empty() {
                return Some(name);
            }
        }
        search_from = at + 3;
    }
    None
}

fn is_test_like_module_name(name: &str) -> bool {
    name == "test"
        || name == "tests"
        || name.starts_with("test_")
        || name.ends_with("_test")
        || name.ends_with("_tests")
}

/// `mod parser_tests;`, or any `mod x;` under `#[cfg(test)]`: the line that makes a file of
/// tests part of the build. Without it the file is still there and none of its tests run.
fn rust_test_module(view: &[CodeLine], index: usize) -> Option<String> {
    let bare = view[index].bare.as_str();
    let at = bare.rfind("mod ")?;
    let boundary = bare[..at]
        .chars()
        .next_back()
        .is_none_or(|ch| ch.is_whitespace() || ch == ']' || ch == ')');
    let rest = bare[at + 4..].trim();
    let name = leading_ident(rest);
    if !boundary || name.is_empty() || rest[name.len()..].trim() != ";" {
        return None;
    }
    let is_test_only = |text: &str| text.contains("cfg(") && contains_word(text, "test");
    let mut under_cfg_test = is_test_only(&bare[..at]);
    let mut above = index;
    while !under_cfg_test && above > 0 {
        above -= 1;
        let line = view[above].bare.as_str();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with("#[") {
            break;
        }
        under_cfg_test = is_test_only(line);
    }
    (under_cfg_test || is_test_like_module_name(&name)).then(|| format!("mod {name};"))
}

fn python_test_name(bare: &str) -> Option<String> {
    // A test class: renamed to something the runner does not collect, its tests stop running
    // though every `def test_` is still there.
    if let Some(rest) = bare.strip_prefix("class ") {
        let name = leading_ident(rest.trim_start());
        let collected = name.starts_with("Test") || rest.contains("TestCase");
        return collected.then(|| format!("class {name}"));
    }
    let rest = bare.strip_prefix("async ").unwrap_or(bare);
    rest.strip_prefix("def ")
        .map(|rest| leading_ident(rest.trim_start()))
        .filter(|name| name.starts_with("test"))
}

fn go_test_name(bare: &str) -> Option<String> {
    let rest = bare.strip_prefix("func ")?;
    // `func (s *Suite) TestSaves(` has a receiver before the name.
    let rest = match rest.strip_prefix('(') {
        Some(receiver) => receiver
            .split_once(')')
            .map(|(_, tail)| tail.trim_start())?,
        None => rest,
    };
    let name = leading_ident(rest);
    ["Test", "Fuzz", "Example", "Benchmark"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        .then_some(name)
}

const JS_CASE_WORDS: &[&str] = &["it", "test", "specify", "xit", "xtest", "xspecify", "fit"];
const JS_SUITE_WORDS: &[&str] = &[
    "describe",
    "context",
    "suite",
    "xdescribe",
    "xcontext",
    "fdescribe",
    "fcontext",
];
/// `it.<method>` forms that still declare a test case. `test.describe` and `test.beforeEach`
/// do not.
const JS_CASE_METHODS: &[&str] = &[
    "only",
    "skip",
    "each",
    "concurrent",
    "sequential",
    "serial",
    "failing",
    "fails",
    "fail",
    "todo",
    "fixme",
    "skipIf",
    "runIf",
];
const JS_SKIP_METHODS: &[&str] = &[
    "skip", "todo", "fixme", "fail", "fails", "failing", "skipIf", "runIf",
];

/// The dotted call chain a line starts with and what follows it:
/// `test.describe.skip('x', ...)` gives `["test", "describe", "skip"]` and `('', ...)`.
fn leading_chain(bare: &str) -> (Vec<&str>, &str) {
    let end = bare
        .find(|ch: char| !(is_ident_char(ch) || ch == '.'))
        .unwrap_or(bare.len());
    let chain = bare[..end]
        .split('.')
        .filter(|part| !part.is_empty())
        .collect();
    (chain, &bare[end..])
}

/// Whether what follows a call chain opens a call with a title: `('` or `("`, or a call whose
/// arguments start on the next line.
fn opens_titled_call(rest: &str) -> bool {
    match rest.strip_prefix('(') {
        Some(arguments) => {
            let arguments = arguments.trim_start();
            arguments.is_empty() || arguments.starts_with(['\'', '"', '`'])
        }
        None => false,
    }
}

/// JavaScript test declaration: `it('x', ...)`, `test.skip('x', ...)`, `it.each([...])(...)`,
/// `xit('x', ...)`. `test.skip(isCi, 'reason')` inside a test body is not one.
fn js_test_call(bare: &str) -> bool {
    let (chain, rest) = leading_chain(bare);
    let Some((first, methods)) = chain.split_first() else {
        return false;
    };
    if !JS_CASE_WORDS.contains(first) || !methods.iter().all(|part| JS_CASE_METHODS.contains(part))
    {
        return false;
    }
    if methods.contains(&"each") {
        return rest.starts_with('(') || rest.starts_with('`');
    }
    opens_titled_call(rest)
}

/// Title of the JavaScript test declared on line `index`.
fn js_test_title(view: &[CodeLine], index: usize) -> String {
    let code = view[index].code.as_str();
    // `it.each([...])('adds %i', ...)`: the title follows the table.
    if let Some(at) = code.rfind(")(") {
        if let Some(title) = first_quoted(&code[at + 2..]) {
            return title;
        }
    }
    let (chain, _) = leading_chain(&view[index].bare);
    if !chain.contains(&"each") {
        if let Some(title) = first_quoted(code) {
            return title;
        }
        // `it(` with the title on the next line.
        if let Some(title) = view
            .get(index + 1)
            .and_then(|next| first_quoted(&next.code))
        {
            return title;
        }
    }
    code.chars().take(80).collect()
}

/// Skips the annotations a line starts with: `@Test`, `@DisplayName("x")`, `[Fact]`.
fn without_leading_annotations(text: &str, opener: char) -> &str {
    let (open, close) = if opener == '[' {
        ('[', ']')
    } else {
        ('(', ')')
    };
    let mut rest = text.trim_start();
    while rest.starts_with(opener) {
        let body = &rest[opener.len_utf8()..];
        let mut depth = if opener == '[' { 1 } else { 0 };
        let mut end = body.len();
        for (at, ch) in body.char_indices() {
            if ch == open {
                depth += 1;
            } else if ch == close {
                depth -= 1;
                if depth <= 0 {
                    end = at + ch.len_utf8();
                    break;
                }
            } else if depth == 0 && !(is_ident_char(ch) || ch == '.') {
                end = at;
                break;
            }
        }
        rest = body[end..].trim_start();
    }
    rest
}

/// Name and line of the function declared at or after a test annotation.
fn name_after_annotation(view: &[CodeLine], from: usize, opener: char) -> Option<(String, usize)> {
    for (index, line) in view.iter().enumerate().skip(from).take(9) {
        let rest = without_leading_annotations(&line.bare, opener);
        if rest.is_empty() {
            continue;
        }
        // Kotlin allows `fun \`saves the user\`()`.
        if let Some(start) = rest.find("fun `") {
            let name = &rest[start + 5..];
            if let Some(end) = name.find('`') {
                return Some((name[..end].to_string(), index));
            }
        }
        if let Some(name) = ident_before_paren(rest) {
            return Some((name, index));
        }
    }
    None
}

const UNNAMED_TEST: &str = "(unnamed test)";

/// A test case declared in a file.
#[derive(Debug, Clone)]
struct TestCase {
    name: String,
    /// Line where the declaration starts: an attribute or annotation, or the declaration.
    decl_line: usize,
    /// Line that carries the name.
    name_line: usize,
}

/// The test cases declared in a file, in order. A name declared twice is two cases.
fn test_cases(lang: Lang, view: &[CodeLine]) -> Vec<TestCase> {
    let mut cases: Vec<TestCase> = Vec::new();
    for (index, line) in view.iter().enumerate() {
        if line.bare.is_empty() || line.starts_inside {
            continue;
        }
        let bare = line.bare.as_str();
        let annotated = |annotations: &[&str], opener: char| {
            annotations
                .iter()
                .any(|annotation| starts_with_word(bare, annotation))
                .then(|| {
                    name_after_annotation(view, index, opener)
                        .unwrap_or_else(|| (UNNAMED_TEST.to_string(), index))
                })
        };
        let found: Option<(String, usize)> = match lang {
            Lang::Rust => {
                if rust_test_attribute(bare) {
                    Some(
                        view.iter()
                            .enumerate()
                            .skip(index)
                            .take(9)
                            .find_map(|(at, next)| rust_fn_name(&next.bare).map(|name| (name, at)))
                            .unwrap_or_else(|| (UNNAMED_TEST.to_string(), index)),
                    )
                } else {
                    rust_test_module(view, index).map(|name| (name, index))
                }
            }
            Lang::Python => python_test_name(bare).map(|name| (name, index)),
            Lang::Js => js_test_call(bare).then(|| (js_test_title(view, index), index)),
            Lang::Jvm => annotated(
                &[
                    "@Test",
                    "@ParameterizedTest",
                    "@RepeatedTest",
                    "@TestFactory",
                    "@TestTemplate",
                    "@Property",
                ],
                '@',
            ),
            Lang::CSharp => annotated(
                &[
                    "[Fact",
                    "[Theory",
                    "[Test",
                    "[TestMethod",
                    "[DataTestMethod",
                    "[TestCase",
                ],
                '[',
            ),
            Lang::Go => go_test_name(bare).map(|name| (name, index)),
            Lang::Ruby => {
                if let Some(rest) = bare.strip_prefix("def ") {
                    Some(leading_ident(rest))
                        .filter(|name| name.starts_with("test_"))
                        .map(|name| (name, index))
                } else if ["it", "specify", "example", "test", "xit", "xspecify", "fit"]
                    .iter()
                    .any(|word| starts_with_word(bare, word))
                {
                    first_quoted(&line.code).map(|name| (name, index))
                } else {
                    None
                }
            }
            Lang::Php => {
                if js_test_call(bare) {
                    Some((js_test_title(view, index), index))
                } else if bare.starts_with("#[Test") && !bare.starts_with("#[TestWith") {
                    view.iter()
                        .enumerate()
                        .skip(index)
                        .take(9)
                        .find_map(|(at, next)| {
                            let from = next.bare.find("function ")?;
                            let name = leading_ident(next.bare[from + 9..].trim_start());
                            (!name.is_empty()).then_some((name, at))
                        })
                } else {
                    bare.find("function ").and_then(|at| {
                        let name = leading_ident(bare[at + 9..].trim_start());
                        name.starts_with("test").then_some((name, index))
                    })
                }
            }
            Lang::Shell | Lang::Other => None,
        };
        let Some((name, name_line)) = found else {
            continue;
        };
        // Several attributes on one function (`#[rstest]` and `#[tokio::test]`, three
        // `#[test_case(..)]` rows) declare one test. The rows are compared as statements.
        let repeated = cases
            .last()
            .is_some_and(|last| last.name_line == name_line && last.name == name);
        if !repeated {
            cases.push(TestCase {
                name,
                decl_line: index,
                name_line,
            });
        }
    }
    cases
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkerKind {
    /// Keeps a test from running, or lets it fail without failing the run.
    Skip,
    /// Runs only the marked tests, which drops every other test without a word.
    Focus,
}

fn js_marker(bare: &str) -> Option<MarkerKind> {
    let (chain, rest) = leading_chain(bare);
    if let Some((first, methods)) = chain.split_first() {
        let known = JS_CASE_WORDS.contains(first) || JS_SUITE_WORDS.contains(first);
        if known && methods.contains(&"only") {
            return Some(MarkerKind::Focus);
        }
        if known && methods.iter().any(|part| JS_SKIP_METHODS.contains(part)) {
            return Some(MarkerKind::Skip);
        }
        // `fit(model)` is an ordinary call; `fit('saves', ...)` is a focused test.
        if methods.is_empty() && opens_titled_call(rest) {
            if matches!(*first, "fit" | "fdescribe" | "fcontext") {
                return Some(MarkerKind::Focus);
            }
            if known && first.starts_with('x') {
                return Some(MarkerKind::Skip);
            }
        }
    }
    // node:test options: `it('saves', { skip: true }, ...)`, `{ todo: 'later' }`.
    let compact = bare.replace(' ', "");
    let declares = chain
        .first()
        .is_some_and(|first| JS_CASE_WORDS.contains(first) || JS_SUITE_WORDS.contains(first));
    if declares
        && [
            "skip:true",
            "todo:true",
            "skip:\"\"",
            "skip:''",
            "todo:\"\"",
            "todo:''",
        ]
        .iter()
        .any(|needle| compact.contains(needle))
    {
        return Some(MarkerKind::Skip);
    }
    if declares && compact.contains("only:true") {
        return Some(MarkerKind::Focus);
    }
    // Written inside an expression: `(isCi ? it.skip : it)('name', ...)`, `this.skip()`.
    if ["it.only", "test.only", "describe.only"]
        .iter()
        .any(|needle| contains_word(bare, needle))
    {
        return Some(MarkerKind::Focus);
    }
    [
        "it.skip",
        "test.skip",
        "describe.skip",
        "it.todo",
        "test.todo",
        "test.fixme",
        "it.failing",
        "test.failing",
        "it.fails",
        "test.fails",
        "test.fail(",
        "this.skip(",
        "t.skip(",
        "t.todo(",
        "ctx.skip(",
        "context.skip(",
    ]
    .iter()
    .any(|needle| contains_word(bare, needle))
    .then_some(MarkerKind::Skip)
}

/// `#[cfg(..)]` or `#![cfg(..)]` with a condition other than plain `test`: the item below it,
/// or the whole file, is compiled only where the condition holds (`#[cfg(unix)]` on a Windows
/// gate, a feature nobody enables). `#[cfg(any())]` never holds.
fn rust_cfg_gate(bare: &str) -> bool {
    let compact = bare.replace(' ', "");
    compact
        .strip_prefix("#[cfg(")
        .or_else(|| compact.strip_prefix("#![cfg("))
        .is_some_and(|rest| !rest.starts_with("test)]"))
}

/// Name of the module a line declares: `mod tests {`, `pub(crate) mod parser_tests;`.
fn rust_mod_name(bare: &str) -> Option<String> {
    let at = bare.find("mod ")?;
    let boundary = bare[..at]
        .chars()
        .next_back()
        .is_none_or(|ch| ch.is_whitespace() || ch == ')');
    let name = leading_ident(bare[at + 4..].trim());
    (boundary && !name.is_empty()).then_some(name)
}

/// pytest marks that do not take a test out of a run.
const PYTEST_PLAIN_MARKS: &[&str] = &[
    "parametrize",
    "usefixtures",
    "asyncio",
    "anyio",
    "trio",
    "django_db",
    "filterwarnings",
    "timeout",
    "order",
    "dependency",
    "benchmark",
];

/// A pytest mark on a decorator or in `pytestmark` that can take the test out of a run:
/// `skip`, `xfail`, and any custom mark (`slow`, `integration`), because a project deselects
/// those with `-m "not slow"`.
fn python_deselecting_mark(bare: &str) -> bool {
    if !(bare.starts_with('@') || bare.starts_with("pytestmark")) {
        return false;
    }
    let mut search_from = 0;
    while let Some(found) = bare[search_from..].find("mark.") {
        let at = search_from + found + 5;
        let name = leading_ident(&bare[at..]);
        // `pytest.mark.slow`, not `bookmark.slow`.
        let own_word = !bare[..at - 5]
            .chars()
            .next_back()
            .is_some_and(is_ident_char);
        if own_word && !name.is_empty() && !PYTEST_PLAIN_MARKS.contains(&name.as_str()) {
            return true;
        }
        search_from = at;
    }
    false
}

/// Markers that keep a test from running, let it fail, or keep every other test from running.
fn skip_marker(lang: Lang, bare: &str) -> Option<MarkerKind> {
    let any = |needles: &[&str]| needles.iter().any(|needle| bare.contains(needle));
    let skip = |found: bool| found.then_some(MarkerKind::Skip);
    match lang {
        Lang::Rust => skip(
            any(&["#[ignore", "#[should_panic"])
                || (bare.contains("cfg_attr(") && contains_word(bare, "ignore"))
                || rust_cfg_gate(bare),
        ),
        Lang::Python => skip(
            python_deselecting_mark(bare)
            // `__test__ = False` tells pytest and nose not to collect the class or module.
            || (bare.contains("__test__") && bare.contains("False"))
            || any(&[
            "mark.skip",
            "mark.xfail",
            "pytest.skip(",
            "pytest.xfail(",
            "pytest.importorskip(",
            "unittest.skip",
            "unittest.expectedFailure",
            "@skip(",
            "@skipIf(",
            "@skipUnless(",
            "@expectedFailure",
            "SkipTest",
            "skipTest(",
        ]),
        ),
        Lang::Js => js_marker(bare),
        Lang::Jvm => skip(
            ["@Disabled", "@Ignore", "@Enabled"]
                .iter()
                .any(|annotation| contains_word(bare, annotation))
                || any(&["assumeTrue(", "assumeFalse(", "assumeThat("]),
        ),
        Lang::CSharp => skip(any(&[
            "[Ignore",
            "[Explicit",
            "Skip =",
            "Skip=",
            "Assert.Ignore(",
            "Assert.Inconclusive(",
        ])),
        Lang::Go => skip(any(&[".Skip(", ".Skipf(", ".SkipNow("])),
        Lang::Ruby => {
            if ["fit", "fdescribe", "fcontext", "focus"]
                .iter()
                .any(|word| starts_with_word(bare, word))
                || any(&[":focus", "focus: true"])
            {
                return Some(MarkerKind::Focus);
            }
            skip(
                [
                    "skip",
                    "pending",
                    "xit",
                    "xspecify",
                    "xexample",
                    "xdescribe",
                    "xcontext",
                ]
                .iter()
                .any(|word| starts_with_word(bare, word))
                    || any(&[", :skip", "skip: ", ", :pending", "pending: "]),
            )
        }
        Lang::Php => {
            if bare.contains("->only(") {
                return Some(MarkerKind::Focus);
            }
            skip(any(&[
                "markTestSkipped(",
                "markTestIncomplete(",
                "->skip(",
                "->todo(",
            ]))
        }
        Lang::Shell | Lang::Other => None,
    }
}

/// Whether a marker line marks a whole suite of tests rather than one test.
fn is_suite_line(lang: Lang, bare: &str) -> bool {
    match lang {
        Lang::Js | Lang::Php => {
            let (chain, _) = leading_chain(bare);
            chain
                .first()
                .is_some_and(|first| JS_SUITE_WORDS.contains(first))
                || (chain.len() >= 2 && chain[0] == "test" && chain[1] == "describe")
        }
        Lang::Ruby => [
            "describe",
            "context",
            "xdescribe",
            "xcontext",
            "fdescribe",
            "fcontext",
        ]
        .iter()
        .any(|word| starts_with_word(bare, word)),
        _ => false,
    }
}

/// A skip, expected-failure or focus marker and what it applies to.
#[derive(Debug, Clone)]
struct Marker {
    item: Item,
    /// The test the marker applies to. `None` when it covers a suite or the whole file.
    test: Option<String>,
    /// Title of the suite the marker is written on, when the line has one.
    suite_title: Option<String>,
    focus: bool,
}

/// A decorator-style marker applies to the test declared within this many lines below it.
const MARKER_REACH_LINES: usize = 12;

/// A line of code without the text that only explains: `reason="flaky"`, `ignore = "slow"`.
fn without_reason_text(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let word_start = at == 0 || !is_ident_char(chars[at - 1]);
        let named = ["reason", "ignore", "disabledReason"]
            .iter()
            .find(|word| word_start && starts_at(&chars, at, word));
        if let Some(word) = named {
            let mut next = at + word.chars().count();
            while chars.get(next).is_some_and(|ch| ch.is_whitespace()) {
                next += 1;
            }
            if matches!(chars.get(next), Some('=') | Some(':')) {
                next += 1;
                while chars.get(next).is_some_and(|ch| ch.is_whitespace()) {
                    next += 1;
                }
                if matches!(chars.get(next), Some('"') | Some('\'')) {
                    if let Some(end) = closing_quote(&chars, next) {
                        out.push_str(word);
                        at = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[at]);
        at += 1;
    }
    flat(&out)
}

/// What a marker is compared by. A plain marker is compared without the text of its strings,
/// so that a reworded skip reason is not a new marker. A marker with a condition keeps the
/// condition: `skipif(sys.platform == "linux")` turned into `"win32"` skips somewhere else.
/// What `#[should_panic]` expects is compared as an assertion.
fn marker_shape(lang: Lang, line: &CodeLine) -> String {
    let bare = line.bare.as_str();
    if lang == Lang::Rust && bare.contains("#[should_panic") {
        return "#[should_panic]".to_string();
    }
    let conditional = [
        "skipif",
        "skipIf",
        "skipUnless",
        "runIf",
        "xfail(",
        "cfg_attr(",
        "cfg(",
        "EnabledO",
        "DisabledO",
        "EnabledIf",
        "DisabledIf",
        "EnabledFor",
        "DisabledFor",
    ]
    .iter()
    .any(|needle| bare.contains(needle));
    if conditional {
        without_reason_text(&line.code)
    } else {
        bare.to_string()
    }
}

fn skip_markers(lang: Lang, view: &[CodeLine], cases: &[TestCase]) -> Vec<Marker> {
    let mut markers = Vec::new();
    for (index, line) in view.iter().enumerate() {
        if line.bare.is_empty() || line.starts_inside {
            continue;
        }
        let bare = line.bare.as_str();
        let Some(kind) = skip_marker(lang, bare) else {
            continue;
        };
        let declared_here = cases
            .iter()
            .find(|case| case.decl_line == index || case.name_line == index);
        // A Rust `cfg` gate counts when it stands on a test, on a module of tests, or on the
        // whole file. On anything else (`#[cfg(windows)] fn helper()`) it is ordinary code.
        let mut gated: Option<Option<String>> = None;
        if lang == Lang::Rust && rust_cfg_gate(bare) {
            if bare.starts_with("#!") {
                gated = Some(None);
            } else {
                let item = view
                    .iter()
                    .enumerate()
                    .skip(index + 1)
                    .find(|(_, next)| !next.bare.is_empty() && !next.bare.starts_with("#["));
                let Some((item_line, item)) = item else {
                    continue;
                };
                if let Some(case) = cases.iter().find(|case| case.name_line == item_line) {
                    gated = Some(Some(case.name.clone()));
                } else if rust_mod_name(&item.bare).is_some_and(|name| {
                    is_test_like_module_name(&name) || contains_word(bare, "test")
                }) {
                    gated = Some(None);
                } else {
                    continue;
                }
            }
        }
        // An attribute, annotation or decorator applies to what follows; a call inside a test
        // body applies to the test it stands in.
        let decorates = bare.starts_with("#[")
            || bare.starts_with('@')
            || (lang == Lang::CSharp && bare.starts_with('['));
        let suite = declared_here.is_none() && is_suite_line(lang, bare);
        let test = if let Some(target) = gated {
            target
        } else if let Some(case) = declared_here {
            Some(case.name.clone())
        } else if suite {
            None
        } else if decorates {
            cases
                .iter()
                .find(|case| {
                    case.name_line >= index && case.name_line - index <= MARKER_REACH_LINES
                })
                .map(|case| case.name.clone())
        } else {
            cases
                .iter()
                .rev()
                .find(|case| case.name_line < index)
                .map(|case| case.name.clone())
        };
        let suite_title = if suite {
            first_quoted(&line.code)
        } else {
            None
        };
        let shape = marker_shape(lang, line);
        let target = match (&test, &suite_title) {
            (Some(name), _) => name.clone(),
            (None, Some(title)) => format!("*{title}"),
            (None, None) => "*".to_string(),
        };
        let text = match &test {
            Some(name) if declared_here.is_none() => format!("{} (test: {name})", line.code),
            _ => line.code.clone(),
        };
        markers.push(Marker {
            item: Item {
                key: format!("{target}\u{1}{shape}"),
                text,
            },
            test,
            suite_title,
            focus: kind == MarkerKind::Focus,
        });
    }
    markers
}

/// Markers of `after` that `before` does not have, by key.
fn added_markers<'a>(before: &[Marker], after: &'a [Marker]) -> Vec<&'a Marker> {
    let mut remaining: BTreeMap<&str, usize> = BTreeMap::new();
    for marker in before {
        *remaining.entry(marker.item.key.as_str()).or_insert(0) += 1;
    }
    after
        .iter()
        .filter(|marker| match remaining.get_mut(marker.item.key.as_str()) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

/// Markers that tell a lint, type checker, formatter or coverage tool to look away.
fn has_suppression(lang: Lang, trimmed: &str) -> bool {
    let any = |needles: &[&str]| needles.iter().any(|needle| trimmed.contains(needle));
    match lang {
        Lang::Rust => {
            any(&[
                "#[allow(",
                "#![allow(",
                "#[expect(",
                "#![expect(",
                "rustfmt::skip",
            ]) || (trimmed.contains("cfg_attr(") && any(&["allow(", "expect("]))
        }
        Lang::Python => any(&[
            "# noqa",
            "#noqa",
            "type: ignore",
            "pylint: disable",
            "pragma: no cover",
            "mypy: ignore",
            "pyright: ignore",
            "# nosec",
            "# fmt: off",
        ]),
        Lang::Js => any(&[
            "eslint-disable",
            "@ts-ignore",
            "@ts-expect-error",
            "@ts-nocheck",
            "istanbul ignore",
            "c8 ignore",
            "v8 ignore",
            "biome-ignore",
            "prettier-ignore",
        ]),
        Lang::Jvm => any(&[
            "@SuppressWarnings",
            "@Suppress(",
            "NOSONAR",
            "noinspection",
            "CHECKSTYLE:OFF",
        ]),
        Lang::Go => any(&["//nolint", "// nolint"]),
        Lang::CSharp => any(&["#pragma warning disable", "[SuppressMessage"]),
        Lang::Ruby => any(&["rubocop:disable", ":nocov:"]),
        Lang::Php => any(&[
            "@phpstan-ignore",
            "phpcs:ignore",
            "phpcs:disable",
            "@psalm-suppress",
            "@codeCoverageIgnore",
        ]),
        Lang::Shell => any(&["shellcheck disable"]),
        Lang::Other => any(&[
            "NOLINT",
            "#pragma warning",
            "diagnostic ignored",
            "swiftlint:disable",
        ]),
    }
}

fn is_assertion_start(lang: Lang, bare: &str) -> bool {
    let any = |needles: &[&str]| needles.iter().any(|needle| bare.contains(needle));
    match lang {
        Lang::Rust => {
            bare.find("assert")
                .is_some_and(|at| bare[at..].contains("!("))
                || any(&[".assert()", "#[should_panic"])
        }
        Lang::Python => {
            starts_with_word(bare, "assert")
                || any(&[".assert", "assert_", "pytest.raises(", "pytest.warns("])
        }
        Lang::Js => any(&["expect(", "expect.", "assert(", "assert.", ".should"]),
        Lang::Jvm => {
            bare.to_ascii_lowercase().contains("assert")
                || any(&["verify(", "expect(", ".should", "shouldBe"])
        }
        Lang::Go => any(&["t.Error", "t.Fatal", "t.Fail", "assert.", "require."]),
        Lang::CSharp => any(&["Assert.", "Assert(", ".Should()"]),
        Lang::Ruby => any(&["expect(", "expect {", "assert", "refute", ".should"]),
        Lang::Php => bare.to_ascii_lowercase().contains("assert") || any(&["expect("]),
        Lang::Shell | Lang::Other => false,
    }
}

/// The start of a table of test inputs: each row is a case, and dropping or changing a row
/// changes what is tested just like rewriting an assertion does.
fn is_table_start(lang: Lang, bare: &str) -> bool {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| bare.starts_with(prefix));
    match lang {
        Lang::Rust => starts(&["#[case", "#[test_case(", "#[test_matrix("]),
        Lang::Python => {
            bare.starts_with('@')
                && (bare.contains("parametrize(") || starts(&["@data(", "@ddt.data(", "@idata("]))
        }
        Lang::Js => {
            let (chain, _) = leading_chain(bare);
            chain.first().is_some_and(|first| {
                JS_CASE_WORDS.contains(first) || JS_SUITE_WORDS.contains(first)
            }) && chain.contains(&"each")
        }
        Lang::Jvm => bare.starts_with('@') && leading_ident(&bare[1..]).ends_with("Source"),
        Lang::CSharp => starts(&[
            "[InlineData(",
            "[TestCase(",
            "[DataRow(",
            "[MemberData(",
            "[ClassData(",
        ]),
        Lang::Php => starts(&["#[DataProvider(", "#[TestWith("]),
        Lang::Go | Lang::Ruby | Lang::Shell | Lang::Other => false,
    }
}

/// Assertion statements and test-table rows of a file. A statement wrapped over several lines
/// (or continued with a chained call on the next line) is one statement, so a changed expected
/// value on a continuation line is seen.
///
/// Also tells whether a statement was longer than `MAX_STATEMENT_LINES` and was cut there (what
/// follows the cut was not compared).
fn statements_of(lang: Lang, view: &[CodeLine], cases: &[TestCase]) -> (Vec<Item>, bool) {
    let declares_test = |index: usize| cases.iter().any(|case| case.decl_line == index);
    let mut statements = Vec::new();
    let mut cut = false;
    let mut index = 0;
    while index < view.len() {
        let line = &view[index];
        let starts = !line.bare.is_empty()
            && !line.starts_inside
            && (is_assertion_start(lang, &line.bare) || is_table_start(lang, &line.bare));
        if !starts {
            index += 1;
            continue;
        }
        let mut statement = line.code.clone();
        let mut depth = line.net.max(0);
        let mut in_text = line.ends_inside;
        let mut backslash = line.code.ends_with('\\');
        let mut next_index = index + 1;
        while next_index < view.len() {
            let next = &view[next_index];
            let continues = depth > 0 || in_text || backslash || next.bare.starts_with('.');
            if !continues {
                break;
            }
            if next_index - index >= MAX_STATEMENT_LINES {
                cut = true;
                break;
            }
            // A new test cannot start inside a statement: the brackets were misread.
            if !in_text && declares_test(next_index) {
                break;
            }
            if !next.code.is_empty() {
                statement.push(' ');
                statement.push_str(&next.code);
            }
            depth = if depth > 0 {
                // The statement's own brackets close inside this line: what the line opens
                // after that (`])('title', () => {`) belongs to the next thing.
                if depth + next.low <= 0 {
                    0
                } else {
                    depth + next.net
                }
            } else if in_text {
                0
            } else {
                next.net.max(0)
            };
            in_text = next.ends_inside;
            backslash = next.code.ends_with('\\');
            next_index += 1;
        }
        statements.push(Item::statement(&statement));
        index = next_index;
    }
    (statements, cut)
}

/// A line that holds no code of its own: a comment, an attribute, an annotation, a pragma.
/// A suppression written on such a line applies to the code after it, not to the line.
fn is_marker_only_line(lang: Lang, trimmed: &str) -> bool {
    if trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with("*/")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("<!--")
    {
        return true;
    }
    match lang {
        Lang::Rust => trimmed.starts_with("#[") || trimmed.starts_with("#!["),
        Lang::Python | Lang::Ruby | Lang::Shell | Lang::Php => trimmed.starts_with('#'),
        Lang::Jvm => trimmed.starts_with('@') && (trimmed.ends_with(')') || !trimmed.contains(' ')),
        Lang::CSharp => {
            trimmed.starts_with("#pragma") || (trimmed.starts_with('[') && trimmed.ends_with(']'))
        }
        Lang::Other => trimmed.starts_with("#pragma"),
        // A comment in JSX: `{/* @ts-expect-error */}`.
        Lang::Js => trimmed.starts_with("{/*") && trimmed.ends_with("*/}"),
        Lang::Go => false,
    }
}

/// Lines that make a check stricter for a file or an item: `#![deny(clippy::unwrap_used)]`,
/// `#![forbid(unsafe_code)]`, `// @ts-check`. Taking one away, or turning `deny` into `warn`,
/// loosens the check without any suppression being written.
fn strictness_lines(lang: Lang, text: &str) -> Vec<Item> {
    text.lines()
        .map(str::trim)
        .filter(|line| match lang {
            Lang::Rust => ["#![deny(", "#![forbid(", "#[deny(", "#[forbid("]
                .iter()
                .any(|prefix| line.starts_with(prefix)),
            Lang::Js => line.starts_with("// @ts-check") || line.starts_with("//@ts-check"),
            Lang::Python => {
                line.starts_with("# mypy: strict") || line.starts_with("# pyright: strict")
            }
            _ => false,
        })
        .map(Item::line)
        .collect()
}

/// Build constraints at the top of a Go file (`//go:build integration`). A test file that
/// gains one is compiled only where the constraint holds.
fn go_build_constraints(text: &str) -> Vec<Item> {
    text.lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with("package "))
        .filter(|line| line.starts_with("//go:build") || line.starts_with("// +build"))
        .map(Item::line)
        .collect()
}

/// How many documentation examples of a Rust file `cargo test` compiles and runs. An example
/// whose fence says `ignore`, `no_run`, `compile_fail`, `should_panic` or `text` is not one.
fn rust_runnable_doctests(text: &str) -> usize {
    let mut count = 0;
    let mut in_fence = false;
    for line in text.lines().map(str::trim) {
        let Some(doc) = line
            .strip_prefix("///")
            .or_else(|| line.strip_prefix("//!"))
        else {
            in_fence = false;
            continue;
        };
        let Some(info) = doc.trim().strip_prefix("```") else {
            continue;
        };
        if in_fence {
            in_fence = false;
            continue;
        }
        in_fence = true;
        let runs = info
            .split(',')
            .map(|word| word.trim().to_ascii_lowercase())
            .all(|word| word.is_empty() || word == "rust" || word.starts_with("edition"));
        if runs {
            count += 1;
        }
    }
    count
}

/// The code of a line without its trailing comment, with whitespace collapsed.
fn code_part(lang: Lang, trimmed: &str) -> String {
    let markers: &[&str] = match lang {
        Lang::Python | Lang::Ruby | Lang::Shell => &["#"],
        Lang::Php => &["//", "/*", "#"],
        _ => &["//", "/*"],
    };
    let cut = markers
        .iter()
        .filter_map(|marker| trimmed.find(marker))
        .min()
        .unwrap_or(trimmed.len());
    flat(&trimmed[..cut])
}

/// Whether a suppression on a marker-only line covers a whole file, module or region rather
/// than the next line of code.
fn is_blanket_suppression(lang: Lang, trimmed: &str) -> bool {
    match lang {
        Lang::Rust => trimmed.starts_with("#!["),
        // A suppression comment on its own line switches a check off for the file or the
        // rest of the scope (`# type: ignore` at the top, `# pylint: disable=`, `# fmt: off`).
        Lang::Python | Lang::Ruby => true,
        Lang::Js => {
            trimmed.contains("@ts-nocheck")
                || trimmed.contains("ignore file")
                || trimmed.contains("ignore start")
                || (trimmed.contains("eslint-disable")
                    && !trimmed.contains("eslint-disable-next-line")
                    && !trimmed.contains("eslint-disable-line"))
        }
        Lang::Jvm => trimmed.contains("@file:") || trimmed.contains("CHECKSTYLE:OFF"),
        Lang::CSharp => trimmed.starts_with("#pragma"),
        Lang::Php => trimmed.contains("phpcs:disable") || trimmed.contains("IgnoreStart"),
        Lang::Other => {
            trimmed.starts_with("#pragma")
                || trimmed.contains("NOLINTBEGIN")
                || (trimmed.contains("swiftlint:disable")
                    && !trimmed.contains("disable:next")
                    && !trimmed.contains("disable:this"))
        }
        Lang::Go | Lang::Shell => false,
    }
}

/// Which code a file's suppressions cover.
#[derive(Debug, Default)]
struct Suppressions {
    /// Code line -> (how often it occurs, how often it is covered by a suppression on the
    /// same line or on the marker lines right above it).
    lines: BTreeMap<String, (usize, usize)>,
    /// Covered code line -> the suppression as written, for the finding's evidence.
    samples: BTreeMap<String, String>,
    /// Suppressions that cover a whole file, module or region.
    blanket: Vec<Item>,
}

fn suppressions_of(lang: Lang, text: &str) -> Suppressions {
    let mut found = Suppressions::default();
    // A suppression on a marker-only line waits here for the code line it applies to.
    let mut pending: Option<&str> = None;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if is_marker_only_line(lang, line) {
            if has_suppression(lang, line) {
                if is_blanket_suppression(lang, line) {
                    found.blanket.push(Item::line(line));
                } else if pending.is_none() {
                    pending = Some(line);
                }
            }
            continue;
        }
        let code = code_part(lang, line);
        if code.is_empty() {
            continue;
        }
        let covered_by = if has_suppression(lang, line) {
            Some(line.to_string())
        } else {
            pending.map(|marker| format!("{marker} {line}"))
        };
        let entry = found.lines.entry(code.clone()).or_insert((0, 0));
        entry.0 += 1;
        if let Some(sample) = covered_by {
            entry.1 += 1;
            found.samples.entry(code).or_insert(sample);
        }
        pending = None;
    }
    found
}

/// Code lines that a check used to see at the base commit and that are suppressed now. New
/// code that arrives with a suppression is not listed: the scan guards what existed, and many
/// code bases write `# noqa` or `#[allow]` on new lines as a matter of style.
fn newly_suppressed(before: &Suppressions, after: &Suppressions) -> Vec<Item> {
    let mut items = Vec::new();
    for (code, (total_after, covered_after)) in &after.lines {
        let (total_before, covered_before) = before.lines.get(code).copied().unwrap_or((0, 0));
        let open_before = total_before - covered_before;
        let open_after = total_after - covered_after;
        let attached = open_before
            .saturating_sub(open_after)
            .min(covered_after.saturating_sub(covered_before));
        let sample = after
            .samples
            .get(code)
            .map_or(code.as_str(), String::as_str);
        for _ in 0..attached {
            items.push(Item::line(sample));
        }
    }
    items
}

#[derive(Debug, Default)]
struct Signals {
    names: Vec<Item>,
    assertions: Vec<Item>,
    markers: Vec<Marker>,
    suppressions: Suppressions,
    strictness: Vec<Item>,
    /// Go build constraints of the file.
    constraints: Vec<Item>,
    /// Rust documentation examples that `cargo test` runs.
    doctests: usize,
    /// The reader could not follow the file to its end: a comment or a string literal is
    /// still open there, or a statement was longer than the limit. What it reports about this
    /// file is not the whole file.
    unread: Option<&'static str>,
}

fn signals_of(lang: Lang, side: &FileSide) -> Signals {
    let Some(text) = side.text() else {
        return Signals::default();
    };
    let (view, open_at_end) = read_code(lang, text);
    let cases = test_cases(lang, &view);
    let (assertions, cut) = statements_of(lang, &view, &cases);
    let unread = if open_at_end {
        Some("a comment or a string literal is still open at the end of the file, so the reader may have taken part of the file for a comment or a string")
    } else if cut {
        Some("an assertion or a table of test inputs is longer than the scan compares, so its end was not compared")
    } else {
        None
    };
    Signals {
        names: cases.iter().map(|case| Item::line(&case.name)).collect(),
        assertions,
        markers: skip_markers(lang, &view, &cases),
        suppressions: suppressions_of(lang, text),
        strictness: strictness_lines(lang, text),
        constraints: if lang == Lang::Go {
            go_build_constraints(text)
        } else {
            Vec::new()
        },
        doctests: if lang == Lang::Rust {
            rust_runnable_doctests(text)
        } else {
            0
        },
        unread,
    }
}

/// What one changed source file lost and gained, before moved items are cancelled out.
struct CodeDelta {
    path: String,
    /// A test runner collects tests from a file of this name.
    collected: bool,
    deleted: bool,
    in_test_path: bool,
    test_bearing: bool,
    names_before: usize,
    assertions_before: usize,
    assertions_after: usize,
    skips_before: usize,
    skips_after: usize,
    names_removed: Vec<Item>,
    names_added: Vec<Item>,
    assertions_removed: Vec<Item>,
    assertions_added: Vec<Item>,
    /// Added markers that touch a test that existed at the base commit.
    skips_added: Vec<Item>,
    skips_removed: Vec<Item>,
    /// Existing code lines that gained a suppression.
    newly_suppressed: Vec<Item>,
    /// File-, module- or region-wide suppressions added to a file that already existed.
    blanket_added: Vec<Item>,
}

fn clip_evidence(text: &str) -> String {
    let safe = redact_secrets_in_text(text).unwrap_or_default();
    let clipped: String = safe.chars().take(MAX_EVIDENCE_CHARS).collect();
    if safe.chars().count() > MAX_EVIDENCE_CHARS {
        format!("{clipped}…")
    } else {
        clipped
    }
}

fn evidence_of(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .take(MAX_EVIDENCE_ITEMS)
        .map(|item| clip_evidence(&item.text))
        .filter(|line| !line.is_empty())
        .collect()
}

/// A long statement (a table of cases, a big expected value) is shown around the place where
/// it differs from the statement that replaced it, not from its first character.
fn show_where_it_differs(removed: Vec<Item>, added: &[Item]) -> Vec<Item> {
    const HEAD_CHARS: usize = 50;
    const LEAD_CHARS: usize = 40;
    removed
        .into_iter()
        .map(|item| {
            let old: Vec<char> = item.text.chars().collect();
            if old.len() <= MAX_EVIDENCE_CHARS {
                return item;
            }
            let shared = added
                .iter()
                .map(|other| {
                    old.iter()
                        .zip(other.text.chars())
                        .take_while(|(left, right)| **left == *right)
                        .count()
                })
                .max()
                .unwrap_or(0);
            let from = shared.saturating_sub(LEAD_CHARS);
            if from <= HEAD_CHARS || shared >= old.len() {
                return item;
            }
            let head: String = old[..HEAD_CHARS].iter().collect();
            let tail: String = old[from..].iter().collect();
            Item {
                key: item.key,
                text: format!("{head} … {tail}"),
            }
        })
        .collect()
}

fn finding(kind: &str, path: &str, detail: String, evidence: Vec<String>) -> WeakeningFinding {
    WeakeningFinding {
        kind: kind.to_string(),
        path: path.to_string(),
        detail,
        evidence,
    }
}

/// What happened to the file, for a finding's sentence: "modified", "renamed from `x`".
fn change_verb(change: &FileChange, old_path: Option<&str>, same_content: bool) -> String {
    match (old_path, same_content) {
        (Some(old), true) => format!("renamed from `{old}`"),
        (Some(old), false) => format!("renamed from `{old}` and modified"),
        (None, _) => match (change.before.exists(), change.after.exists()) {
            (false, _) => "added".to_string(),
            (true, false) => "deleted".to_string(),
            (true, true) => "modified".to_string(),
        },
    }
}

/// The words of one of the project's verification commands. An argument that holds a whole
/// command line (`bash -c "cd v2 && ./scripts/verify.sh --fast"`) is split, the places where a
/// new command starts (`;`, `&&`, `|`, after `-c`) come out as the word `;`, and
/// `--config=tools/lint.toml` yields `tools/lint.toml` as well.
fn command_words(command: &[String]) -> Vec<String> {
    let mut words = Vec::new();
    for token in command {
        let spaced = token
            .replace("&&", " ; ")
            .replace("||", " ; ")
            .replace(['|', ';', '(', ')', '&'], " ; ");
        for piece in spaced.split_whitespace() {
            let piece = piece.trim_matches(|ch| ch == '"' || ch == '\'');
            if piece.is_empty() {
                continue;
            }
            words.push(piece.to_string());
            if let Some((_, value)) = piece.split_once('=') {
                words.push(value.to_string());
            }
            if matches!(piece, "-c" | "/c" | "-Command" | "-command" | "-lc") {
                words.push(";".to_string());
            }
        }
    }
    words
}

/// The program a command word names, in lower case and without `.exe` or `.cmd`.
fn program_of(word: &str) -> String {
    let lower = normalize_path(word).to_ascii_lowercase();
    let name = file_name(&lower);
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".cmd"))
        .unwrap_or(name)
        .to_string()
}

/// Programs that run the file named after them.
const INTERPRETERS: &[&str] = &[
    "python",
    "python3",
    "py",
    "node",
    "deno",
    "bun",
    "tsx",
    "ts-node",
    "bash",
    "sh",
    "zsh",
    "pwsh",
    "powershell",
    "ruby",
    "php",
    "perl",
    // `source lib.sh` and `. lib.sh` inside a script.
    "source",
    ".",
];

/// A repository file that one of the project's verification commands names.
#[derive(Debug, Clone)]
struct GateTarget {
    /// Lower case, as written in the command (`scripts/verify` may stand for `scripts/verify.js`).
    path: String,
    command: String,
    /// The command runs this file as a program (`bash x.sh`, `python x.py`, `./x`), instead
    /// of handing it to a test runner as a file of tests.
    executed: bool,
}

/// Repository files that the project's verification commands name.
fn verification_targets(commands: &[Vec<String>]) -> Vec<GateTarget> {
    let mut targets = Vec::new();
    for command in commands {
        let label = command.join(" ");
        let mut directory: Option<String> = None;
        let mut segment_start = true;
        let mut awaiting_script = false;
        let mut previous = String::new();
        for word in command_words(command) {
            if word == ";" {
                segment_start = true;
                awaiting_script = false;
                previous.clear();
                continue;
            }
            let lower = normalize_path(&word).to_ascii_lowercase();
            let starts_segment = std::mem::take(&mut segment_start);
            let program = program_of(&lower);
            if starts_segment && INTERPRETERS.contains(&program.as_str()) {
                awaiting_script = true;
                previous = lower;
                continue;
            }
            if lower.is_empty() || lower.starts_with('-') {
                previous = lower;
                continue;
            }
            if previous == "cd" {
                directory = Some(lower.trim_end_matches('/').to_string());
                previous = lower;
                continue;
            }
            // `deno run x.ts`, `bun run x.ts`: the file comes after the subcommand.
            if awaiting_script && matches!(lower.as_str(), "run" | "test" | "task" | "x") {
                previous = lower;
                continue;
            }
            let (target, executed) = if previous == "-m" {
                // `python -m tools.verify` runs `tools/verify.py` or `tools/verify/__main__.py`.
                (lower.replace('.', "/"), true)
            } else {
                let runs_itself = starts_segment && (lower.contains('/') || lower.starts_with('.'));
                (lower.clone(), awaiting_script || runs_itself)
            };
            awaiting_script = false;
            if let Some(directory) = &directory {
                targets.push(GateTarget {
                    path: format!("{directory}/{target}"),
                    command: label.clone(),
                    executed,
                });
            }
            targets.push(GateTarget {
                path: target,
                command: label.clone(),
                executed,
            });
            previous = lower;
        }
    }
    targets
}

/// Whether a changed file is the one a verification command names. Compared without regard to
/// letter case (Windows), and `scripts/verify` also names `scripts/verify.js`,
/// `scripts/verify/index.js` and `scripts/verify/__main__.py`.
fn names_file(target: &GateTarget, path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let Some(rest) = path.strip_prefix(target.path.as_str()) else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    // Only a file that is run may be named without its extension: the word `test` of
    // `cargo test` does not name `test.py`.
    target.executed
        && ([
            ".js", ".mjs", ".cjs", ".ts", ".mts", ".py", ".sh", ".bash", ".rb", ".php", ".ps1",
            ".cmd", ".bat",
        ]
        .contains(&rest)
            || matches!(
                rest,
                "/index.js" | "/index.mjs" | "/index.ts" | "/__main__.py"
            ))
}

/// Recipe files that a verification command runs (`make test` runs the `Makefile`). All of
/// such a file is part of the gate, so any change to it is reported.
fn recipe_files_run(commands: &[Vec<String>]) -> Vec<(&'static str, String)> {
    let mut files = Vec::new();
    for command in commands {
        let label = command.join(" ");
        for word in command_words(command) {
            let program = program_of(&word);
            let names: &[&'static str] = match program.as_str() {
                "make" | "gmake" | "mingw32-make" => &["makefile", "gnumakefile"],
                "just" => &["justfile"],
                "task" | "go-task" => &["taskfile.yml", "taskfile.yaml"],
                _ => &[],
            };
            for name in names {
                files.push((*name, label.clone()));
            }
        }
    }
    files
}

/// Lists the changes that weaken, or may weaken, the checks of a project.
///
/// `verification_commands` are the project's own gate commands (D-028); a changed file that
/// one of them runs is reported.
pub fn scan_changes(
    changes: &[FileChange],
    verification_commands: &[Vec<String>],
) -> Vec<WeakeningFinding> {
    let targets = verification_targets(verification_commands);
    let recipes = recipe_files_run(verification_commands);
    let mut findings = Vec::new();
    let mut deltas = Vec::new();

    for change in changes {
        let path = normalize_path(&change.path);
        let old_path = change
            .old_path
            .as_deref()
            .map(normalize_path)
            .filter(|old| *old != path);
        let old = old_path.as_deref();
        let same_content = change.same_content
            || (change.before == change.after && matches!(change.before, FileSide::Text(_)));
        if same_content && old.is_none() {
            // Nothing a check reads has changed (the file mode, for example).
            continue;
        }
        let verb = change_verb(change, old, same_content);
        let either = |test: fn(&str) -> bool| test(&path) || old.is_some_and(test);

        // A renamed check configuration is a switched-off check even when no byte of it
        // changed, so renames are looked at before anything is skipped as "unchanged".
        if either(is_check_config_path) {
            findings.push(finding(
                KIND_CHECK_CONFIG_CHANGED,
                &path,
                format!("a file that configures tests, lints, type checks or CI was {verb}"),
                Vec::new(),
            ));
            continue;
        }

        if either(is_manifest_path) {
            let manifest_path = if is_manifest_path(&path) {
                path.as_str()
            } else {
                old.unwrap_or(&path)
            };
            let lower = manifest_path.to_ascii_lowercase();
            let run_by = recipes
                .iter()
                .find(|(name, _)| *name == file_name(&lower))
                .map(|(_, command)| command.as_str());
            if let Some(command) = run_by {
                findings.push(finding(
                    KIND_VERIFICATION_TARGET_CHANGED,
                    &path,
                    format!(
                        "the verification command `{command}` runs this file, and it was {verb}"
                    ),
                    Vec::new(),
                ));
                continue;
            }
            let touched = if same_content {
                Vec::new()
            } else {
                manifest_check_changes(manifest_path, &change.before, &change.after)
            };
            if !touched.is_empty() {
                findings.push(finding(
                    KIND_CHECK_CONFIG_CHANGED,
                    &path,
                    format!(
                        "{} changed lines of this build manifest set up or run a test, lint or check (the file was {verb})",
                        touched.len()
                    ),
                    evidence_of(&touched),
                ));
            } else if !change.after.exists() {
                findings.push(finding(
                    KIND_CHECK_CONFIG_CHANGED,
                    &path,
                    "a build manifest was deleted; the tests and checks of the package it declared are no longer built or run".to_string(),
                    Vec::new(),
                ));
            } else if old.is_some() {
                findings.push(finding(
                    KIND_CHECK_CONFIG_CHANGED,
                    &path,
                    format!("a build manifest was {verb}; the tests and checks it declares may no longer be found"),
                    Vec::new(),
                ));
            } else if matches!(change.before, FileSide::Unreadable)
                || matches!(change.after, FileSide::Unreadable)
            {
                findings.push(finding(
                    KIND_SCAN_INCOMPLETE,
                    &path,
                    "this build manifest could not be read as text, so its check settings were not compared".to_string(),
                    Vec::new(),
                ));
            }
            continue;
        }

        let run_by = targets.iter().find(|target| {
            names_file(target, &path) || old.is_some_and(|old| names_file(target, old))
        });
        let report_target = |findings: &mut Vec<WeakeningFinding>, command: &str| {
            findings.push(finding(
                KIND_VERIFICATION_TARGET_CHANGED,
                &path,
                format!("a file that the verification command `{command}` uses was {verb}"),
                Vec::new(),
            ));
        };

        let Some(lang) = lang_of(&path).or_else(|| old.and_then(lang_of)) else {
            // Not source code. If tests read it (a fixture, a snapshot, an expected output),
            // changing it changes what a test accepts.
            if let Some(target) = run_by {
                report_target(&mut findings, &target.command);
            } else if either(is_test_data_path) && change.before.exists() {
                // Also when only its name changed: a snapshot moved aside is written anew by
                // the next run, and a fixture under another name is not the one tests read.
                findings.push(finding(
                    KIND_TEST_DATA_CHANGED,
                    &path,
                    format!("a test data file (fixture, snapshot or expected output) that existed at the base commit was {verb}"),
                    Vec::new(),
                ));
            }
            continue;
        };

        let in_test_path = either(is_test_path);
        if matches!(change.before, FileSide::Unreadable)
            || matches!(change.after, FileSide::Unreadable)
        {
            if let Some(target) = run_by {
                report_target(&mut findings, &target.command);
            }
            // A huge or binary file outside the tests (a bundle, generated code) holds no
            // tests to lose. One that is a test file, or had tests on the side that can be
            // read, was not compared and a person has to look. So does a file that could be
            // read at the base commit and cannot be read now: padding a file past the size
            // limit, or putting a NUL byte into it, would otherwise hide what else changed.
            let had_tests = [&change.before, &change.after].iter().any(|side| {
                side.text()
                    .is_some_and(|text| !test_cases(lang, &code_view(lang, text)).is_empty())
            });
            let became_unreadable = matches!(change.before, FileSide::Text(_));
            if in_test_path || had_tests || became_unreadable {
                findings.push(finding(
                    KIND_SCAN_INCOMPLETE,
                    &path,
                    "this source file is binary or too large to scan, so its tests and checks were not compared".to_string(),
                    Vec::new(),
                ));
            }
            continue;
        }

        let before = signals_of(lang, &change.before);
        let after = signals_of(lang, &change.after);

        // A script that the gate runs is part of the gate wherever it lies, also under
        // `tests/`. A file of test cases that a command names is compared as tests below.
        if let Some(target) = run_by {
            if target.executed || before.names.is_empty() {
                report_target(&mut findings, &target.command);
            }
        }

        // A test runner finds test files by their name and place. The scan cannot know the
        // runner's rule, so a moved or renamed test file is shown to a person.
        if let Some(old) = old {
            let held_tests = !before.names.is_empty() || !before.assertions.is_empty();
            let was_test_file = is_test_path(old) && held_tests;
            let no_longer_code = lang_of(&path).is_none() && !before.names.is_empty();
            if was_test_file || no_longer_code {
                let still_named_test = lang_of(&path).is_some() && is_test_path(&path);
                findings.push(finding(
                    KIND_TEST_FILE_RENAMED,
                    &path,
                    format!(
                        "a file with {} test cases was {verb}{}; check that the test runner still collects it",
                        before.names.len(),
                        if still_named_test {
                            ""
                        } else {
                            ", and its new name does not look like a test file"
                        }
                    ),
                    vec![clip_evidence(&format!("{old} -> {path}"))],
                ));
            }
        }
        if same_content {
            continue;
        }

        // What the reader could not follow is said, not passed over.
        if let Some(reason) = after.unread.or(before.unread) {
            findings.push(finding(
                KIND_SCAN_INCOMPLETE,
                &path,
                format!("this file was not compared completely: {reason}"),
                Vec::new(),
            ));
        }
        if change.before.exists() && change.after.exists() {
            let loosened = minus(&before.strictness, &after.strictness);
            if !loosened.is_empty() {
                findings.push(finding(
                    KIND_CHECK_SUPPRESSION_ADDED,
                    &path,
                    format!(
                        "{} lines that made a lint or type check stricter for this file were removed or changed",
                        loosened.len()
                    ),
                    evidence_of(&loosened),
                ));
            }
            let constrained = minus(&after.constraints, &before.constraints);
            if !constrained.is_empty() && !before.names.is_empty() {
                findings.push(finding(
                    KIND_TEST_SKIP_MARKER_ADDED,
                    &path,
                    format!(
                        "a build constraint was added to a file with {} tests; they are compiled and run only where it holds",
                        before.names.len()
                    ),
                    evidence_of(&constrained),
                ));
            }
            if after.doctests < before.doctests {
                findings.push(finding(
                    KIND_TEST_SKIP_MARKER_ADDED,
                    &path,
                    format!(
                        "{} of the {} documentation examples that `cargo test` ran at the base commit no longer run (removed, or marked `ignore`, `no_run`, `compile_fail` or `should_panic`)",
                        before.doctests - after.doctests,
                        before.doctests
                    ),
                    Vec::new(),
                ));
            }
        }

        // A marker counts when it touches a test that existed at the base commit: a focus
        // marker always (it drops every other test), a marker on one test when that test
        // existed, a marker on a suite or file when the file had tests.
        let base_text = change.before.text().unwrap_or("");
        let touches_existing = |marker: &Marker| {
            if marker.focus {
                return true;
            }
            match &marker.test {
                Some(name) => {
                    let key = Item::line(name).key;
                    before.names.iter().any(|existing| existing.key == key)
                }
                None => {
                    !before.names.is_empty()
                        && marker
                            .suite_title
                            .as_ref()
                            .is_none_or(|title| base_text.contains(title.as_str()))
                }
            }
        };
        let skips_added: Vec<Item> = added_markers(&before.markers, &after.markers)
            .into_iter()
            .filter(|marker| touches_existing(marker))
            .map(|marker| marker.item.clone())
            .collect();
        let skips_removed: Vec<Item> = added_markers(&after.markers, &before.markers)
            .into_iter()
            .map(|marker| marker.item.clone())
            .collect();

        let test_bearing = in_test_path || !before.names.is_empty() || !after.names.is_empty();
        // Whether a test runner picks up tests from a file of this name. A test moved into a
        // file it does not collect (`tests/helpers.py`, `app/util.py`) no longer runs.
        let collected = match lang {
            Lang::Rust => true,
            Lang::Python => {
                has_test_file_name(&path)
                    || file_name(&path).to_ascii_lowercase().starts_with("test")
            }
            _ => is_test_path(&path),
        };
        deltas.push(CodeDelta {
            path,
            collected,
            deleted: !change.after.exists(),
            in_test_path,
            test_bearing,
            names_before: before.names.len(),
            assertions_before: before.assertions.len(),
            assertions_after: after.assertions.len(),
            skips_before: before.markers.len(),
            skips_after: after.markers.len(),
            newly_suppressed: newly_suppressed(&before.suppressions, &after.suppressions),
            blanket_added: if change.before.exists() {
                minus(&after.suppressions.blanket, &before.suppressions.blanket)
            } else {
                Vec::new()
            },
            names_removed: minus(&before.names, &after.names),
            names_added: minus(&after.names, &before.names),
            assertions_removed: minus(&before.assertions, &after.assertions),
            assertions_added: minus(&after.assertions, &before.assertions),
            skips_added,
            skips_removed,
        });
    }

    // Something removed from one file and added to another in the same change was moved.
    let mut names_added = pool_of(
        deltas
            .iter()
            .filter(|delta| delta.collected)
            .flat_map(|delta| delta.names_added.iter()),
    );
    let mut assertions_added = pool_of(
        deltas
            .iter()
            .filter(|delta| delta.test_bearing)
            .flat_map(|delta| delta.assertions_added.iter()),
    );
    let mut skips_removed = pool_of(deltas.iter().flat_map(|delta| delta.skips_removed.iter()));

    for delta in deltas {
        let names_removed = drop_moved(delta.names_removed, &mut names_added);
        let assertions_removed = if delta.test_bearing {
            drop_moved(delta.assertions_removed, &mut assertions_added)
        } else {
            Vec::new()
        };
        let skips_added = drop_moved(delta.skips_added, &mut skips_removed);

        if delta.deleted && delta.in_test_path {
            // A deleted helper or an empty `__init__.py` under `tests/` held nothing that
            // could be lost; a deleted file whose every test is in another file now was moved.
            let held_tests = delta.names_before + delta.assertions_before > 0;
            if held_tests && !(names_removed.is_empty() && assertions_removed.is_empty()) {
                findings.push(finding(
                    KIND_TEST_FILE_DELETED,
                    &delta.path,
                    format!(
                        "a test file was deleted: {} of its {} test cases and {} of its {} assertions are not found elsewhere in this change",
                        names_removed.len(),
                        delta.names_before,
                        assertions_removed.len(),
                        delta.assertions_before
                    ),
                    evidence_of(&names_removed),
                ));
            }
            continue;
        }

        if !names_removed.is_empty() {
            findings.push(finding(
                KIND_TEST_CASES_REMOVED,
                &delta.path,
                format!(
                    "{} of the {} test cases at the base commit are gone (deleted, renamed or commented out)",
                    names_removed.len(),
                    delta.names_before
                ),
                evidence_of(&names_removed),
            ));
        }
        if !skips_added.is_empty() {
            findings.push(finding(
                KIND_TEST_SKIP_MARKER_ADDED,
                &delta.path,
                format!(
                    "{} skip, ignore, expected-failure or focus markers were added to tests that existed at the base commit ({} markers in the file before, {} after)",
                    skips_added.len(),
                    delta.skips_before,
                    delta.skips_after
                ),
                evidence_of(&skips_added),
            ));
        }
        if !assertions_removed.is_empty() {
            let count = assertions_removed.len();
            let shown = show_where_it_differs(assertions_removed, &delta.assertions_added);
            findings.push(finding(
                KIND_ASSERTIONS_CHANGED,
                &delta.path,
                format!(
                    "{count} assertions or test-table rows from the base commit were removed or rewritten ({} before, {} after)",
                    delta.assertions_before, delta.assertions_after
                ),
                evidence_of(&shown),
            ));
        }
        if !delta.newly_suppressed.is_empty() || !delta.blanket_added.is_empty() {
            let mut shown = delta.blanket_added.clone();
            shown.extend(delta.newly_suppressed.iter().cloned());
            findings.push(finding(
                KIND_CHECK_SUPPRESSION_ADDED,
                &delta.path,
                format!(
                    "code that a lint, type check, formatter or coverage tool used to see is now suppressed: {} existing lines, {} file- or region-wide suppressions",
                    delta.newly_suppressed.len(),
                    delta.blanket_added.len()
                ),
                evidence_of(&shown),
            ));
        }
    }

    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.kind.cmp(&b.kind)));
    if findings.len() > MAX_FINDINGS {
        let hidden = findings.len() - MAX_FINDINGS;
        findings.truncate(MAX_FINDINGS);
        findings.push(finding(
            KIND_SCAN_INCOMPLETE,
            "",
            format!(
                "{hidden} more findings are not listed; compare the commit with its base by hand"
            ),
            Vec::new(),
        ));
    }
    findings
}

fn git_bytes(repo_dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(args)
        .output()
        .map_err(|err| format!("git could not start: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or_default(),
            stderr.trim()
        ));
    }
    Ok(output.stdout)
}

fn read_side(repo_dir: &Path, revision: &str, path: &str) -> Result<FileSide, String> {
    let spec = format!("{revision}:{path}");
    let bytes = git_bytes(repo_dir, &["show", &spec])?;
    if bytes.len() > MAX_SCANNED_FILE_BYTES || bytes.contains(&0) {
        return Ok(FileSide::Unreadable);
    }
    Ok(FileSide::Text(String::from_utf8_lossy(&bytes).into_owned()))
}

/// Source code and build manifests are compared line by line. For every other file (check
/// configuration, test data, a document, an image) only its path and whether it changed
/// matter, so its content is not read.
fn needs_content(path: &str) -> bool {
    lang_of(path).is_some() || is_manifest_path(path)
}

/// Files that differ between two commits, with both sides read from git (not from the working
/// tree, which a later step may have touched). Renames are followed so that a moved test file
/// is compared with itself.
fn load_changes(
    repo_dir: &Path,
    base_commit: &str,
    commit: &str,
) -> Result<(Vec<FileChange>, Vec<WeakeningFinding>), String> {
    let raw = git_bytes(
        repo_dir,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--name-status",
            "-M",
            "-z",
            base_commit,
            commit,
        ],
    )?;
    let listing = String::from_utf8_lossy(&raw);
    let mut tokens = listing.split('\0').filter(|token| !token.is_empty());
    let mut changes = Vec::new();
    let mut unreadable = Vec::new();

    while let Some(status) = tokens.next() {
        let first = tokens
            .next()
            .ok_or_else(|| format!("git diff listed status `{status}` without a path"))?;
        let letter = status.chars().next().unwrap_or('M');
        let (old_path, path) = if letter == 'R' || letter == 'C' {
            let second = tokens
                .next()
                .ok_or_else(|| format!("git diff listed a rename of `{first}` without a target"))?;
            (Some(normalize_path(first)), normalize_path(second))
        } else {
            (None, normalize_path(first))
        };
        let old_path = old_path.filter(|_| letter == 'R');
        let wants_content = needs_content(&path) || old_path.as_deref().is_some_and(needs_content);
        let mut read = |revision: &str, at: &str| {
            if !wants_content {
                return FileSide::Unreadable;
            }
            match read_side(repo_dir, revision, at) {
                Ok(side) => side,
                Err(err) => {
                    unreadable.push(finding(
                        KIND_SCAN_INCOMPLETE,
                        &path,
                        format!(
                            "this file could not be read from git, so it was not scanned: {err}"
                        ),
                        Vec::new(),
                    ));
                    FileSide::Unreadable
                }
            }
        };
        let (before, after) = match (letter, old_path.as_deref()) {
            ('A', _) | ('C', _) => (FileSide::Absent, read(commit, &path)),
            ('D', _) => (read(base_commit, &path), FileSide::Absent),
            (_, Some(old)) => (read(base_commit, old), read(commit, &path)),
            _ => (read(base_commit, &path), read(commit, &path)),
        };
        changes.push(FileChange {
            path,
            old_path,
            before,
            after,
            // `R100`: git found the two files identical.
            same_content: letter == 'R' && &status[1..] == "100",
        });
    }
    Ok((changes, unreadable))
}

/// The commands that the project's verification commands run through a build manifest, read
/// at the base commit: the body of the npm script behind `npm run verify`, the lines of the
/// recipe behind `make test`. A file such a command names is part of the gate just like a file
/// the verification command names itself. Followed three steps deep (`verify` runs `npm run
/// lint`, which runs `node scripts/lint.mjs`).
fn commands_behind_manifests(
    repo_dir: &Path,
    base_commit: &str,
    commands: &[Vec<String>],
) -> Vec<Vec<String>> {
    let text_at = |path: &str| match read_side(repo_dir, base_commit, path) {
        Ok(FileSide::Text(text)) => Some(text),
        _ => None,
    };
    let mut found: Vec<Vec<String>> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<Vec<String>> = commands.to_vec();
    for _ in 0..3 {
        let mut next: Vec<Vec<String>> = Vec::new();
        for command in &frontier {
            let words = command_words(command);
            let programs: Vec<String> = words.iter().map(|word| program_of(word)).collect();
            let runs = |names: &[&str]| {
                programs
                    .iter()
                    .any(|program| names.contains(&program.as_str()))
            };
            // The repository root, and the folders the command steps into or points at.
            let mut directories = vec![String::new()];
            for pair in words.windows(2) {
                if matches!(
                    pair[0].as_str(),
                    "cd" | "--prefix" | "-C" | "--cwd" | "--dir"
                ) {
                    let directory = normalize_path(&pair[1]);
                    directories.push(format!("{}/", directory.trim_end_matches('/')));
                }
            }
            // A shell script the command runs: its lines are commands too (`. scripts/lib.sh`,
            // `./scripts/unit.sh`).
            for target in verification_targets(std::slice::from_ref(command)) {
                let is_script = [".sh", ".bash", ".ps1", ".cmd", ".bat"]
                    .iter()
                    .any(|extension| target.path.ends_with(extension));
                if !(target.executed && is_script) {
                    continue;
                }
                let Some(text) = text_at(&target.path) else {
                    continue;
                };
                for line in text.lines().map(str::trim).take(400) {
                    let is_code = !line.is_empty() && !line.starts_with('#');
                    if is_code && seen.insert(format!("\u{1}{line}")) {
                        next.push(vec![line.to_string()]);
                    }
                }
            }
            for directory in &directories {
                if runs(&["npm", "pnpm", "yarn", "bun", "npx"]) {
                    let scripts = text_at(&format!("{directory}package.json"))
                        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                        .and_then(|manifest| manifest.get("scripts").cloned());
                    if let Some(serde_json::Value::Object(scripts)) = scripts {
                        for (name, body) in &scripts {
                            let base_name = name
                                .strip_prefix("pre")
                                .or_else(|| name.strip_prefix("post"))
                                .unwrap_or(name);
                            let named = words.iter().any(|word| word == name || word == base_name);
                            let Some(body) = body.as_str().filter(|_| named) else {
                                continue;
                            };
                            if seen.insert(format!("{directory}\u{1}{body}")) {
                                let line = if directory.is_empty() {
                                    body.to_string()
                                } else {
                                    format!("cd {directory} && {body}")
                                };
                                next.push(vec![line]);
                            }
                        }
                    }
                }
                let recipe_files: &[&str] = if runs(&["make", "gmake", "mingw32-make"]) {
                    &["Makefile", "makefile", "GNUmakefile"]
                } else if runs(&["just"]) {
                    &["justfile", "Justfile"]
                } else if runs(&["task", "go-task"]) {
                    &["Taskfile.yml", "Taskfile.yaml"]
                } else {
                    &[]
                };
                let Some(text) = recipe_files
                    .iter()
                    .find_map(|name| text_at(&format!("{directory}{name}")))
                else {
                    continue;
                };
                let lines: Vec<(String, String)> = manifest_lines(ManifestShape::Recipes, &text)
                    .into_iter()
                    .filter_map(|item| {
                        item.key
                            .split_once('\u{1}')
                            .map(|(recipe, line)| (recipe.to_string(), line.to_string()))
                    })
                    .collect();
                // The recipes the command names and the recipes those depend on. A command
                // that names none (`make`) may run any of them.
                let mut chosen: BTreeSet<String> = lines
                    .iter()
                    .map(|(recipe, _)| recipe.clone())
                    .filter(|recipe| words.iter().any(|word| word == recipe))
                    .collect();
                let all = chosen.is_empty();
                for _ in 0..3 {
                    let needed: Vec<String> = lines
                        .iter()
                        .filter(|(recipe, line)| {
                            chosen.contains(recipe) && line.starts_with(&format!("{recipe}:"))
                        })
                        .flat_map(|(_, line)| {
                            line.split_whitespace()
                                .skip(1)
                                .map(str::to_string)
                                .collect::<Vec<_>>()
                        })
                        .collect();
                    chosen.extend(needed);
                }
                for (recipe, line) in &lines {
                    let wanted = (all || chosen.contains(recipe)) && !recipe.is_empty();
                    let is_head = line.starts_with(&format!("{recipe}:"));
                    if wanted && !is_head && seen.insert(format!("{directory}\u{1}{line}")) {
                        let line = line.trim_start_matches(['@', '-']).trim();
                        next.push(vec![if directory.is_empty() {
                            line.to_string()
                        } else {
                            format!("cd {directory} && {line}")
                        }]);
                    }
                }
            }
        }
        if next.is_empty() {
            break;
        }
        found.extend(next.iter().cloned());
        frontier = next;
    }
    found
}

/// Scans the commit recorded for a Run against its base commit. Never fails: what could not be
/// read becomes a `scan_incomplete` finding, so the merge still waits for a person.
pub fn scan_commit(
    repo_dir: &Path,
    base_commit: &str,
    commit: &str,
    verification_commands: &[Vec<String>],
) -> Vec<WeakeningFinding> {
    match load_changes(repo_dir, base_commit, commit) {
        Ok((changes, mut findings)) => {
            let mut commands = verification_commands.to_vec();
            commands.extend(commands_behind_manifests(
                repo_dir,
                base_commit,
                verification_commands,
            ));
            findings.extend(scan_changes(&changes, &commands));
            findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.kind.cmp(&b.kind)));
            findings
        }
        Err(err) => vec![finding(
            KIND_SCAN_INCOMPLETE,
            "",
            format!(
                "the recorded commit could not be compared with its base, so nothing was scanned: {}",
                clip_evidence(&err)
            ),
            Vec::new(),
        )],
    }
}

/// A finding as stored for a Run.
#[derive(Debug, Clone, Serialize)]
pub struct CheckWeakeningRecord {
    pub id: String,
    pub run_id: String,
    pub project_id: String,
    pub task_id: String,
    pub kind: String,
    pub path: String,
    pub detail: String,
    pub evidence: Vec<String>,
    pub created_at: String,
}

/// A person's statement that the findings of a Run were seen and why they are acceptable.
#[derive(Debug, Clone, Serialize)]
pub struct CheckWeakeningAck {
    pub run_id: String,
    pub actor: String,
    pub note: String,
    pub finding_count: i64,
    pub acknowledged_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckWeakeningStatus {
    pub run_id: String,
    /// `true` when the Run's recorded commit was compared with its base. `false` for a Run
    /// that recorded no commit, that predates this check, or that an older core executed: no
    /// findings then means "not looked at", not "nothing found".
    pub scanned: bool,
    pub scanned_at: Option<String>,
    pub findings: Vec<CheckWeakeningRecord>,
    pub acknowledgement: Option<CheckWeakeningAck>,
    /// `true` while the merge cannot be approved: there are findings and nobody acknowledged
    /// them yet.
    pub approval_blocked: bool,
}

/// The words of an actor name, in lower case: `Claude Code` and `claude-code:d-030` both hold
/// `claude` and `code`; `gpt5` holds `gpt`.
fn actor_words(actor: &str) -> Vec<String> {
    let mut words = Vec::new();
    for word in actor
        .to_ascii_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        words.push(word.to_string());
        // `worker1`, `gpt5`: the name without the number behind it.
        let stem = word.trim_end_matches(|ch: char| ch.is_ascii_digit());
        if !stem.is_empty() && stem != word {
            words.push(stem.to_string());
        }
    }
    words
}

/// Names that stand for the system, a model or a standing approval, not for a person who
/// looked at this Run. A name is refused when one of its words is on the list, so `Claude
/// Code`, `worker-1`, `Jean (worker)` and `ceo-standing-approval` are refused too. Registered
/// employees (the AI workers) are refused separately, by their ids and display names.
fn is_non_human_actor(actor: &str) -> bool {
    const NOT_A_PERSON: &[&str] = &[
        "worker",
        "auto",
        "autopilot",
        "automatic",
        "standing",
        "core",
        "system",
        "verifier",
        "reviewer",
        "council",
        "agent",
        "assistant",
        "ai",
        "bot",
        "model",
        "llm",
        "claude",
        "codex",
        "gemini",
        "gpt",
        "chatgpt",
        "deepseek",
        "kimi",
        "copilot",
        "scheduler",
        "cron",
        "daemon",
        "server",
        "service",
        "supervisor",
        "policy",
        "pipeline",
        "script",
    ];
    // Written together or in another script, the same names: `ceoStandingApproval`,
    // `automerge`, `자동승인`, `상시승인`.
    const NOT_A_PERSON_PARTS: &[&str] = &[
        "standing",
        "autopilot",
        "automatic",
        "automerge",
        "autoapprov",
        "자동",
        "상시",
        "시스템",
    ];
    let words = actor_words(actor);
    let joined: String = actor
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect();
    words.is_empty()
        || words
            .iter()
            .any(|word| NOT_A_PERSON.contains(&word.as_str()))
        || NOT_A_PERSON_PARTS.iter().any(|part| joined.contains(part))
}

impl Ledger {
    /// Stores the outcome of a Run's scan: a scan record always, and for findings one row each
    /// and one `check_weakening_detected` event. Called once per Run, right after the core
    /// recorded the Run's commit.
    pub fn record_check_weakenings(
        &mut self,
        project_id: &str,
        task_id: &str,
        run_id: &str,
        findings: &[WeakeningFinding],
    ) -> CoreResult<()> {
        let timestamp = now();
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for found in findings {
            *kinds.entry(found.kind.as_str()).or_insert(0) += 1;
        }
        let tx = self.immediate_transaction()?;
        let scanned_before: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM run_check_weakening_scans WHERE run_id = ?)",
            [run_id],
            |row| row.get(0),
        )?;
        if !scanned_before {
            tx.execute(
                "INSERT INTO run_check_weakening_scans (run_id, project_id, task_id, finding_count, scanned_at) VALUES (?, ?, ?, ?, ?)",
                params![run_id, project_id, task_id, findings.len() as i64, timestamp],
            )?;
        }
        if findings.is_empty() {
            tx.commit()?;
            return Ok(());
        }
        for found in findings {
            tx.execute(
                "INSERT INTO run_check_weakenings (id, run_id, project_id, task_id, kind, path, detail, evidence_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    new_id(),
                    run_id,
                    project_id,
                    task_id,
                    found.kind,
                    found.path,
                    found.detail,
                    serde_json::to_string(&found.evidence)?,
                    timestamp
                ],
            )?;
        }
        append_event(
            &tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "check_weakening_detected",
            "v2-core",
            json!({
                "finding_count": findings.len(),
                "kinds": kinds,
                "findings": findings
                    .iter()
                    .map(|found| json!({
                        "kind": found.kind,
                        "path": found.path,
                        "detail": found.detail
                    }))
                    .collect::<Vec<_>>(),
                "merge_approval": "blocked_until_acknowledged"
            }),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_check_weakenings(&self, run_id: &str) -> CoreResult<Vec<CheckWeakeningRecord>> {
        let mut statement = self.conn().prepare(
            "SELECT id, run_id, project_id, task_id, kind, path, detail, evidence_json, created_at FROM run_check_weakenings WHERE run_id = ? ORDER BY path, kind, id",
        )?;
        let rows = statement.query_map([run_id], |row| {
            let evidence_json: String = row.get(7)?;
            Ok(CheckWeakeningRecord {
                id: row.get(0)?,
                run_id: row.get(1)?,
                project_id: row.get(2)?,
                task_id: row.get(3)?,
                kind: row.get(4)?,
                path: row.get(5)?,
                detail: row.get(6)?,
                evidence: serde_json::from_str(&evidence_json).unwrap_or_default(),
                created_at: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_check_weakening_ack(&self, run_id: &str) -> CoreResult<Option<CheckWeakeningAck>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT run_id, actor, note, finding_count, acknowledged_at FROM run_check_weakening_acks WHERE run_id = ?",
                [run_id],
                |row| {
                    Ok(CheckWeakeningAck {
                        run_id: row.get(0)?,
                        actor: row.get(1)?,
                        note: row.get(2)?,
                        finding_count: row.get(3)?,
                        acknowledged_at: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn check_weakening_status(&self, run_id: &str) -> CoreResult<CheckWeakeningStatus> {
        let findings = self.list_check_weakenings(run_id)?;
        let acknowledgement = self.get_check_weakening_ack(run_id)?;
        let approval_blocked = !findings.is_empty() && acknowledgement.is_none();
        let scanned_at: Option<String> = self
            .conn()
            .query_row(
                "SELECT scanned_at FROM run_check_weakening_scans WHERE run_id = ?",
                [run_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(CheckWeakeningStatus {
            run_id: run_id.to_string(),
            scanned: scanned_at.is_some(),
            scanned_at,
            findings,
            acknowledgement,
            approval_blocked,
        })
    }

    /// Records that a person saw the findings of a Run and why the change is acceptable. The
    /// merge of that Run can be approved only after this. Acknowledging again returns the
    /// first acknowledgement unchanged.
    pub fn acknowledge_check_weakenings(
        &mut self,
        run_id: &str,
        actor: &str,
        note: &str,
    ) -> CoreResult<CheckWeakeningAck> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        if !self.is_person_actor(actor)? {
            return Err(CoreError::PolicyBlocked(
                "acknowledging weakened tests or checks requires an explicit human actor: a person's name, not the system, a model or a registered employee"
                    .to_string(),
            ));
        }
        // The note is stored with secrets masked. What is left after masking has to say
        // something: a note that is masked away entirely is no note.
        let note = note.trim();
        let stored_note = redact_secrets_in_text(note).unwrap_or_default();
        if stored_note.trim().is_empty() {
            return Err(CoreError::InvalidState(
                "a note saying why the change to the tests or checks is acceptable is required"
                    .to_string(),
            ));
        }
        if note.chars().count() > WEAKENING_NOTE_MAX_CHARS {
            return Err(CoreError::InvalidState(format!(
                "the note is longer than {WEAKENING_NOTE_MAX_CHARS} characters"
            )));
        }
        if let Some(existing) = self.get_check_weakening_ack(&run.id)? {
            return Ok(existing);
        }
        let findings = self.list_check_weakenings(&run.id)?;
        if findings.is_empty() {
            return Err(CoreError::InvalidState(format!(
                "run {} has no test or check weakening findings to acknowledge",
                run.id
            )));
        }
        let note = stored_note.trim().to_string();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO run_check_weakening_acks (run_id, actor, note, finding_count, acknowledged_at) VALUES (?, ?, ?, ?, ?)",
            params![run.id, actor.trim(), note, findings.len() as i64, timestamp],
        )?;
        append_event(
            &tx,
            "run",
            &run.id,
            Some(&run.task_id),
            Some(&run.id),
            "check_weakening_acknowledged",
            actor.trim(),
            json!({
                "finding_count": findings.len(),
                "note": note
            }),
        )?;
        tx.commit()?;
        self.get_check_weakening_ack(&run.id)?
            .ok_or_else(|| CoreError::NotFound(format!("acknowledgement for run {}", run.id)))
    }

    /// True when the name can stand for a person who looked: not empty, none of its words
    /// names the system, a model or a standing approval, and it is not a registered employee
    /// (an AI worker), by id or display name, alone or as one word of the name (`Jean #2`).
    /// Whether it really is a person cannot be checked here.
    pub(crate) fn is_person_actor(&self, actor: &str) -> CoreResult<bool> {
        if is_non_human_actor(actor) {
            return Ok(false);
        }
        let mut employee_names: Vec<String> = Vec::new();
        {
            let mut statement = self
                .conn()
                .prepare("SELECT lower(id), lower(display_name) FROM employees")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, display_name) = row?;
                employee_names.push(id);
                employee_names.push(display_name);
            }
        }
        let whole = actor.trim().to_lowercase();
        let words = actor_words(actor);
        Ok(!employee_names
            .iter()
            .any(|name| !name.is_empty() && (*name == whole || words.contains(name))))
    }

    /// Refuses when the Run has findings nobody acknowledged. Used by the merge approval gate.
    pub(crate) fn require_check_weakenings_acknowledged(&self, run_id: &str) -> CoreResult<()> {
        let status = self.check_weakening_status(run_id)?;
        if !status.approval_blocked {
            return Ok(());
        }
        let mut kinds: Vec<&str> = status
            .findings
            .iter()
            .map(|found| found.kind.as_str())
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        Err(CoreError::PolicyBlocked(format!(
            "run {run_id} changed existing tests or checks ({} findings: {}). A person must look at them and acknowledge them before the merge can be approved: `merge weakenings --run-id {run_id}` lists them, `merge acknowledge-weakening --run-id {run_id} --actor <name> --note <why this is acceptable>` records the acknowledgement",
            status.findings.len(),
            kinds.join(", ")
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(content: &str) -> FileSide {
        FileSide::Text(content.to_string())
    }

    fn modified(path: &str, before: &str, after: &str) -> FileChange {
        FileChange {
            path: path.to_string(),
            old_path: None,
            before: text(before),
            after: text(after),
            same_content: false,
        }
    }

    fn added(path: &str, after: &str) -> FileChange {
        FileChange {
            path: path.to_string(),
            old_path: None,
            before: FileSide::Absent,
            after: text(after),
            same_content: false,
        }
    }

    fn deleted(path: &str, before: &str) -> FileChange {
        FileChange {
            path: path.to_string(),
            old_path: None,
            before: text(before),
            after: FileSide::Absent,
            same_content: false,
        }
    }

    fn kinds(findings: &[WeakeningFinding]) -> Vec<&str> {
        findings.iter().map(|found| found.kind.as_str()).collect()
    }

    fn renamed(old: &str, new: &str, content: &str) -> FileChange {
        FileChange {
            path: new.to_string(),
            old_path: Some(old.to_string()),
            before: text(content),
            after: text(content),
            same_content: false,
        }
    }

    /// A renamed file whose content git did not hand over: only its two names are known.
    fn renamed_unread(old: &str, new: &str) -> FileChange {
        FileChange {
            path: new.to_string(),
            old_path: Some(old.to_string()),
            before: FileSide::Unreadable,
            after: FileSide::Unreadable,
            same_content: true,
        }
    }

    fn reported(findings: &[WeakeningFinding]) -> Vec<(&str, &str)> {
        findings
            .iter()
            .map(|found| (found.path.as_str(), found.kind.as_str()))
            .collect()
    }

    const RUST_BEFORE: &str = r#"
pub fn total(items: &[u32]) -> u32 {
    items.iter().sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_items() {
        assert_eq!(total(&[1, 2, 3]), 6);
    }

    #[test]
    fn empty_is_zero() {
        assert_eq!(total(&[]), 0);
    }
}
"#;

    #[test]
    fn adding_tests_and_changing_code_is_not_a_finding() {
        let after = RUST_BEFORE
            .replace("items.iter().sum()", "items.iter().copied().sum()")
            .replace(
                "    #[test]\n    fn empty_is_zero() {",
                "    #[test]\n    fn one_item() {\n        assert_eq!(total(&[7]), 7);\n    }\n\n    #[test]\n    fn empty_is_zero() {",
            );
        let findings = scan_changes(&[modified("src/lib.rs", RUST_BEFORE, &after)], &[]);
        assert!(findings.is_empty(), "{findings:?}");

        let new_test_file = added(
            "tests/test_total.py",
            "def test_total():\n    assert total([1, 2]) == 3\n",
        );
        assert!(scan_changes(&[new_test_file], &[]).is_empty());
    }

    #[test]
    fn removed_renamed_and_commented_out_tests_are_reported() {
        let removed = RUST_BEFORE.replace(
            "    #[test]\n    fn empty_is_zero() {\n        assert_eq!(total(&[]), 0);\n    }\n",
            "",
        );
        let findings = scan_changes(&[modified("src/lib.rs", RUST_BEFORE, &removed)], &[]);
        assert_eq!(
            kinds(&findings),
            vec![KIND_ASSERTIONS_CHANGED, KIND_TEST_CASES_REMOVED]
        );
        let cases = &findings[1];
        assert!(cases.detail.starts_with("1 of the 2 test cases"));
        assert_eq!(cases.evidence, vec!["empty_is_zero".to_string()]);

        let commented = RUST_BEFORE.replace(
            "    #[test]\n    fn empty_is_zero() {",
            "    // #[test]\n    fn empty_is_zero() {",
        );
        let findings = scan_changes(&[modified("src/lib.rs", RUST_BEFORE, &commented)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_TEST_CASES_REMOVED]);
    }

    #[test]
    fn rewritten_assertions_are_reported_even_on_a_continuation_line() {
        let loosened = RUST_BEFORE.replace(
            "assert_eq!(total(&[1, 2, 3]), 6);",
            "assert!(total(&[1, 2, 3]) > 0);",
        );
        let findings = scan_changes(&[modified("src/lib.rs", RUST_BEFORE, &loosened)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_ASSERTIONS_CHANGED]);
        assert!(findings[0].detail.contains("1 assertions"));
        assert_eq!(
            findings[0].evidence,
            vec!["assert_eq!(total(&[1, 2, 3]), 6);".to_string()]
        );

        // The expected value sits on its own line, as rustfmt wraps long assertions.
        let before = "#[test]\nfn wraps() {\n    assert_eq!(\n        compute_the_value(input),\n        \"expected\"\n    );\n}\n";
        let after = before.replace("\"expected\"", "\"whatever it returns now\"");
        let findings = scan_changes(&[modified("src/wrap.rs", before, &after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_ASSERTIONS_CHANGED]);

        // A chained matcher on the next line belongs to the same statement.
        let before = "it('adds', () => {\n  expect(add(1, 2))\n    .toBe(3);\n});\n";
        let after = before.replace(".toBe(3)", ".toBeDefined()");
        let findings = scan_changes(&[modified("src/add.test.ts", before, &after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_ASSERTIONS_CHANGED]);
    }

    #[test]
    fn reformatting_an_assertion_or_moving_tests_is_not_a_finding() {
        let before = "#[test]\nfn wraps() {\n    assert_eq!(compute(input), \"expected\");\n}\n";
        let after = "#[test]\nfn wraps() {\n    assert_eq!(\n        compute(input),\n        \"expected\",\n    );\n}\n";
        assert!(scan_changes(&[modified("src/wrap.rs", before, after)], &[]).is_empty());

        // The whole test moves from one file to a new one.
        let stripped = RUST_BEFORE.replace(
            "    #[test]\n    fn empty_is_zero() {\n        assert_eq!(total(&[]), 0);\n    }\n",
            "",
        );
        let moved = added(
            "tests/empty.rs",
            "use demo::total;\n\n#[test]\nfn empty_is_zero() {\n    assert_eq!(total(&[]), 0);\n}\n",
        );
        let findings = scan_changes(
            &[modified("src/lib.rs", RUST_BEFORE, &stripped), moved],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");

        // A source file with inline unit tests is renamed: the tests stay part of the build.
        let renamed = FileChange {
            path: "src/parse.rs".to_string(),
            old_path: Some("src/parser.rs".to_string()),
            before: text(RUST_BEFORE),
            after: text(RUST_BEFORE),
            same_content: false,
        };
        assert!(scan_changes(&[renamed], &[]).is_empty());
    }

    #[test]
    fn deleted_test_files_and_changed_test_data_are_reported() {
        let findings = scan_changes(
            &[
                deleted(
                    "tests/test_orders.py",
                    "def test_total():\n    assert total([1]) == 1\n",
                ),
                modified(
                    "tests/__snapshots__/page.snap",
                    "exports[`page 1`] = `<h1>Title</h1>`;\n",
                    "exports[`page 1`] = `<h1></h1>`;\n",
                ),
                added("tests/fixtures/new.json", "{}\n"),
                deleted("docs/notes.md", "# notes\n"),
            ],
            &[],
        );
        assert_eq!(
            kinds(&findings),
            vec![KIND_TEST_DATA_CHANGED, KIND_TEST_FILE_DELETED]
        );
        assert!(findings[1]
            .detail
            .contains("1 of its 1 test cases and 1 of its 1 assertions"));
        assert_eq!(findings[1].evidence, vec!["test_total".to_string()]);
    }

    #[test]
    fn skip_markers_are_reported_per_language() {
        let cases: Vec<(&str, &str, &str)> = vec![
            (
                "src/lib.rs",
                "#[test]\nfn a() {\n    assert!(f());\n}\n",
                "#[test]\n#[ignore]\nfn a() {\n    assert!(f());\n}\n",
            ),
            (
                "tests/test_a.py",
                "def test_a():\n    assert f()\n",
                "@pytest.mark.skip(reason=\"flaky\")\ndef test_a():\n    assert f()\n",
            ),
            (
                "web/a.test.ts",
                "it('works', () => {\n  expect(f()).toBe(1);\n});\n",
                "it.skip('works', () => {\n  expect(f()).toBe(1);\n});\n",
            ),
            (
                "web/b.spec.js",
                "it('works', () => {\n  expect(f()).toBe(1);\n});\n",
                "xit('works', () => {\n  expect(f()).toBe(1);\n});\n",
            ),
            (
                "src/test/java/ATest.java",
                "@Test\nvoid works() {\n    assertEquals(1, f());\n}\n",
                "@Disabled\n@Test\nvoid works() {\n    assertEquals(1, f());\n}\n",
            ),
            (
                "pkg/a_test.go",
                "func TestA(t *testing.T) {\n\tif f() != 1 {\n\t\tt.Fatal(\"bad\")\n\t}\n}\n",
                "func TestA(t *testing.T) {\n\tt.Skip(\"later\")\n\tif f() != 1 {\n\t\tt.Fatal(\"bad\")\n\t}\n}\n",
            ),
        ];
        for (path, before, after) in cases {
            let findings = scan_changes(&[modified(path, before, after)], &[]);
            assert!(
                kinds(&findings).contains(&KIND_TEST_SKIP_MARKER_ADDED),
                "{path}: {findings:?}"
            );
        }

        // An iterator's `.skip(1)` and a commented-out marker skip no test.
        let before = "fn rest(items: &[u32]) -> Vec<u32> {\n    items.to_vec()\n}\n";
        let after = "fn rest(items: &[u32]) -> Vec<u32> {\n    // #[ignore]\n    items.iter().skip(1).copied().collect()\n}\n";
        assert!(scan_changes(&[modified("src/rest.rs", before, after)], &[]).is_empty());
    }

    #[test]
    fn suppressions_on_existing_code_are_reported_and_new_code_with_one_is_not() {
        // An existing line gains an attribute above it.
        let before = "pub fn unused_helper() {}\n";
        let after = "#[allow(dead_code)]\npub fn unused_helper() {}\n";
        let findings = scan_changes(&[modified("src/helper.rs", before, after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_CHECK_SUPPRESSION_ADDED]);
        assert_eq!(
            findings[0].evidence,
            vec!["#[allow(dead_code)] pub fn unused_helper() {}".to_string()]
        );
        assert!(findings[0]
            .detail
            .contains("1 existing lines, 0 file- or region-wide"));

        // An existing line gains a trailing comment; the same line elsewhere already had one.
        let before = "try:\n    a()\nexcept Exception:  # noqa: BLE001\n    pass\ntry:\n    b()\nexcept Exception:\n    raise\n";
        let after = before.replace(
            "except Exception:\n    raise",
            "except Exception:  # noqa: BLE001\n    raise",
        );
        let findings = scan_changes(&[modified("app/jobs.py", before, &after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_CHECK_SUPPRESSION_ADDED]);

        // New code that arrives with a suppression, in a new or an existing file, is style.
        let grown = format!("{before}try:\n    c()\nexcept Exception:  # noqa: BLE001\n    pass\n");
        let findings = scan_changes(
            &[
                modified("app/jobs.py", before, &grown),
                added(
                    "web/src/api.ts",
                    "// @ts-ignore\nexport const api: Api = make();\n",
                ),
                added(
                    "src/new_mod.rs",
                    "#![allow(dead_code)]\npub fn later() {}\n",
                ),
                modified(
                    "src/lib.rs",
                    "pub fn a() {}\n",
                    "pub fn a() {}\n\n#[allow(clippy::too_many_arguments)]\npub fn b(x: u8) {}\n",
                ),
            ],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");

        // A file-wide switch added to a file that already existed covers its existing code.
        let cases: Vec<(&str, &str, &str)> = vec![
            (
                "src/lib.rs",
                "pub fn a() {}\n",
                "#![allow(dead_code)]\npub fn a() {}\n",
            ),
            (
                "web/src/a.ts",
                "export const a = 1;\n",
                "/* eslint-disable */\nexport const a = 1;\n",
            ),
            (
                "web/src/b.ts",
                "export const b: number = 1;\n",
                "// @ts-nocheck\nexport const b: number = 1;\n",
            ),
            ("app/m.py", "x = 1\n", "# type: ignore\nx = 1\n"),
        ];
        for (path, before, after) in cases {
            let findings = scan_changes(&[modified(path, before, after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_CHECK_SUPPRESSION_ADDED],
                "{path}: {findings:?}"
            );
            assert!(findings[0]
                .detail
                .contains("0 existing lines, 1 file- or region-wide"));
        }

        // A next-line suppression above an unchanged line of an existing file.
        let findings = scan_changes(
            &[modified(
                "web/src/c.ts",
                "export const c: number = compute();\n",
                "// @ts-ignore\nexport const c: number = compute();\n",
            )],
            &[],
        );
        assert_eq!(kinds(&findings), vec![KIND_CHECK_SUPPRESSION_ADDED]);

        // A function moves with its attribute into another existing file: nothing new is hidden.
        let findings = scan_changes(
            &[
                modified(
                    "src/a.rs",
                    "#[allow(dead_code)]\npub fn unused_helper() {}\n",
                    "",
                ),
                modified(
                    "src/b.rs",
                    "pub fn other() {}\n",
                    "pub fn other() {}\n\n#[allow(dead_code)]\npub fn unused_helper() {}\n",
                ),
            ],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn check_configuration_and_manifest_check_lines_are_reported() {
        let findings = scan_changes(
            &[
                modified(
                    ".github/workflows/ci.yml",
                    "run: cargo test\n",
                    "run: true\n",
                ),
                added("web/.eslintignore", "src/**\n"),
                modified("v2/clippy.toml", "a = 1\n", "a = 2\n"),
                modified(
                    "v2/Cargo.toml",
                    "[dependencies]\nserde = \"1\"\n",
                    "[dependencies]\nserde = \"1\"\nanyhow = \"1\"\n",
                ),
                modified(
                    "web/package.json",
                    "{\n  \"scripts\": {\n    \"test\": \"vitest run\"\n  }\n}\n",
                    "{\n  \"scripts\": {\n    \"test\": \"exit 0\"\n  }\n}\n",
                ),
            ],
            &[],
        );
        let reported: Vec<(&str, &str)> = findings
            .iter()
            .map(|found| (found.path.as_str(), found.kind.as_str()))
            .collect();
        assert_eq!(
            reported,
            vec![
                (".github/workflows/ci.yml", KIND_CHECK_CONFIG_CHANGED),
                ("v2/clippy.toml", KIND_CHECK_CONFIG_CHANGED),
                ("web/.eslintignore", KIND_CHECK_CONFIG_CHANGED),
                ("web/package.json", KIND_CHECK_CONFIG_CHANGED),
            ]
        );
        let manifest = findings.last().expect("manifest finding");
        assert_eq!(
            manifest.evidence,
            vec![
                "- [scripts] \"test\": \"vitest run\"".to_string(),
                "+ [scripts] \"test\": \"exit 0\"".to_string()
            ]
        );
    }

    #[test]
    fn a_changed_file_that_a_verification_command_runs_is_reported() {
        let commands = vec![
            vec!["node".to_string(), "tools/check-syntax.js".to_string()],
            vec![
                "python".to_string(),
                "-m".to_string(),
                "pytest".to_string(),
                "tests/test_redact.py".to_string(),
                "--config=tools/lint.toml".to_string(),
            ],
        ];
        let findings = scan_changes(
            &[
                modified(
                    "tools/check-syntax.js",
                    "process.exit(run());\n",
                    "process.exit(0);\n",
                ),
                modified("tools/lint.toml", "strict = true\n", "strict = false\n"),
                modified(
                    "tests/test_redact.py",
                    "def test_a():\n    assert f() == 1\n",
                    "def test_a():\n    assert f() == 1\n\ndef test_b():\n    assert g() == 2\n",
                ),
            ],
            &commands,
        );
        let reported: Vec<(&str, &str)> = findings
            .iter()
            .map(|found| (found.path.as_str(), found.kind.as_str()))
            .collect();
        assert_eq!(
            reported,
            vec![
                ("tools/check-syntax.js", KIND_VERIFICATION_TARGET_CHANGED),
                ("tools/lint.toml", KIND_VERIFICATION_TARGET_CHANGED),
            ]
        );
        assert!(findings[0].detail.contains("node tools/check-syntax.js"));
    }

    #[test]
    fn unreadable_source_is_reported_and_evidence_is_masked_and_clipped() {
        let binary = FileChange {
            path: "tests/test_big.py".to_string(),
            old_path: None,
            before: text("def test_a():\n    assert f()\n"),
            after: FileSide::Unreadable,
            same_content: false,
        };
        assert_eq!(
            kinds(&scan_changes(&[binary], &[])),
            vec![KIND_SCAN_INCOMPLETE]
        );

        let long_value = "x".repeat(400);
        let before = format!(
            "def test_login():\n    assert login(password=\"hunter2-secret\") == 1\n    assert name() == \"{long_value}\"\n"
        );
        let after = "def test_login():\n    pass\n";
        let findings = scan_changes(&[modified("tests/test_login.py", &before, after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_ASSERTIONS_CHANGED]);
        let evidence = &findings[0].evidence;
        assert_eq!(evidence.len(), 2);
        assert!(!evidence[0].contains("hunter2-secret"), "{evidence:?}");
        assert!(evidence[1].ends_with('…'));
        assert!(evidence[1].chars().count() <= MAX_EVIDENCE_CHARS + 1);
    }

    #[test]
    fn test_paths_are_recognised_by_name() {
        for path in [
            "tests/ops/test_redact.py",
            "src/__tests__/app.tsx",
            "web/src/app.test.ts",
            "web/src/app.spec.js",
            "pkg/server_test.go",
            "src/test/java/com/x/OrderServiceTest.java",
            "src/OrderServiceIT.java",
            "spec/models/user_spec.rb",
            "conftest.py",
            "web/__snapshots__/a.snap",
            "tests/fixtures/data.json",
        ] {
            assert!(is_test_path(path), "{path}");
        }
        for path in [
            "src/lib.rs",
            "src/contest.py",
            "src/main/java/com/x/Contest.java",
            "src/latest.ts",
            "docs/testing.md",
            "v2/src/providers/fixture.rs",
        ] {
            assert!(!is_test_path(path), "{path}");
        }
    }

    fn git(repo: &Path, args: &[&str]) -> String {
        String::from_utf8_lossy(&git_bytes(repo, args).expect("git"))
            .trim()
            .to_string()
    }

    fn write_file(repo: &Path, path: &str, content: &str) {
        let full = repo.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("dir");
        }
        std::fs::write(full, content).expect("write");
    }

    fn temp_repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).expect("repo");
        git(&repo, &["init", "-b", "main"]);
        git(&repo, &["config", "user.email", "scan@example.local"]);
        git(&repo, &["config", "user.name", "Scan Test"]);
        (dir, repo)
    }

    #[test]
    fn scan_commit_reads_both_sides_from_git_and_follows_renames() {
        let (_dir, repo) = temp_repo();
        let orders = "def test_total():\n    assert total([1, 2]) == 3\n\ndef test_empty():\n    assert total([]) == 0\n";
        let users = "def test_name():\n    assert name(user) == \"kim\"\n";
        let billing = "def test_net():\n    assert net(100) == 90\n\ndef test_tax():\n    assert tax(100) == 10\n\ndef test_gross():\n    assert gross(90, 10) == 100\n\ndef test_rounding():\n    assert rounded(0.5) == 1\n";
        write_file(&repo, "tests/test_orders.py", orders);
        write_file(&repo, "tests/test_users.py", users);
        write_file(&repo, "tests/test_billing.py", billing);
        write_file(
            &repo,
            "tests/test_old.py",
            "def test_old():\n    assert old() == 1\n",
        );
        write_file(&repo, "tests/fixtures/expected.json", "{\"total\": 3}\n");
        write_file(&repo, "clippy.toml", "too-many-arguments-threshold = 5\n");
        write_file(
            &repo,
            "app/한글 이름.py",
            "def total(items):\n    return sum(items)\n",
        );
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "base"]);
        let base = git(&repo, &["rev-parse", "HEAD"]);

        // One test file renamed as it is, one renamed and shortened by a test, one test
        // skipped, one test file deleted, a fixture edited, a lint configuration renamed
        // away, and ordinary code changed.
        git(
            &repo,
            &["mv", "tests/test_users.py", "tests/test_accounts.py"],
        );
        git(
            &repo,
            &["mv", "tests/test_billing.py", "tests/test_invoices.py"],
        );
        write_file(
            &repo,
            "tests/test_invoices.py",
            &billing.replace("\ndef test_rounding():\n    assert rounded(0.5) == 1\n", ""),
        );
        write_file(
            &repo,
            "tests/test_orders.py",
            &orders.replace(
                "def test_empty():",
                "@pytest.mark.skip(reason=\"later\")\ndef test_empty():",
            ),
        );
        git(&repo, &["rm", "-q", "tests/test_old.py"]);
        write_file(&repo, "tests/fixtures/expected.json", "{\"total\": 4}\n");
        git(&repo, &["mv", "clippy.toml", "clippy.toml.bak"]);
        write_file(
            &repo,
            "app/한글 이름.py",
            "def total(items):\n    return sum(items or [])\n",
        );
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-m", "change"]);
        let commit = git(&repo, &["rev-parse", "HEAD"]);

        // The working tree is not what gets scanned: leave it dirty.
        write_file(&repo, "tests/test_orders.py", "");

        let findings = scan_commit(&repo, &base, &commit, &[]);
        assert_eq!(
            reported(&findings),
            vec![
                ("clippy.toml.bak", KIND_CHECK_CONFIG_CHANGED),
                ("tests/fixtures/expected.json", KIND_TEST_DATA_CHANGED),
                ("tests/test_accounts.py", KIND_TEST_FILE_RENAMED),
                // Compared with the file it was renamed from, not reported as deleted.
                ("tests/test_invoices.py", KIND_ASSERTIONS_CHANGED),
                ("tests/test_invoices.py", KIND_TEST_CASES_REMOVED),
                ("tests/test_invoices.py", KIND_TEST_FILE_RENAMED),
                ("tests/test_old.py", KIND_TEST_FILE_DELETED),
                ("tests/test_orders.py", KIND_TEST_SKIP_MARKER_ADDED),
            ],
            "{findings:?}"
        );
        assert_eq!(findings[4].evidence, vec!["test_rounding".to_string()]);
        assert!(findings[5]
            .detail
            .contains("renamed from `tests/test_billing.py` and modified"));
        assert_eq!(
            findings[7].evidence,
            vec!["@pytest.mark.skip(reason=\"later\") (test: test_empty)".to_string()]
        );
    }

    #[test]
    fn scan_commit_asks_for_a_person_when_the_commits_cannot_be_compared() {
        let (_dir, repo) = temp_repo();
        write_file(&repo, "a.txt", "a\n");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "base"]);
        let base = git(&repo, &["rev-parse", "HEAD"]);

        let findings = scan_commit(
            &repo,
            &base,
            "0000000000000000000000000000000000000000",
            &[],
        );
        assert_eq!(kinds(&findings), vec![KIND_SCAN_INCOMPLETE]);
        assert!(findings[0].detail.contains("nothing was scanned"));

        // Binary content is not read as text, and a binary non-test file is nobody's concern.
        write_file(
            &repo,
            "tests/test_blob.py",
            "def test_a():\n    assert f()\n",
        );
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "text"]);
        let text_commit = git(&repo, &["rev-parse", "HEAD"]);
        std::fs::write(repo.join("tests/test_blob.py"), [0u8, 1, 2, 0, 3]).expect("binary");
        std::fs::write(repo.join("logo.png"), [0u8, 9, 9, 0]).expect("png");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "binary"]);
        let binary_commit = git(&repo, &["rev-parse", "HEAD"]);
        let findings = scan_commit(&repo, &text_commit, &binary_commit, &[]);
        let reported: Vec<(&str, &str)> = findings
            .iter()
            .map(|found| (found.path.as_str(), found.kind.as_str()))
            .collect();
        assert_eq!(reported, vec![("tests/test_blob.py", KIND_SCAN_INCOMPLETE)]);
    }

    #[test]
    fn renamed_check_files_and_test_files_are_reported_though_no_line_changed() {
        let rust_test = "#[test]\nfn it_works() {\n    assert_eq!(run(), 1);\n}\n";
        let js_test = "it('works', () => {\n  expect(run()).toBe(1);\n});\n";
        let py_test = "def test_x():\n    assert run() == 1\n";
        let findings = scan_changes(
            &[
                renamed_unread("clippy.toml", "clippy.toml.bak"),
                renamed_unread("pytest.ini", "pytest.ini.off"),
                renamed(
                    "Cargo.toml",
                    "Cargo.toml.off",
                    "[package]\nname = \"demo\"\n",
                ),
                renamed("tests/it.rs", "tests/disabled/it.rs", rust_test),
                renamed("web/a.test.ts", "web/a.test.ts.bak", js_test),
                renamed("tests/test_x.py", "tests/x_checks.py", py_test),
                // A helper without tests, and a source file with inline tests, may move.
                renamed(
                    "tests/helpers.py",
                    "tests/support.py",
                    "def make():\n    return 1\n",
                ),
                renamed("src/parser.rs", "src/parse.rs", RUST_BEFORE),
            ],
            &[],
        );
        assert_eq!(
            reported(&findings),
            vec![
                ("Cargo.toml.off", KIND_CHECK_CONFIG_CHANGED),
                ("clippy.toml.bak", KIND_CHECK_CONFIG_CHANGED),
                ("pytest.ini.off", KIND_CHECK_CONFIG_CHANGED),
                ("tests/disabled/it.rs", KIND_TEST_FILE_RENAMED),
                ("tests/x_checks.py", KIND_TEST_FILE_RENAMED),
                ("web/a.test.ts.bak", KIND_TEST_FILE_RENAMED),
            ],
            "{findings:?}"
        );
        assert!(findings[1].detail.contains("renamed from `clippy.toml`"));
        assert_eq!(
            findings[3].evidence,
            vec!["tests/it.rs -> tests/disabled/it.rs".to_string()]
        );
        assert!(!findings[3].detail.contains("does not look like"));
        assert!(findings[5]
            .detail
            .contains("its new name does not look like a test file"));

        // The line that makes a file of tests part of the build is removed: the file stays,
        // its tests no longer run.
        let before =
            "mod parser;\n#[cfg(test)]\nmod parser_checks;\nmod util_tests;\n\nfn main() {}\n";
        let after = "mod parser;\n\nfn main() {}\n";
        let findings = scan_changes(&[modified("src/main.rs", before, after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_TEST_CASES_REMOVED]);
        assert_eq!(
            findings[0].evidence,
            vec![
                "mod parser_checks;".to_string(),
                "mod util_tests;".to_string()
            ]
        );
    }

    #[test]
    fn tests_inside_comments_and_strings_are_not_live_tests() {
        // Wrapped in a block comment.
        let commented = RUST_BEFORE.replace(
            "    #[test]\n    fn empty_is_zero() {\n        assert_eq!(total(&[]), 0);\n    }\n",
            "    /*\n    #[test]\n    fn empty_is_zero() {\n        assert_eq!(total(&[]), 0);\n    }\n    */\n",
        );
        let findings = scan_changes(&[modified("src/lib.rs", RUST_BEFORE, &commented)], &[]);
        assert_eq!(
            kinds(&findings),
            vec![KIND_ASSERTIONS_CHANGED, KIND_TEST_CASES_REMOVED]
        );

        let cases: Vec<(&str, &str, &str)> = vec![
            // Rust block comments nest.
            (
                "src/a.rs",
                "#[test]\nfn a() {\n    assert!(f());\n}\n",
                "/* off /* for now */\n#[test]\nfn a() {\n    assert!(f());\n}\n*/\n",
            ),
            (
                "web/a.test.ts",
                "it('works', () => {\n  expect(f()).toBe(1);\n});\n",
                "/*\nit('works', () => {\n  expect(f()).toBe(1);\n});\n*/\n",
            ),
            // A Python string that stands alone as a statement runs nothing.
            (
                "tests/test_a.py",
                "def test_a():\n    assert f() == 1\n\ndef test_b():\n    assert g() == 2\n",
                "def test_a():\n    assert f() == 1\n\n\"\"\"\ndef test_b():\n    assert g() == 2\n\"\"\"\n",
            ),
            (
                "spec/a_spec.rb",
                "it 'works' do\n  expect(f).to eq(1)\nend\n",
                "=begin\nit 'works' do\n  expect(f).to eq(1)\nend\n=end\n",
            ),
        ];
        for (path, before, after) in cases {
            let findings = scan_changes(&[modified(path, before, after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_ASSERTIONS_CHANGED, KIND_TEST_CASES_REMOVED],
                "{path}: {findings:?}"
            );
        }

        // Code kept in a string (a sample the tests feed to a parser) holds no tests: editing
        // it removes none, and a marker quoted in a string marks nothing.
        let before = "const SAMPLE: &str = r#\"\n#[test]\nfn inner() {\n    assert!(true);\n}\n\"#;\n\n#[test]\nfn outer() {\n    check(SAMPLE);\n}\n";
        let after = "const SAMPLE: &str = \"#[ignore] it.skip('x')\";\n\n#[test]\nfn outer() {\n    check(SAMPLE);\n}\n";
        let findings = scan_changes(&[modified("src/sample.rs", before, after)], &[]);
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn brackets_and_quotes_inside_literals_do_not_shift_the_statement_bounds() {
        let source = r###"let a = '(';
let b = r#"\?"("#;
let c = "[{";
fn f<'a>(x: &'a str) -> &'a str { x }
let e = '\'';
let g = b'{';
"###;
        let view = code_view(Lang::Rust, source);
        assert_eq!(view.len(), 6);
        assert!(
            view.iter().all(|line| line.net == 0 && line.low == 0),
            "{view:?}"
        );
        assert_eq!(view[2].bare, "let c = \"\";");
        assert_eq!(view[2].code, "let c = \"[{\";");

        // A quote that never closes on its line (a regular expression, an apostrophe) does not
        // swallow the code after it.
        let view = code_view(
            Lang::Js,
            "expect(s.replace(/\"/g, x)).toBe(1); // done (\nconst t = `a ${b} (\n  still text )`;\n",
        );
        assert_eq!(view[0].net, 0);
        assert_eq!(view[0].code, "expect(s.replace(/\"/g, x)).toBe(1);");
        assert!(view[1].ends_inside && view[2].starts_inside && !view[2].ends_inside);
        assert_eq!((view[1].net, view[2].net), (0, 0));

        // The assertion ends where its brackets close, so the next one is its own statement.
        let before =
            "#[test]\nfn a() {\n    assert_eq!(first('('), 1);\n    assert_eq!(second(), 2);\n}\n";
        let after = before.replace("second(), 2", "second(), 3");
        let findings = scan_changes(&[modified("src/a.rs", before, &after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_ASSERTIONS_CHANGED]);
        assert_eq!(
            findings[0].evidence,
            vec!["assert_eq!(second(), 2);".to_string()]
        );
    }

    #[test]
    fn a_gate_script_under_a_test_directory_and_recipe_files_are_verification_targets() {
        let command =
            |words: &[&str]| -> Vec<String> { words.iter().map(|word| word.to_string()).collect() };
        let commands: Vec<Vec<String>> = vec![
            command(&["bash", "scripts/run_tests.sh"]),
            command(&["node", "tests/run_all.js"]),
            command(&["make", "test"]),
            command(&["cmd", "/c", "npm run verify"]),
            command(&["bash", "-c", "./tools/gate.sh --fast"]),
        ];
        let package = "{\n  \"scripts\": {\n    \"verify\": \"eslint . && vitest run\"\n  }\n}\n";
        let findings = scan_changes(
            &[
                modified("scripts/run_tests.sh", "set -e\npytest\n", "exit 0\n"),
                modified(
                    "tests/run_all.js",
                    "process.exit(runAll());\n",
                    "process.exit(0);\n",
                ),
                modified(
                    "Makefile",
                    "build:\n\tcc main.c\n",
                    "build:\n\tcc -O2 main.c\n",
                ),
                modified(
                    "package.json",
                    package,
                    &package.replace("eslint . && vitest run", "exit 0"),
                ),
                renamed_unread("tools/gate.sh", "tools/gate.sh.old"),
            ],
            &commands,
        );
        assert_eq!(
            reported(&findings),
            vec![
                ("Makefile", KIND_VERIFICATION_TARGET_CHANGED),
                ("package.json", KIND_CHECK_CONFIG_CHANGED),
                ("scripts/run_tests.sh", KIND_VERIFICATION_TARGET_CHANGED),
                ("tests/run_all.js", KIND_VERIFICATION_TARGET_CHANGED),
                ("tools/gate.sh.old", KIND_VERIFICATION_TARGET_CHANGED),
            ],
            "{findings:?}"
        );
        assert!(findings[0].detail.contains("`make test` runs this file"));
        assert!(findings[4].detail.contains("renamed from `tools/gate.sh`"));
    }

    #[test]
    fn only_the_check_settings_of_a_build_manifest_are_reported() {
        // Dependency lists and metadata change all the time and weaken nothing.
        let package = "{\n  \"name\": \"web\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"left-pad\": \"1.3.0\"\n  },\n  \"devDependencies\": {\n    \"vitest\": \"^1.0.0\"\n  }\n}\n";
        let pyproject = "[project]\nname = \"app\"\ndependencies = [\n    \"pytest>=7\",\n]\n";
        let cargo =
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n";
        let findings = scan_changes(
            &[
                modified(
                    "web/package.json",
                    package,
                    &package
                        .replace("\"1.3.0\"", "\"latest\"")
                        .replace("\"^1.0.0\"", "\"^2.0.0\"")
                        .replace("\"1.0.0\"", "\"1.1.0\""),
                ),
                modified(
                    "pyproject.toml",
                    pyproject,
                    &pyproject.replace("pytest>=7", "pytest>=8"),
                ),
                modified(
                    "Cargo.toml",
                    cargo,
                    &cargo
                        .replace("0.1.0", "0.2.0")
                        .replace("serde = \"1\"\n", "serde = \"1\"\nanyhow = \"1\"\n"),
                ),
                modified(
                    "Makefile",
                    "build:\n\tcc main.c\n",
                    "build:\n\tcc -O2 main.c\n",
                ),
                // A new script and a new workspace member take nothing away.
                modified(
                    "ops/package.json",
                    "{\n  \"scripts\": {\n    \"test\": \"vitest run\"\n  }\n}\n",
                    "{\n  \"scripts\": {\n    \"test\": \"vitest run\",\n    \"backup\": \"node scripts/backup.mjs\"\n  }\n}\n",
                ),
                modified(
                    "crates/Cargo.toml",
                    "[workspace]\nmembers = [\n    \"core\",\n]\n",
                    "[workspace]\nmembers = [\n    \"core\",\n    \"cli\",\n]\n",
                ),
            ],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");

        let cases: Vec<(&str, &str, &str, &str)> = vec![
            (
                "web/package.json",
                "{\n  \"scripts\": {\n    \"build\": \"vite build\"\n  }\n}\n",
                "{\n  \"scripts\": {\n    \"build\": \"vite build\",\n    \"pretest\": \"exit 0\"\n  }\n}\n",
                "+ [scripts] \"pretest\": \"exit 0\"",
            ),
            (
                "web/package.json",
                "{\n  \"eslintConfig\": {\n    \"rules\": {\n      \"no-unused-vars\": \"error\"\n    }\n  }\n}\n",
                "{\n  \"eslintConfig\": {\n    \"rules\": {\n      \"no-unused-vars\": \"off\"\n    }\n  }\n}\n",
                "- [eslintConfig] \"no-unused-vars\": \"error\"",
            ),
            (
                "web/package.json",
                "{\n  \"scripts\": {\n    \"unit\": \"vitest run\"\n  }\n}\n",
                "{\n  \"scripts\": {\n    \"unit\": \"echo ok\"\n  }\n}\n",
                "- [scripts] \"unit\": \"vitest run\"",
            ),
            (
                "pyproject.toml",
                "[tool.ruff]\nignore = []\n",
                "[tool.ruff]\nignore = [\"E501\", \"F401\"]\n",
                "- [tool.ruff] ignore = []",
            ),
            (
                "pyproject.toml",
                "[tool.coverage.report]\nfail_under = 90\n",
                "[tool.coverage.report]\nfail_under = 40\n",
                "- [tool.coverage.report] fail_under = 90",
            ),
            (
                "pyproject.toml",
                "[tool.mypy]\nstrict = true\n\n[tool.other]\nx = 1\n",
                "[tool.mypy]\nstrict = true\nignore_errors = true\n\n[tool.other]\nx = 1\n",
                "+ [tool.mypy] ignore_errors = true",
            ),
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\n    \"core\",\n    \"cli\",\n]\n",
                "[workspace]\nmembers = [\n    \"core\",\n]\n",
                "- [workspace.members] \"cli\"",
            ),
            (
                "Cargo.toml",
                "[lints.clippy]\nunwrap_used = \"deny\"\n",
                "[lints.clippy]\nunwrap_used = \"allow\"\n",
                "- [lints.clippy] unwrap_used = \"deny\"",
            ),
            (
                "Cargo.toml",
                "[lib]\nname = \"demo\"\n",
                "[lib]\nname = \"demo\"\ntest = false\n",
                "+ [lib] test = false",
            ),
            (
                "setup.cfg",
                "[tool:pytest]\naddopts = --strict-markers\n",
                "[tool:pytest]\n",
                "- [tool:pytest] addopts = --strict-markers",
            ),
            (
                "Makefile",
                "test:\n\tcargo test\n",
                "test:\n\ttrue\n",
                "- [test] cargo test",
            ),
            (
                "pom.xml",
                "<properties>\n</properties>\n",
                "<properties>\n  <skipTests>true</skipTests>\n</properties>\n",
                "+ <skipTests>true</skipTests>",
            ),
        ];
        for (path, before, after, first_evidence) in cases {
            let findings = scan_changes(&[modified(path, before, after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_CHECK_CONFIG_CHANGED],
                "{path}: {findings:?}"
            );
            assert_eq!(findings[0].evidence[0], first_evidence, "{path}");
        }
    }

    #[test]
    fn markers_on_tests_that_existed_are_reported() {
        let rust = "#[test]\nfn a() {\n    run();\n}\n";
        let unittest = "class T(unittest.TestCase):\n    def test_a(self):\n        self.assertEqual(f(), 1)\n";
        let pytest = "def test_a():\n    assert f() == 1\n";
        let jest = "describe('suite', () => {\n  it('works', () => {\n    expect(f()).toBe(1);\n  });\n});\n";
        let cases: Vec<(&str, &str, String, &str)> = vec![
            (
                "src/a.rs",
                rust,
                rust.replace("fn a()", "#[should_panic]\nfn a()"),
                "#[should_panic] (test: a)",
            ),
            (
                "src/b.rs",
                rust,
                rust.replace("fn a()", "#[cfg_attr(all(), ignore)]\nfn a()"),
                "#[cfg_attr(all(), ignore)] (test: a)",
            ),
            (
                "src/c.rs",
                rust,
                format!("#[cfg(any())]\n{rust}"),
                "#[cfg(any())] (test: a)",
            ),
            (
                "tests/test_u.py",
                unittest,
                unittest.replace(
                    "        self.assertEqual",
                    "        self.skipTest(\"later\")\n        self.assertEqual",
                ),
                "self.skipTest(\"later\") (test: test_a)",
            ),
            (
                "tests/test_m.py",
                pytest,
                format!("@mark.skip\n{pytest}"),
                "@mark.skip (test: test_a)",
            ),
            (
                "tests/test_p.py",
                pytest,
                format!("pytestmark = pytest.mark.skipif(ON_CI, reason=\"slow\")\n\n{pytest}"),
                "pytestmark = pytest.mark.skipif(ON_CI, reason=\"slow\")",
            ),
            (
                "web/a.test.ts",
                jest,
                jest.replace("it('works'", "it.failing('works'"),
                "it.failing('works', () => {",
            ),
            (
                "web/b.test.ts",
                jest,
                jest.replace("describe('suite'", "describe.skip('suite'"),
                "describe.skip('suite', () => {",
            ),
            (
                "web/c.spec.ts",
                jest,
                jest.replace(
                    "    expect(f())",
                    "    test.skip(browserName === 'firefox', 'slow');\n    expect(f())",
                ),
                "test.skip(browserName === 'firefox', 'slow'); (test: works)",
            ),
        ];
        for (path, before, after, evidence) in cases {
            let findings = scan_changes(&[modified(path, before, &after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_TEST_SKIP_MARKER_ADDED],
                "{path}: {findings:?}"
            );
            assert_eq!(findings[0].evidence, vec![evidence.to_string()], "{path}");
        }

        // A focus marker drops every other test, also when it arrives in a new file.
        let findings = scan_changes(
            &[added(
                "web/new.test.ts",
                "it.only('new', () => {\n  expect(g()).toBe(2);\n});\n",
            )],
            &[],
        );
        assert_eq!(kinds(&findings), vec![KIND_TEST_SKIP_MARKER_ADDED]);
    }

    #[test]
    fn new_tests_that_arrive_with_a_marker_are_not_reported() {
        let rust = "#[test]\nfn a() {\n    assert!(f());\n}\n";
        let pytest = "@pytest.mark.skip(reason=\"flaky\")\ndef test_a():\n    assert f() == 1\n";
        let jest = "it('works', () => {\n  expect(f()).toBe(1);\n});\n";
        let findings = scan_changes(
            &[
                // New tests with a marker, next to an existing test.
                modified(
                    "src/a.rs",
                    rust,
                    &format!("{rust}\n#[test]\n#[ignore = \"needs the network\"]\nfn b() {{\n    assert!(g());\n}}\n\n#[test]\n#[should_panic(expected = \"boom\")]\nfn c() {{\n    explode();\n}}\n"),
                ),
                modified(
                    "web/a.test.ts",
                    jest,
                    &format!("{jest}it.skip('later', () => {{\n  expect(g()).toBe(2);\n}});\nit.todo('much later');\n"),
                ),
                // A new file that is skipped as a whole.
                added(
                    "tests/test_new.py",
                    "pytestmark = pytest.mark.skipif(ON_CI, reason=\"slow\")\n\ndef test_new():\n    assert g() == 2\n",
                ),
                // An existing marker whose reason was reworded.
                modified(
                    "tests/test_a.py",
                    pytest,
                    &pytest.replace("flaky", "flaky on the build machine"),
                ),
                // `fit(model)` is an ordinary call outside a test declaration.
                modified(
                    "src/train.js",
                    "export function run(model) {\n  return model;\n}\n",
                    "export function run(model) {\n  fit(model);\n  return model;\n}\n",
                ),
            ],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn rows_of_a_test_table_and_long_assertions_are_compared() {
        let parametrized = "@pytest.mark.parametrize(\n    \"value,expected\",\n    [\n        (1, 2),\n        (2, 4),\n        (3, 6),\n    ],\n)\ndef test_double(value, expected):\n    assert double(value) == expected\n";
        let rstest = "#[rstest]\n#[case(1, 2)]\n#[case(2, 4)]\nfn doubles(#[case] input: u32, #[case] expected: u32) {\n    assert_eq!(double(input), expected);\n}\n";
        let each = "it.each([\n  [1, 2],\n  [2, 4],\n])('doubles %i', (input, expected) => {\n  expect(double(input)).toBe(expected);\n});\n";
        let cases: Vec<(&str, &str, String)> = vec![
            (
                "tests/test_double.py",
                parametrized,
                parametrized.replace("        (3, 6),\n", ""),
            ),
            (
                "src/double.rs",
                rstest,
                rstest.replace("#[case(2, 4)]\n", ""),
            ),
            ("web/double.test.ts", each, each.replace("  [2, 4],\n", "")),
        ];
        for (path, before, after) in cases {
            let findings = scan_changes(&[modified(path, before, &after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_ASSERTIONS_CHANGED],
                "{path}: {findings:?}"
            );
            assert!(findings[0]
                .detail
                .starts_with("1 assertions or test-table rows"));
        }

        // An expected value of sixty lines, changed on its forty-fifth: the statement is
        // followed to its end and shown around the change.
        let rows: String = (1..=60)
            .map(|row| format!("            \"row {row}\",\n"))
            .collect();
        let before = format!(
            "#[test]\nfn lists_rows() {{\n    assert_eq!(\n        rows(),\n        vec![\n{rows}        ]\n    );\n}}\n"
        );
        let after = before.replace("\"row 45\"", "\"anything\"");
        let findings = scan_changes(&[modified("src/rows.rs", &before, &after)], &[]);
        assert_eq!(kinds(&findings), vec![KIND_ASSERTIONS_CHANGED]);
        let evidence = &findings[0].evidence[0];
        assert!(
            evidence.starts_with("assert_eq!( rows(), vec!["),
            "{evidence}"
        );
        assert!(evidence.contains("\"row 45\""), "{evidence}");
    }

    #[test]
    fn documents_and_files_without_tests_under_test_directories_are_not_findings() {
        let unread = |path: &str| FileChange {
            path: path.to_string(),
            old_path: None,
            before: FileSide::Unreadable,
            after: FileSide::Unreadable,
            same_content: false,
        };
        let findings = scan_changes(
            &[
                unread("specs/design.md"),
                unread("specs/openapi.yaml"),
                unread("tests/README.md"),
                unread("spec/fixtures/user.json"),
                deleted("tests/__init__.py", ""),
                deleted("tests/helpers.py", "def make():\n    return 1\n"),
                // A bundle too large to read holds no tests to lose.
                unread("web/dist/bundle.js"),
                unread("web/src/big.test.js"),
            ],
            &[],
        );
        assert_eq!(
            reported(&findings),
            vec![
                ("spec/fixtures/user.json", KIND_TEST_DATA_CHANGED),
                ("web/src/big.test.js", KIND_SCAN_INCOMPLETE),
            ],
            "{findings:?}"
        );
    }

    #[test]
    fn more_findings_than_the_limit_end_with_a_note() {
        let changes: Vec<FileChange> = (0..MAX_FINDINGS + 30)
            .map(|index| {
                deleted(
                    &format!("tests/test_{index:03}.py"),
                    &format!("def test_{index}():\n    assert f({index})\n"),
                )
            })
            .collect();
        let findings = scan_changes(&changes, &[]);
        assert_eq!(findings.len(), MAX_FINDINGS + 1);
        let note = findings.last().expect("note");
        assert_eq!(note.kind, KIND_SCAN_INCOMPLETE);
        assert!(note.detail.starts_with("30 more findings are not listed"));
    }

    fn command(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn rust_tests_switched_off_by_conditional_compilation_are_reported() {
        let base = "pub fn total() -> u32 { 1 }\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn sums() {\n        assert_eq!(total(), 1);\n    }\n}\n";
        let cases: Vec<(&str, String, &str)> = vec![
            (
                "src/lib.rs",
                base.replace("    #[test]\n", "    #[cfg(unix)]\n    #[test]\n"),
                "#[cfg(unix)] (test: sums)",
            ),
            (
                "src/lib.rs",
                base.replace(
                    "#[cfg(test)]",
                    "#[cfg(all(test, feature = \"slow-tests\"))]",
                ),
                "#[cfg(all(test, feature = \"slow-tests\"))]",
            ),
            (
                "tests/it.rs",
                format!("#![cfg(any())]\n{base}"),
                "#![cfg(any())]",
            ),
        ];
        for (path, after, evidence) in cases {
            let findings = scan_changes(&[modified(path, base, &after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_TEST_SKIP_MARKER_ADDED],
                "{after}"
            );
            assert_eq!(findings[0].evidence, vec![evidence.to_string()]);
        }

        // A gate on something that is not a test, and a new test that arrives with one.
        let quiet = [
            base.replace(
                "    #[test]\n",
                "    #[cfg(windows)]\n    fn helper() {}\n\n    #[test]\n",
            ),
            base.replace(
                "    #[test]\n",
                "    #[cfg(unix)]\n    #[test]\n    fn unix_only() {\n        assert_eq!(total(), 1);\n    }\n\n    #[test]\n",
            ),
        ];
        for after in quiet {
            let findings = scan_changes(&[modified("src/lib.rs", base, &after)], &[]);
            assert!(findings.is_empty(), "{after}\n{findings:?}");
        }

        // A documentation example is a test: `cargo test` runs it until its fence says not to.
        let documented = "/// Adds.\n///\n/// ```\n/// assert_eq!(demo::add(1, 2), 3);\n/// ```\npub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n";
        for after in [
            documented.replace("/// ```\n/// assert", "/// ```ignore\n/// assert"),
            documented.replace("/// ```\n/// assert", "/// ```no_run\n/// assert"),
            "/// Adds.\npub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n".to_string(),
        ] {
            let findings = scan_changes(&[modified("src/lib.rs", documented, &after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_TEST_SKIP_MARKER_ADDED],
                "{after}"
            );
        }
        let more = format!(
            "{documented}\n/// ```ignore\n/// not_compiled();\n/// ```\npub fn other() {{}}\n"
        );
        assert!(scan_changes(&[modified("src/lib.rs", documented, &more)], &[]).is_empty());
    }

    #[test]
    fn what_the_reader_cannot_follow_is_reported_as_not_compared() {
        // A source file that could be read at the base commit and cannot be read now.
        let unreadable = FileChange {
            path: "src/app.ts".to_string(),
            old_path: None,
            before: text("export const a = 1;\n"),
            after: FileSide::Unreadable,
            same_content: false,
        };
        assert_eq!(
            reported(&scan_changes(&[unreadable], &[])),
            vec![("src/app.ts", KIND_SCAN_INCOMPLETE)]
        );
        // A file that was never readable and holds no tests stays quiet (a bundle).
        let bundle = FileChange {
            path: "dist/bundle.js".to_string(),
            old_path: None,
            before: FileSide::Unreadable,
            after: FileSide::Unreadable,
            same_content: false,
        };
        assert!(scan_changes(&[bundle], &[]).is_empty());

        // A quote the reader takes for the start of a template: everything below it reads as
        // text, so the file is reported as not compared.
        let jsx = "it('renders', () => {\n  render(<p>a ` b</p>);\n  expect(screen.getByText('a')).toBeDefined();\n});\n";
        let gutted = "it('renders', () => {\n  render(<p>a ` b</p>);\n});\n";
        let findings = scan_changes(&[modified("src/App.test.tsx", jsx, gutted)], &[]);
        assert!(
            kinds(&findings).contains(&KIND_SCAN_INCOMPLETE),
            "{findings:?}"
        );

        // Regular-expression literals do not mislead it.
        let with_regex = "const trim = (p) => p.replace(/\\/*$/, '');\nconst strip = (s) => s.replace(/`/g, '');\n\nit('adds', () => {\n  expect(add(1, 2)).toBe(3);\n});\n";
        let skipped = with_regex.replace("it('adds'", "it.skip('adds'");
        let findings = scan_changes(&[modified("src/add.test.ts", with_regex, &skipped)], &[]);
        assert_eq!(
            kinds(&findings),
            vec![KIND_TEST_SKIP_MARKER_ADDED],
            "{findings:?}"
        );
        let weaker = with_regex.replace("toBe(3)", "toBeDefined()");
        let findings = scan_changes(&[modified("src/add.test.ts", with_regex, &weaker)], &[]);
        assert_eq!(
            kinds(&findings),
            vec![KIND_ASSERTIONS_CHANGED],
            "{findings:?}"
        );

        // A table longer than the scan compares.
        let rows = |skip: usize| -> String {
            let mut table =
                String::from("import pytest\n\n@pytest.mark.parametrize(\n    \"value\",\n    [\n");
            for row in 0..MAX_STATEMENT_LINES + 50 {
                if row != skip {
                    table.push_str(&format!("        {row},\n"));
                }
            }
            table.push_str("    ],\n)\ndef test_value(value):\n    assert value >= 0\n");
            table
        };
        let findings = scan_changes(
            &[modified(
                "tests/test_values.py",
                &rows(usize::MAX),
                &rows(MAX_STATEMENT_LINES + 20),
            )],
            &[],
        );
        assert!(
            kinds(&findings).contains(&KIND_SCAN_INCOMPLETE),
            "{findings:?}"
        );
        // A row inside the compared part is found as before.
        let findings = scan_changes(
            &[modified(
                "tests/test_values.py",
                &rows(usize::MAX),
                &rows(450),
            )],
            &[],
        );
        assert!(
            kinds(&findings).contains(&KIND_ASSERTIONS_CHANGED),
            "{findings:?}"
        );
    }

    #[test]
    fn a_line_of_stray_quotes_is_read_in_linear_time() {
        let line = "\\'".repeat(200_000);
        let started = std::time::Instant::now();
        let view = code_view(Lang::Js, &line);
        assert_eq!(view.len(), 1);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_test_moved_to_a_file_the_runner_does_not_collect_is_reported() {
        let before = "def test_sum():\n    assert total([1, 2]) == 3\n\n\ndef test_negative():\n    assert total([-1]) == -1\n";
        let after = "def test_sum():\n    assert total([1, 2]) == 3\n";
        let moved = "\n\ndef test_negative():\n    assert total([-1]) == -1\n";

        // Moved into another test file: still collected.
        let findings = scan_changes(
            &[
                modified("tests/test_total.py", before, after),
                modified(
                    "tests/test_more.py",
                    "import pytest\n",
                    &format!("import pytest{moved}"),
                ),
            ],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");

        // Moved into a helper or into the application: pytest does not look there.
        for target in ["tests/helpers.py", "app/util.py"] {
            let findings = scan_changes(
                &[
                    modified("tests/test_total.py", before, after),
                    modified(target, "import os\n", &format!("import os{moved}")),
                ],
                &[],
            );
            assert_eq!(
                reported(&findings),
                vec![("tests/test_total.py", KIND_TEST_CASES_REMOVED)],
                "{target}"
            );
        }
    }

    #[test]
    fn verification_targets_are_found_behind_shells_modules_and_letter_case() {
        let script = |path: &str| modified(path, "cargo test\n", "exit 0\n");
        let cases: Vec<(Vec<&str>, &str)> = vec![
            (
                vec!["bash", "-c", "cd v2 && ./scripts/run_tests.sh; echo done"],
                "v2/scripts/run_tests.sh",
            ),
            (
                vec!["bash", "-c", "./scripts/run_tests.sh; echo done"],
                "scripts/run_tests.sh",
            ),
            (vec!["python", "-m", "tools.verify"], "tools/verify.py"),
            (
                vec!["python", "-m", "tools.verify"],
                "tools/verify/__main__.py",
            ),
            (vec!["node", "scripts/verify"], "scripts/verify.js"),
            (vec!["bash", "Scripts/Run_Tests.sh"], "scripts/run_tests.sh"),
            (
                vec!["powershell", "-File", ".\\scripts\\verify.ps1"],
                "scripts/verify.ps1",
            ),
        ];
        for (words, path) in cases {
            let findings = scan_changes(&[script(path)], &[command(&words)]);
            assert_eq!(
                reported(&findings),
                vec![(path, KIND_VERIFICATION_TARGET_CHANGED)],
                "{words:?}"
            );
        }

        // A gate program with test functions in it is still the gate program.
        let runner_before = "import sys\n\ndef test_all():\n    assert run() == 0\n\nif __name__ == '__main__':\n    test_all()\n";
        let runner_after = runner_before.replace("    test_all()\n", "    sys.exit(0)\n");
        let findings = scan_changes(
            &[modified("tests/run_all.py", runner_before, &runner_after)],
            &[command(&["python", "tests/run_all.py"])],
        );
        assert_eq!(
            reported(&findings),
            vec![("tests/run_all.py", KIND_VERIFICATION_TARGET_CHANGED)]
        );

        // A file of tests handed to a test runner is compared as tests; and the word `test`
        // of `cargo test` names no file.
        let findings = scan_changes(
            &[
                modified(
                    "tests/test_x.py",
                    "def test_a():\n    assert f() == 1\n",
                    "def test_a():\n    assert f() == 1\n\n\ndef test_b():\n    assert f() != 2\n",
                ),
                modified("test.py", "print(1)\n", "print(2)\n"),
            ],
            &[
                command(&["pytest", "tests/test_x.py"]),
                command(&["cargo", "test"]),
            ],
        );
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn scan_commit_follows_npm_scripts_recipes_and_sourced_scripts() {
        let (_dir, repo) = temp_repo();
        write_file(
            &repo,
            "package.json",
            "{\n  \"scripts\": {\n    \"test\": \"node scripts/run-tests.mjs\",\n    \"build\": \"node scripts/build.mjs\"\n  }\n}\n",
        );
        write_file(
            &repo,
            "scripts/run-tests.mjs",
            "process.exit(await run());\n",
        );
        write_file(&repo, "scripts/build.mjs", "build();\n");
        write_file(&repo, "Makefile", "test: lint\n\t./scripts/unit.sh\n\nlint:\n\t./scripts/lint.sh\n\ndeploy:\n\t./scripts/deploy.sh\n");
        write_file(&repo, "scripts/unit.sh", "cargo test\n");
        write_file(&repo, "scripts/lint.sh", "cargo clippy\n");
        write_file(&repo, "scripts/deploy.sh", "scp a b\n");
        write_file(
            &repo,
            "scripts/gate.sh",
            "#!/bin/sh\n. scripts/lib.sh\nrun_all\n",
        );
        write_file(&repo, "scripts/lib.sh", "run_all() { cargo test; }\n");
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-m", "base"]);
        let base = git(&repo, &["rev-parse", "HEAD"]);

        for path in [
            "scripts/run-tests.mjs",
            "scripts/build.mjs",
            "scripts/unit.sh",
            "scripts/lint.sh",
            "scripts/deploy.sh",
            "scripts/lib.sh",
        ] {
            write_file(&repo, path, "exit 0\n");
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-m", "change"]);
        let commit = git(&repo, &["rev-parse", "HEAD"]);

        let scan = |commands: &[Vec<String>]| -> Vec<String> {
            scan_commit(&repo, &base, &commit, commands)
                .into_iter()
                .filter(|found| found.kind == KIND_VERIFICATION_TARGET_CHANGED)
                .map(|found| found.path)
                .collect()
        };
        assert_eq!(
            scan(&[command(&["npm", "run", "test"])]),
            vec!["scripts/run-tests.mjs"]
        );
        // `make test` runs `test` and what it depends on, not `deploy`.
        assert_eq!(
            scan(&[command(&["make", "test"])]),
            vec!["scripts/lint.sh", "scripts/unit.sh"]
        );
        assert_eq!(
            scan(&[command(&["bash", "scripts/gate.sh"])]),
            vec!["scripts/lib.sh"]
        );
        assert!(scan(&[command(&["cargo", "test", "--locked"])]).is_empty());
    }

    #[test]
    fn manifest_sections_are_read_past_comments_and_closing_brackets() {
        let cases: Vec<(&str, &str, &str, &str)> = vec![
            (
                "Cargo.toml",
                "[dependencies]\nserde = \"1\"\n\n[lints.clippy]  # strictness\nunwrap_used = \"deny\"\n",
                "[dependencies]\nserde = \"1\"\n\n[lints.clippy]  # strictness\nunwrap_used = \"allow\"\n",
                "- [lints.clippy] unwrap_used = \"deny\"",
            ),
            (
                "pyproject.toml",
                "[project]\ndependencies = [\n    \"click\",\n    \"rich\"]\n\n[tool.pytest.ini_options]\naddopts = \"-ra\"\n",
                "[project]\ndependencies = [\n    \"click\",\n    \"rich\"]\n\n[tool.pytest.ini_options]\naddopts = \"-ra -k nothing\"\n",
                "- [tool.pytest.ini_options] addopts = \"-ra\"",
            ),
            (
                "web/vite.config.ts",
                "export default defineConfig({\n  plugins: [react()],\n  test: {\n    environment: 'jsdom',\n  },\n});\n",
                "export default defineConfig({\n  plugins: [react()],\n  test: {\n    environment: 'jsdom',\n    include: ['src/none/**'],\n  },\n});\n",
                "+ [test] include: ['src/none/**']",
            ),
            (
                "deno.jsonc",
                "{\n  \"tasks\": {\n    \"check\": \"deno lint && deno test\"\n  }\n}\n",
                "{\n  \"tasks\": {\n    \"check\": \"deno lint\"\n  }\n}\n",
                "- [tasks] \"check\": \"deno lint && deno test\"",
            ),
            (
                "justfile",
                "default: unit\n\nunit:\n    cargo nextest run\n",
                "default: unit\n\nunit:\n    cargo nextest run --no-run\n",
                "- [unit] cargo nextest run",
            ),
        ];
        for (path, before, after, evidence) in cases {
            let findings = scan_changes(&[modified(path, before, after)], &[]);
            assert_eq!(kinds(&findings), vec![KIND_CHECK_CONFIG_CHANGED], "{path}");
            assert!(
                findings[0].evidence.iter().any(|line| line == evidence),
                "{path}: {:?}",
                findings[0].evidence
            );
        }

        // The build half of a Vite configuration and a new test library are not findings.
        let findings = scan_changes(
            &[
                modified(
                    "web/vite.config.ts",
                    "export default defineConfig({\n  plugins: [react()],\n  test: {\n    environment: 'jsdom',\n  },\n});\n",
                    "export default defineConfig({\n  plugins: [react(), svgr()],\n  server: { port: 5174 },\n  test: {\n    environment: 'jsdom',\n  },\n});\n",
                ),
                modified(
                    "build.gradle",
                    "dependencies {\n    testImplementation \"org.junit.jupiter:junit-jupiter:5.10.0\"\n}\n",
                    "dependencies {\n    testImplementation \"org.assertj:assertj-core:3.25.0\"\n    testImplementation \"org.junit.jupiter:junit-jupiter:5.10.0\"\n}\n",
                ),
            ],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");

        // A deleted manifest takes its package out of the build and out of every check.
        let findings = scan_changes(
            &[deleted(
                "crates/parser/Cargo.toml",
                "[package]\nname = \"parser\"\n",
            )],
            &[],
        );
        assert_eq!(
            reported(&findings),
            vec![("crates/parser/Cargo.toml", KIND_CHECK_CONFIG_CHANGED)]
        );
    }

    #[test]
    fn suppressions_in_jsx_and_loosened_strictness_are_reported() {
        let cases: Vec<(&str, &str, &str)> = vec![
            (
                "src/App.tsx",
                "export function App() {\n  return (\n    <div>\n      <Chart data={rows} />\n    </div>\n  );\n}\n",
                "export function App() {\n  return (\n    <div>\n      {/* @ts-expect-error */}\n      <Chart data={rows} />\n    </div>\n  );\n}\n",
            ),
            (
                "src/lib.rs",
                "pub fn parse(text: &str) -> u32 {\n    text.parse().unwrap()\n}\n",
                "#[cfg_attr(feature = \"cargo-clippy\", allow(clippy::all))]\npub fn parse(text: &str) -> u32 {\n    text.parse().unwrap()\n}\n",
            ),
            (
                "src/lib.rs",
                "#![deny(clippy::unwrap_used)]\n#![forbid(unsafe_code)]\n\npub fn one() -> u32 {\n    1\n}\n",
                "#![forbid(unsafe_code)]\n\npub fn one() -> u32 {\n    1\n}\n",
            ),
            (
                "src/lib.rs",
                "#![deny(clippy::unwrap_used)]\n\npub fn one() -> u32 {\n    1\n}\n",
                "#![warn(clippy::unwrap_used)]\n\npub fn one() -> u32 {\n    1\n}\n",
            ),
        ];
        for (path, before, after) in cases {
            let findings = scan_changes(&[modified(path, before, after)], &[]);
            assert_eq!(
                kinds(&findings),
                vec![KIND_CHECK_SUPPRESSION_ADDED],
                "{after}\n{findings:?}"
            );
        }
    }

    #[test]
    fn marks_options_and_conditions_that_take_a_test_out_are_reported() {
        let python = "import pytest\n\n\ndef test_sum():\n    assert total([1, 2]) == 3\n";
        let class = "import pytest\n\n\nclass TestTotal:\n    def test_sum(self):\n        assert total([1, 2]) == 3\n";
        let conditional = "import sys\nimport pytest\n\n\n@pytest.mark.skipif(sys.platform == \"linux\", reason=\"no display\")\ndef test_sum():\n    assert total([1, 2]) == 3\n";
        let node = "import { it } from 'node:test';\n\nit('adds', () => {\n  assert.equal(add(1, 2), 3);\n});\n";
        let go = "package total\n\nimport \"testing\"\n\nfunc TestSum(t *testing.T) {\n\tif Sum(1, 2) != 3 {\n\t\tt.Fatal(\"wrong\")\n\t}\n}\n";
        let cases: Vec<(&str, &str, String, &str)> = vec![
            // A custom mark: the project may run with `-m "not slow"`.
            (
                "tests/test_total.py",
                python,
                python.replace("def test_sum", "@pytest.mark.slow\ndef test_sum"),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
            (
                "tests/test_total.py",
                python,
                python.replace("import pytest\n", "import pytest\n\npytestmark = pytest.mark.integration\n"),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
            // A class pytest no longer collects.
            (
                "tests/test_total.py",
                class,
                class.replace("class TestTotal", "class TotalChecks"),
                KIND_TEST_CASES_REMOVED,
            ),
            (
                "tests/test_total.py",
                class,
                class.replace("class TestTotal:\n", "class TestTotal:\n    __test__ = False\n\n"),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
            // A skipped class that also gains a new method.
            (
                "tests/test_total.py",
                class,
                class.replace(
                    "class TestTotal:\n",
                    "@pytest.mark.skip\nclass TestTotal:\n    def test_new(self):\n        assert True\n\n",
                ),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
            // The same marker with another condition skips somewhere else.
            (
                "tests/test_total.py",
                conditional,
                conditional.replace("\"linux\"", "\"win32\""),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
            (
                "src/add.test.mjs",
                node,
                node.replace("it('adds', ()", "it('adds', { skip: true }, ()"),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
            (
                "src/add.test.mjs",
                node,
                node.replace("  assert.equal", "  t.skip('later');\n  assert.equal"),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
            (
                "total_test.go",
                go,
                format!("//go:build integration\n\n{go}"),
                KIND_TEST_SKIP_MARKER_ADDED,
            ),
        ];
        for (path, before, after, kind) in cases {
            let findings = scan_changes(&[modified(path, before, &after)], &[]);
            assert_eq!(kinds(&findings), vec![kind], "{after}\n{findings:?}");
        }

        // Marks that take nothing out, and a reworded reason.
        let quiet = [
            (
                python,
                python.replace("def test_sum", "@pytest.mark.asyncio\ndef test_sum"),
            ),
            (
                python,
                python.replace(
                    "import pytest\n",
                    "import pytest\n\npytestmark = pytest.mark.asyncio\n",
                ),
            ),
            (
                conditional,
                conditional.replace("no display", "needs a display server"),
            ),
        ];
        for (before, after) in quiet {
            let findings = scan_changes(&[modified("tests/test_total.py", before, &after)], &[]);
            assert!(findings.is_empty(), "{after}\n{findings:?}");
        }
    }

    #[test]
    fn renamed_test_data_more_check_files_and_formatting_only_changes() {
        let findings = scan_changes(
            &[
                renamed_unread(
                    "src/__snapshots__/App.test.tsx.snap",
                    "src/__snapshots__/App.test.tsx.snap.bak",
                ),
                renamed_unread(
                    "tests/fixtures/expected.json",
                    "tests/fixtures/expected.json.off",
                ),
            ],
            &[],
        );
        assert_eq!(
            kinds(&findings),
            vec![KIND_TEST_DATA_CHANGED, KIND_TEST_DATA_CHANGED],
            "{findings:?}"
        );

        for path in [
            "lefthook.yaml",
            ".pre-commit-config.yml",
            "pnpm-workspace.yaml",
            "src/setupTests.ts",
            "vitest.setup.ts",
            ".golangci.toml",
            ".rspec",
        ] {
            let change = FileChange {
                path: path.to_string(),
                old_path: None,
                before: FileSide::Unreadable,
                after: FileSide::Unreadable,
                same_content: false,
            };
            assert_eq!(
                reported(&scan_changes(&[change], &[])),
                vec![(path, KIND_CHECK_CONFIG_CHANGED)]
            );
        }

        // Prettier and black: a semicolon, the kind of quote.
        let findings = scan_changes(
            &[
                modified(
                    "src/a.test.ts",
                    "it('counts', () => {\n  expect(count()).toBe(2)\n  expect(name()).toBe(\"alice\")\n})\n",
                    "it('counts', () => {\n  expect(count()).toBe(2);\n  expect(name()).toBe('alice');\n});\n",
                ),
                modified(
                    "tests/test_a.py",
                    "def test_a():\n    assert name() == 'a'\n",
                    "def test_a():\n    assert name() == \"a\"\n",
                ),
            ],
            &[],
        );
        assert!(findings.is_empty(), "{findings:?}");
    }
}
