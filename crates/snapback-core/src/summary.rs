//! Offline, deterministic plain-language summary generator (no LLM).
//!
//! Maps changed file paths to layperson-friendly categories and composes a
//! single Indonesian sentence describing the burst.

use snapback_protocol::{FileChange, FileChangeKind};
use std::collections::BTreeMap;

/// Coarse category of a changed file, understood by non-developers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Ui,
    Styling,
    Backend,
    FrontendLogic,
    Database,
    Tests,
    Dependencies,
    Config,
    Docs,
    Assets,
    Other,
}

impl Category {
    pub fn phrase(self) -> &'static str {
        match self {
            Category::Ui => "tampilan UI",
            Category::Styling => "gaya tampilan",
            Category::Backend => "kode backend",
            Category::FrontendLogic => "logika aplikasi",
            Category::Database => "struktur database",
            Category::Tests => "pengujian",
            Category::Dependencies => "daftar library",
            Category::Config => "konfigurasi",
            Category::Docs => "dokumentasi",
            Category::Assets => "aset gambar/media",
            Category::Other => "file proyek",
        }
    }
}

const UI_EXTS: &[&str] = &["tsx", "jsx", "vue", "svelte", "astro", "html", "htm"];
const STYLE_EXTS: &[&str] = &["css", "scss", "sass", "less", "styl", "pcss"];
const BACKEND_EXTS: &[&str] = &[
    "rs", "go", "py", "java", "kt", "kts", "rb", "php", "cs", "cpp", "cc", "c", "h", "hpp", "swift",
    "scala", "ex", "exs", "erl",
];
const LOGIC_EXTS: &[&str] = &["ts", "js", "mjs", "cjs", "mts", "cts", "dart", "lua"];
const CONFIG_EXTS: &[&str] = &["json", "jsonc", "yaml", "yml", "toml", "ini", "cfg", "conf", "xml"];
const DOC_EXTS: &[&str] = &["md", "mdx", "rst", "txt", "adoc"];
const ASSET_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "svg", "webp", "ico", "bmp", "avif", "woff", "woff2", "ttf", "otf",
    "mp4", "webm", "mp3", "wav", "ogg",
];
const DEP_FILES: &[&str] = &[
    "package.json",
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lockb",
    "cargo.toml",
    "cargo.lock",
    "pyproject.toml",
    "poetry.lock",
    "go.mod",
    "go.sum",
    "composer.json",
    "gemfile",
    "gemfile.lock",
    "deno.json",
    "deno.lock",
];
const BACKEND_SEGMENTS: &[&str] = &[
    "api", "routes", "route", "controllers", "controller", "handlers", "handler", "server",
    "services", "service", "middleware", "models", "repositories", "backend",
];
const UI_SEGMENTS: &[&str] = &[
    "components", "component", "views", "view", "pages", "page", "screens", "screen", "layouts",
    "layout", "templates", "ui",
];

fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("")
}

/// Classify a project-relative path into a plain-language category.
pub fn categorize(rel_path: &str) -> Category {
    let path = normalize(rel_path);
    let filename = path.rsplit('/').next().unwrap_or(&path);
    let ext = extension(filename);
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    // Tests first so `components/Button.test.tsx` is classified as a test.
    let is_test_name = filename.contains(".test.")
        || filename.contains(".spec.")
        || filename.starts_with("test_")
        || filename.ends_with("_test.go")
        || filename.ends_with("_test.py")
        || filename.ends_with("_test.rs");
    let is_test_dir = segments
        .iter()
        .any(|s| matches!(*s, "tests" | "test" | "__tests__" | "spec" | "specs"));
    if is_test_name || is_test_dir {
        return Category::Tests;
    }

    if DEP_FILES.contains(&filename)
        || (filename.starts_with("requirements") && ext == "txt")
        || filename == "mix.exs"
    {
        return Category::Dependencies;
    }

    if STYLE_EXTS.contains(&ext)
        || filename.starts_with("tailwind")
        || filename.starts_with("postcss.config")
    {
        return Category::Styling;
    }

    if DOC_EXTS.contains(&ext)
        || segments.iter().any(|s| matches!(*s, "docs" | "doc"))
        || filename.starts_with("readme")
        || filename.starts_with("license")
        || filename.starts_with("changelog")
    {
        return Category::Docs;
    }

    if ext == "sql"
        || segments
            .iter()
            .any(|s| matches!(*s, "migrations" | "migration" | "prisma" | "schema"))
        || filename == "schema.prisma"
        || filename.starts_with("drizzle.config")
    {
        return Category::Database;
    }

    if ASSET_EXTS.contains(&ext) {
        return Category::Assets;
    }

    // Executable-ish files and plain shell scripts are program logic, not assets.
    if ext == "sh" || ext == "bat" || ext == "cmd" || ext == "ps1" {
        return Category::Backend;
    }

    if UI_EXTS.contains(&ext) {
        return Category::Ui;
    }

    if BACKEND_EXTS.contains(&ext) {
        return Category::Backend;
    }

    if UI_SEGMENTS.iter().any(|seg| segments.contains(seg)) && LOGIC_EXTS.contains(&ext) {
        return Category::Ui;
    }

    if LOGIC_EXTS.contains(&ext) {
        return Category::FrontendLogic;
    }

    if CONFIG_EXTS.contains(&ext)
        || filename.starts_with("dockerfile")
        || filename.starts_with("makefile")
        || filename.starts_with(".env")
        || filename == ".gitignore"
        || filename.ends_with(".config")
    {
        return Category::Config;
    }

    // Extension-less files like `Dockerfile` / `Makefile` / `LICENSE` were handled
    // above; everything else is generic project content.
    if filename.starts_with("docker-compose") || filename.starts_with("vite.config") {
        return Category::Config;
    }

    if BACKEND_SEGMENTS.iter().any(|seg| segments.contains(seg)) {
        return Category::Backend;
    }

    Category::Other
}

const CATEGORY_ORDER: &[Category] = &[
    Category::Ui,
    Category::Styling,
    Category::Backend,
    Category::FrontendLogic,
    Category::Database,
    Category::Tests,
    Category::Dependencies,
    Category::Config,
    Category::Docs,
    Category::Assets,
    Category::Other,
];

fn clause(kind: FileChangeKind, category: Category, count: usize) -> String {
    if category == Category::Dependencies {
        return match kind {
            FileChangeKind::Added => "menambah entri di daftar library".to_string(),
            FileChangeKind::Modified => "memperbarui daftar library".to_string(),
            FileChangeKind::Deleted => "menghapus entri dari daftar library".to_string(),
        };
    }
    let verb = match kind {
        FileChangeKind::Added => "menambah",
        FileChangeKind::Modified => "mengubah",
        FileChangeKind::Deleted => "menghapus",
    };
    format!("{verb} {count} file {}", category.phrase())
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn join_clauses(clauses: &[String]) -> String {
    match clauses.len() {
        0 => String::new(),
        1 => clauses[0].clone(),
        2 => format!("{} dan {}", clauses[0], clauses[1]),
        n => format!("{}, dan {}", clauses[..n - 1].join(", "), clauses[n - 1]),
    }
}

/// Generate a deterministic human sentence for a list of changed files.
pub fn generate_summary(changes: &[FileChange]) -> String {
    if changes.is_empty() {
        return "Tidak ada perubahan file yang terdeteksi.".to_string();
    }

    // (category order, kind order) -> count, so the sentence groups by
    // user-facing area first (UI, logic, ..., dependencies last).
    let mut counts: BTreeMap<(u8, u8), usize> = BTreeMap::new();
    for change in changes {
        let category = categorize(&change.rel_path);
        let kind_rank = match change.kind {
            FileChangeKind::Modified => 0,
            FileChangeKind::Added => 1,
            FileChangeKind::Deleted => 2,
        };
        let cat_rank = CATEGORY_ORDER
            .iter()
            .position(|c| *c == category)
            .unwrap_or(CATEGORY_ORDER.len()) as u8;
        *counts.entry((cat_rank, kind_rank)).or_insert(0) += 1;
    }

    let mut clauses: Vec<String> = Vec::new();
    for ((cat_rank, kind_rank), count) in counts {
        let kind = match kind_rank {
            0 => FileChangeKind::Modified,
            1 => FileChangeKind::Added,
            _ => FileChangeKind::Deleted,
        };
        let category = CATEGORY_ORDER[cat_rank as usize];
        clauses.push(clause(kind, category, count));
    }

    let (shown, extra) = if clauses.len() > 5 {
        (clauses[..5].to_vec(), clauses.len() - 5)
    } else {
        (clauses, 0)
    };
    let mut sentence = join_clauses(&shown);
    if extra > 0 {
        sentence.push_str(&format!(", serta {extra} jenis perubahan lainnya"));
    }
    format!("{}.", capitalize_first(&sentence))
}

/// Format a unix-ms timestamp as local `HH:MM`.
pub fn format_time_hms(ts_ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ts_ms)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_else(|| "--:--".to_string())
}

/// Human summary for a completed restore.
pub fn restore_summary(
    target_time: &str,
    restored_count: usize,
    deleted_count: usize,
    skipped_count: usize,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if restored_count > 0 {
        parts.push(format!(
            "mengembalikan {restored_count} file ke kondisi pukul {target_time}"
        ));
    }
    if deleted_count > 0 {
        parts.push(format!(
            "menghapus {deleted_count} file yang dibuat setelah titik tersebut"
        ));
    }
    let mut sentence = if parts.is_empty() {
        "Tidak ada file yang perlu diubah".to_string()
    } else {
        capitalize_first(&join_clauses(&parts))
    };
    if skipped_count > 0 {
        sentence.push_str(&format!(" ({skipped_count} file dilewati)"));
    }
    format!("{sentence}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: FileChangeKind) -> FileChange {
        FileChange {
            rel_path: path.to_string(),
            kind,
            old_size: None,
            new_size: None,
        }
    }

    #[test]
    fn categorizes_common_paths() {
        assert_eq!(categorize("src/components/Button.tsx"), Category::Ui);
        assert_eq!(categorize("src/App.vue"), Category::Ui);
        assert_eq!(categorize("styles/main.css"), Category::Styling);
        assert_eq!(categorize("package.json"), Category::Dependencies);
        assert_eq!(categorize("api/routes/users.rs"), Category::Backend);
        assert_eq!(categorize("src/utils/math.test.ts"), Category::Tests);
        assert_eq!(categorize("README.md"), Category::Docs);
        assert_eq!(categorize("migrations/001_init.sql"), Category::Database);
        assert_eq!(categorize("public/logo.png"), Category::Assets);
        assert_eq!(categorize("src/lib/format.ts"), Category::FrontendLogic);
        assert_eq!(categorize("vite.config.ts"), Category::FrontendLogic);
    }

    #[test]
    fn composes_sentence_per_spec_example() {
        let changes = vec![
            change("src/components/Header.tsx", FileChangeKind::Modified),
            change("src/pages/Home.tsx", FileChangeKind::Modified),
            change("src/lib/helper.ts", FileChangeKind::Added),
            change("package.json", FileChangeKind::Modified),
        ];
        assert_eq!(
            generate_summary(&changes),
            "Mengubah 2 file tampilan UI, menambah 1 file logika aplikasi, dan memperbarui daftar library."
        );
    }

    #[test]
    fn empty_changes_is_graceful() {
        assert_eq!(
            generate_summary(&[]),
            "Tidak ada perubahan file yang terdeteksi."
        );
    }
}
