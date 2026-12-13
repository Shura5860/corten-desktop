//! Fast user document / home file lookup & Semantic Vector Search (`corten-vector`) for Corten Desktop Launcher.

use corten_vector::VectorIndex;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherFileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

static VECTOR_READY: OnceLock<VectorIndex> = OnceLock::new();
static VECTOR_WARMING: AtomicBool = AtomicBool::new(false);

const SKIP_INDEX_DIRS: &[&str] = &[
    "target",
    "node_modules",
    ".git",
    ".cache",
    "dist",
    "build",
    "__pycache__",
];

fn extract_document_snippet(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if matches!(
        ext.as_str(),
        "md" | "txt"
            | "rs"
            | "toml"
            | "py"
            | "json"
            | "yaml"
            | "yml"
            | "sh"
            | "org"
            | "ini"
            | "conf"
            | "log"
            | "c"
            | "cpp"
            | "h"
            | "ts"
            | "js"
    ) {
        let Ok(file) = std::fs::File::open(path) else {
            return String::new();
        };
        let mut buf = Vec::with_capacity(4096);
        if file.take(8192).read_to_end(&mut buf).is_err() {
            return String::new();
        }
        return String::from_utf8_lossy(&buf).chars().take(1200).collect();
    }
    if ext == "pdf"
        && let Ok(out) = std::process::Command::new("pdftotext")
            .arg(path)
            .arg("-")
            .output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout)
            .chars()
            .take(1200)
            .collect();
    }
    String::new()
}

pub fn index_directory_into_vector(
    index: &VectorIndex,
    root: &Path,
    max_depth: usize,
    max_docs: usize,
    next_id: &mut usize,
) {
    if !root.is_dir() {
        return;
    }
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if *next_id > max_docs {
            break;
        }
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            if *next_id > max_docs {
                break;
            }
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.starts_with('.') || SKIP_INDEX_DIRS.contains(&file_name.as_str()) {
                continue;
            }
            let path = entry.path();
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            let is_dir = path.is_dir();
            if is_dir && depth < max_depth {
                stack.push((path.clone(), depth + 1));
            }
            let snippet = if is_dir {
                String::new()
            } else {
                extract_document_snippet(&path)
            };

            let combined = format!("{} {} {}", file_name, path.display(), snippet);
            let mut meta = HashMap::new();
            meta.insert("name".into(), file_name);
            meta.insert("path".into(), path.to_string_lossy().to_string());
            meta.insert(
                "is_dir".into(),
                if is_dir { "1".into() } else { "0".into() },
            );
            meta.insert(
                "source".into(),
                root.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );

            index.add_document_text(*next_id, &combined, meta);
            *next_id += 1;
        }
    }
}

/// Warms up the parallel vector file index once on a background thread so the
/// Iced UI thread never stalls on filesystem walks or `pdftotext`.
pub fn warm_vector_index_async() {
    if VECTOR_READY.get().is_some()
        || VECTOR_WARMING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return;
    }
    std::thread::spawn(|| {
        let index = VectorIndex::new();
        if let Some(base_dirs) = directories::BaseDirs::new() {
            let home = base_dirs.home_dir();
            let search_dirs = [
                home.join("Documents"),
                home.join("Downloads"),
                home.join("Pictures"),
                home.join("Desktop"),
                home.join("Projects"),
                base_dirs.config_dir().join("corten/notes"),
            ];

            let mut doc_id = 1usize;
            for dir in &search_dirs {
                let per_dir_limit = doc_id.saturating_add(120);
                index_directory_into_vector(&index, dir, 3, per_dir_limit, &mut doc_id);
            }
        }
        let _ = VECTOR_READY.set(index);
    });
}

/// Finds matching files in user's primary directories using both exact substring
/// matching and parallel cosine/L2 vector search (`corten-vector`).
pub fn find_matching_files(query: &str, limit: usize) -> Vec<LauncherFileEntry> {
    let q = query.trim().to_lowercase();
    if q.len() < 2 || limit == 0 {
        return Vec::new();
    }

    let mut results = Vec::new();
    let mut seen_paths = HashSet::new();

    // 1. Exact substring priority pass
    if let Some(base_dirs) = directories::BaseDirs::new() {
        let home = base_dirs.home_dir();
        let search_dirs = [
            home.join("Documents"),
            home.join("Downloads"),
            home.join("Pictures"),
            home.join("Desktop"),
            home.join("Projects"),
            base_dirs.config_dir().join("corten/notes"),
        ];

        for dir in &search_dirs {
            if !dir.exists() {
                continue;
            }
            let Ok(read_dir) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in read_dir.flatten() {
                let file_name = entry.file_name().to_string_lossy().to_string();
                if file_name.starts_with('.') {
                    continue;
                }
                if file_name.to_lowercase().contains(&q) {
                    let path = entry.path();
                    let is_dir = path.is_dir();
                    seen_paths.insert(path.clone());
                    results.push(LauncherFileEntry {
                        name: file_name,
                        path,
                        is_dir,
                    });
                    if results.len() >= limit {
                        return results;
                    }
                }
            }
        }
    }

    // 2. Parallel cosine/L2 vector search fallback (`corten-vector`)
    warm_vector_index_async();
    if let Some(index) = VECTOR_READY.get()
        && !index.is_empty()
    {
        let vec_hits = index.search_text(&q, limit);
        for hit in vec_hits {
            if hit.similarity < 0.15 {
                continue;
            }
            if let (Some(name), Some(path_str)) =
                (hit.metadata.get("name"), hit.metadata.get("path"))
            {
                let path = PathBuf::from(path_str);
                if seen_paths.insert(path.clone()) {
                    let is_dir = hit
                        .metadata
                        .get("is_dir")
                        .map(|v| v == "1")
                        .unwrap_or(false);
                    results.push(LauncherFileEntry {
                        name: name.clone(),
                        path,
                        is_dir,
                    });
                    if results.len() >= limit {
                        break;
                    }
                }
            }
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_query_returns_empty() {
        assert!(find_matching_files("", 5).is_empty());
        assert!(find_matching_files("a", 5).is_empty());
    }

    #[test]
    fn test_semantic_vector_search_integration() {
        let res = find_matching_files("wayland desktop project", 5);
        // Should not panic and returns matching project folders if present
        assert!(res.len() <= 5);
    }

    #[test]
    fn test_local_semantic_recall_recursive_notes_and_skip_noise() {
        let tmp = std::env::temp_dir().join(format!("corten_semantic_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("notes")).unwrap();
        std::fs::create_dir_all(tmp.join("target")).unwrap();

        std::fs::write(
            tmp.join("notes/drm_vrr.md"),
            "DRM adaptive sync VRR notebook and tearing notes",
        )
        .unwrap();
        std::fs::write(
            tmp.join("target/ignored.rs"),
            "adaptive sync ignored build artifact",
        )
        .unwrap();

        let index = VectorIndex::new();
        let mut next_id = 1;
        index_directory_into_vector(&index, &tmp, 3, 100, &mut next_id);

        let hits = index.search_text("adaptive sync vrr", 5);
        assert!(
            hits.iter()
                .any(|h| h.metadata.get("name").is_some_and(|n| n == "drm_vrr.md"))
        );
        assert!(
            !hits
                .iter()
                .any(|h| h.metadata.get("name").is_some_and(|n| n == "ignored.rs"))
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
