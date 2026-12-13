use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use corten_i18n::Language;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ViewMode {
    #[default]
    List,
    Grid,
    Columns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SortColumn {
    #[default]
    Name,
    Size,
    Modified,
    Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

impl SortDirection {
    pub fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryKind {
    Directory,
    Code,
    Document,
    Image,
    Archive,
    AudioVideo,
    Executable,
    File,
}

impl EntryKind {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Directory => lang.tr_en("Folder", "Klasör"),
            Self::Code => lang.tr_en("Source Code", "Kaynak Kod"),
            Self::Document => lang.tr_en("Document", "Belge"),
            Self::Image => lang.tr_en("Image", "Görsel"),
            Self::Archive => lang.tr_en("Archive", "Arşiv"),
            Self::AudioVideo => lang.tr_en("Media", "Medya"),
            Self::Executable => lang.tr_en("Executable", "Çalıştırılabilir"),
            Self::File => lang.tr_en("File", "Dosya"),
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Directory => "DIR",
            Self::Code => "CODE",
            Self::Document => "DOC",
            Self::Image => "IMG",
            Self::Archive => "ZIP",
            Self::AudioVideo => "AV",
            Self::Executable => "BIN",
            Self::File => "FILE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    pub size: u64,
    pub modified_secs: u64,
    pub permissions: String,
}

impl FileEntry {
    pub fn from_path(path: PathBuf) -> Option<Self> {
        let symlink_meta = fs::symlink_metadata(&path).ok()?;
        let is_symlink = symlink_meta.file_type().is_symlink();
        let meta = fs::metadata(&path).unwrap_or(symlink_meta);
        let is_dir = meta.is_dir();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        let is_hidden = name.starts_with('.');
        let size = if is_dir { 0 } else { meta.len() };
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mode = meta.permissions().mode();
        let permissions = format_unix_mode(mode, is_dir, is_symlink);
        let kind = classify_entry(&path, is_dir, mode);

        Some(Self {
            name,
            path,
            kind,
            is_dir,
            is_symlink,
            is_hidden,
            size,
            modified_secs,
            permissions,
        })
    }

    pub fn is_archive(&self) -> bool {
        self.kind == EntryKind::Archive
    }

    pub fn is_image(&self) -> bool {
        self.kind == EntryKind::Image
    }
}

/// Returns the preview path for an image file if supported and reasonably sized (< 16 MB)
pub fn get_image_preview_path(path: &Path) -> Option<PathBuf> {
    let ext = path.extension()?.to_str()?;
    if matches!(
        ext,
        "png"
            | "PNG"
            | "jpg"
            | "JPG"
            | "jpeg"
            | "JPEG"
            | "webp"
            | "WEBP"
            | "bmp"
            | "BMP"
            | "ico"
            | "ICO"
    ) && let Ok(meta) = fs::metadata(path)
    {
        // Guard against massive images eating memory in the grid view
        if meta.len() <= 16 * 1024 * 1024 {
            return Some(path.to_path_buf());
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct EntryInspection {
    pub name: String,
    pub full_path: String,
    pub kind_label: &'static str,
    pub extension_upper: String,
    pub size_display: String,
    pub permissions: String,
    pub human_permissions: &'static str,
    pub modified_display: String,
    pub image_dimensions: Option<(u32, u32)>,
    pub line_count: Option<usize>,
    pub text_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarPlace {
    pub label: String,
    pub path: PathBuf,
    pub is_trash: bool,
    pub is_mount: bool,
    pub item_count: Option<usize>,
}

pub fn classify_entry(path: &Path, is_dir: bool, mode: u32) -> EntryKind {
    if is_dir {
        return EntryKind::Directory;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "rs" | "toml" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go"
        | "sh" | "zsh" | "fish" | "json" | "yaml" | "yml" | "html" | "css" | "scss" | "sql"
        | "lua" | "zig" | "nix" => EntryKind::Code,
        "md" | "txt" | "pdf" | "doc" | "docx" | "odt" | "rtf" | "csv" | "log" | "conf" | "ini" => {
            EntryKind::Document
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" => EntryKind::Image,
        "zip" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "7z" | "rar" | "zst" => EntryKind::Archive,
        "mp3" | "wav" | "flac" | "ogg" | "mp4" | "mkv" | "webm" | "avi" | "mov" => {
            EntryKind::AudioVideo
        }
        _ if (mode & 0o111) != 0 => EntryKind::Executable,
        _ => EntryKind::File,
    }
}

pub fn format_unix_mode(mode: u32, is_dir: bool, is_symlink: bool) -> String {
    let file_type = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let flags = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    let mut out = String::with_capacity(10);
    out.push(file_type);
    for (mask, ch) in flags {
        out.push(if (mode & mask) != 0 { ch } else { '-' });
    }
    out
}

pub fn format_size(bytes: u64) -> String {
    corten_config::format_bytes(bytes)
}

pub fn format_relative_time(modified_secs: u64, lang: Language) -> String {
    if modified_secs == 0 {
        return lang.tr_en("Unknown", "Bilinmiyor").to_string();
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(modified_secs);
    let diff = now.saturating_sub(modified_secs);
    if diff < 60 {
        lang.tr_en("Just now", "Az önce").to_string()
    } else if diff < 3600 {
        format!("{} {}", diff / 60, lang.tr_en("min ago", "dk önce"))
    } else if diff < 86_400 {
        format!("{} {}", diff / 3600, lang.tr_en("h ago", "sa önce"))
    } else if diff < 86_400 * 30 {
        format!("{} {}", diff / 86_400, lang.tr_en("d ago", "gün önce"))
    } else {
        format!(
            "{} {}",
            (diff / (86_400 * 30)).max(1),
            lang.tr_en("mo ago", "ay önce")
        )
    }
}

pub fn read_directory(
    dir: &Path,
    show_hidden: bool,
    search_query: &str,
    sort_col: SortColumn,
    sort_dir: SortDirection,
) -> Result<Vec<FileEntry>, String> {
    let read_dir = fs::read_dir(dir).map_err(|e| format!("Failed to read directory: {e}"))?;
    let query = search_query.trim().to_lowercase();
    let mut entries = Vec::new();

    for item in read_dir.flatten() {
        let Some(entry) = FileEntry::from_path(item.path()) else {
            continue;
        };
        if !show_hidden && entry.is_hidden {
            continue;
        }
        if !query.is_empty() && !entry.name.to_lowercase().contains(&query) {
            continue;
        }
        entries.push(entry);
    }

    sort_entries(&mut entries, sort_col, sort_dir);
    Ok(entries)
}

pub fn sort_entries(entries: &mut [FileEntry], sort_col: SortColumn, sort_dir: SortDirection) {
    entries.sort_by(|a, b| {
        // Directories always appear before regular files
        match (a.is_dir, b.is_dir) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }

        let ordering = match sort_col {
            SortColumn::Name => a
                .name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name)),
            SortColumn::Size => a
                .size
                .cmp(&b.size)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortColumn::Modified => a
                .modified_secs
                .cmp(&b.modified_secs)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortColumn::Kind => a
                .kind
                .cmp(&b.kind)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        };

        match sort_dir {
            SortDirection::Ascending => ordering,
            SortDirection::Descending => ordering.reverse(),
        }
    });
}

pub fn inspect_entry(entry: &FileEntry, lang: Language) -> EntryInspection {
    let size_display = if entry.is_dir {
        let count = fs::read_dir(&entry.path)
            .map(|rd| rd.flatten().count())
            .unwrap_or(0);
        format!("{count} {}", lang.tr_en("items", "öğe"))
    } else {
        format_size(entry.size)
    };

    let extension_upper = if entry.is_dir {
        lang.tr_en("FOLDER", "KLASÖR").to_string()
    } else {
        entry
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_uppercase())
            .unwrap_or_else(|| entry.kind.badge().to_string())
    };

    let human_permissions = describe_human_permissions(&entry.permissions, entry.is_dir, lang);

    let image_dimensions = if entry.is_image() {
        parse_image_dimensions(&entry.path)
    } else {
        None
    };

    let text_preview = if !entry.is_dir && entry.size <= 256 * 1024 {
        read_text_preview(&entry.path, 55, lang)
    } else {
        None
    };

    let line_count = text_preview.as_ref().map(|t| t.lines().count());

    EntryInspection {
        name: entry.name.clone(),
        full_path: entry.path.to_string_lossy().to_string(),
        kind_label: entry.kind.label(lang),
        extension_upper,
        size_display,
        permissions: entry.permissions.clone(),
        human_permissions,
        modified_display: format_relative_time(entry.modified_secs, lang),
        image_dimensions,
        line_count,
        text_preview,
    }
}

pub fn describe_human_permissions(perms: &str, is_dir: bool, lang: Language) -> &'static str {
    let chars: Vec<char> = perms.chars().collect();
    let owner_r = chars.get(1) == Some(&'r');
    let owner_w = chars.get(2) == Some(&'w');
    let owner_x = chars.get(3) == Some(&'x');
    if !is_dir && owner_x {
        lang.tr_en("Executable", "Çalıştırılabilir")
    } else if owner_r && owner_w {
        lang.tr_en("Read & Write", "Okuma & Yazma")
    } else if owner_r {
        lang.tr_en("Read-Only", "Salt Okunur")
    } else {
        lang.tr_en("Restricted Access", "Kısıtlı Erişim")
    }
}

pub fn parse_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0u8; 32];
    let n = file.read(&mut header).ok()?;
    if n >= 24 && &header[0..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
        let h = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    if n >= 10 && (&header[0..6] == b"GIF87a" || &header[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes([header[6], header[7]]) as u32;
        let h = u16::from_le_bytes([header[8], header[9]]) as u32;
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    if n >= 26 && &header[0..2] == b"BM" {
        let w = i32::from_le_bytes([header[18], header[19], header[20], header[21]]).unsigned_abs();
        let h = i32::from_le_bytes([header[22], header[23], header[24], header[25]]).unsigned_abs();
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    None
}

pub fn sibling_directories(dir: &Path, show_hidden: bool) -> Vec<(String, PathBuf)> {
    let parent = dir.parent().unwrap_or(dir);
    let mut dirs = Vec::new();
    if let Ok(rd) = fs::read_dir(parent) {
        for item in rd.flatten() {
            let p = item.path();
            if p.is_dir() {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !show_hidden && name.starts_with('.') {
                    continue;
                }
                if !name.is_empty() {
                    dirs.push((name, p));
                }
            }
        }
    }
    dirs.sort_by_key(|a| a.0.to_lowercase());
    dirs.truncate(18);
    dirs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitFileStatus {
    Modified,
    Added,
    Untracked,
    Deleted,
    Renamed,
    Conflict,
}

impl GitFileStatus {
    pub fn badge_letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Untracked => "?",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Conflict => "!",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitDirStatus {
    pub branch: Option<String>,
    pub files: std::collections::HashMap<String, GitFileStatus>,
}

impl GitFileStatus {
    pub fn severity(self) -> u8 {
        match self {
            GitFileStatus::Conflict => 6,
            GitFileStatus::Deleted => 5,
            GitFileStatus::Modified => 4,
            GitFileStatus::Added => 3,
            GitFileStatus::Renamed => 2,
            GitFileStatus::Untracked => 1,
        }
    }
}

fn map_porcelain_code(x: char, y: char) -> Option<GitFileStatus> {
    if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
        return Some(GitFileStatus::Conflict);
    }
    if x == '?' && y == '?' {
        return Some(GitFileStatus::Untracked);
    }
    if x == 'R' || y == 'R' {
        return Some(GitFileStatus::Renamed);
    }
    if x == 'A' || y == 'A' || x == 'C' || y == 'C' {
        return Some(GitFileStatus::Added);
    }
    if x == 'D' || y == 'D' {
        return Some(GitFileStatus::Deleted);
    }
    if x == 'M' || y == 'M' || x == 'T' || y == 'T' {
        return Some(GitFileStatus::Modified);
    }
    None
}

fn unquote_porcelain_path(raw: &str) -> String {
    let trimmed = raw.trim_end_matches(['\r', '\n']);
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        inner.replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        trimmed.to_string()
    }
}

pub fn parse_git_status_porcelain(output: &str, rel_dir: &str) -> GitDirStatus {
    let mut result = GitDirStatus::default();
    let prefix = rel_dir.trim_matches('/');

    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let clean = rest
                .split("...")
                .next()
                .unwrap_or(rest)
                .trim_start_matches("No commits yet on ")
                .trim();
            if !clean.is_empty() && clean != "HEAD (no branch)" {
                result.branch = Some(clean.to_string());
            } else if clean == "HEAD (no branch)" {
                result.branch = Some("HEAD".to_string());
            }
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let mut chars = line.chars();
        let x = chars.next().unwrap_or(' ');
        let y = chars.next().unwrap_or(' ');
        let Some(status) = map_porcelain_code(x, y) else {
            continue;
        };
        let raw_path = line.get(3..).unwrap_or("").trim_end_matches(['\r', '\n']);
        let is_rename_or_copy = x == 'R' || y == 'R' || x == 'C' || y == 'C';
        let selected_raw = if is_rename_or_copy {
            raw_path.rsplit(" -> ").next().unwrap_or(raw_path)
        } else {
            raw_path
        };
        let unquoted = unquote_porcelain_path(selected_raw);
        let target = unquoted.trim_start_matches("./");
        let relative = if prefix.is_empty() {
            target
        } else if let Some(stripped) = target.strip_prefix(&format!("{prefix}/")) {
            stripped
        } else {
            continue;
        };
        if let Some(entry_name) = relative.split('/').next()
            && !entry_name.is_empty()
        {
            result
                .files
                .entry(entry_name.to_string())
                .and_modify(|prev| {
                    if status.severity() > prev.severity() {
                        *prev = status;
                    }
                })
                .or_insert(status);
        }
    }

    result
}

pub fn query_git_dir_status(dir: &Path) -> GitDirStatus {
    let prefix_out = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--show-prefix"])
        .output();
    let Ok(prefix_res) = prefix_out else {
        return GitDirStatus::default();
    };
    if !prefix_res.status.success() {
        return GitDirStatus::default();
    }
    let rel_dir = String::from_utf8_lossy(&prefix_res.stdout)
        .trim()
        .to_string();

    let status_out = Command::new("git")
        .arg("--no-optional-locks")
        .args(["-c", "core.quotepath=false"])
        .arg("-C")
        .arg(dir)
        .args(["status", "--porcelain=v1", "-b", "--untracked-files=normal"])
        .output();
    let Ok(status_res) = status_out else {
        return GitDirStatus::default();
    };
    if !status_res.status.success() {
        return GitDirStatus::default();
    }
    let text = String::from_utf8_lossy(&status_res.stdout);
    parse_git_status_porcelain(&text, &rel_dir)
}

pub fn query_disk_usage(path: &Path) -> Option<(u64, u64, f32)> {
    let out = Command::new("df")
        .args(["-B1", "--output=used,size"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let data_line = text.lines().nth(1)?;
    let mut parts = data_line.split_whitespace();
    let used: u64 = parts.next()?.parse().ok()?;
    let total: u64 = parts.next()?.parse().ok()?;
    if total == 0 {
        return None;
    }
    let ratio = (used as f64 / total as f64).clamp(0.0, 1.0) as f32;
    Some((used, total, ratio))
}

fn read_text_preview(path: &Path, max_lines: usize, lang: Language) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(8192);
    file.by_ref().take(8192).read_to_end(&mut buf).ok()?;
    if buf.is_empty() {
        return Some(lang.tr_en("(Empty file)", "(Boş dosya)").to_string());
    }
    // Reject binary files containing NUL bytes
    if buf.contains(&0) {
        return None;
    }
    let text = std::str::from_utf8(&buf).ok()?;
    let preview: Vec<&str> = text.lines().take(max_lines).collect();
    Some(preview.join("\n"))
}

pub fn trash_files_dir() -> PathBuf {
    if let Some(base) = directories::BaseDirs::new() {
        base.data_local_dir().join("Trash").join("files")
    } else {
        PathBuf::from("/tmp/corten-trash/files")
    }
}

pub fn trash_info_dir() -> PathBuf {
    if let Some(base) = directories::BaseDirs::new() {
        base.data_local_dir().join("Trash").join("info")
    } else {
        PathBuf::from("/tmp/corten-trash/info")
    }
}

fn quick_dir_count(path: &Path) -> Option<usize> {
    fs::read_dir(path).ok().map(|rd| {
        rd.take(500)
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .count()
    })
}

pub fn standard_places(lang: Language) -> Vec<SidebarPlace> {
    let mut places = Vec::new();
    let home = directories::BaseDirs::new()
        .map(|b| b.home_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("/"));

    places.push(SidebarPlace {
        label: lang.tr_en("Home", "Ev").into(),
        path: home.clone(),
        is_trash: false,
        is_mount: false,
        item_count: quick_dir_count(&home),
    });

    for (en, tr, rel) in [
        ("Desktop", "Masaüstü", "Desktop"),
        ("Documents", "Belgeler", "Documents"),
        ("Downloads", "İndirilenler", "Downloads"),
        ("Pictures", "Resimler", "Pictures"),
        ("Projects", "Projeler", "Projects"),
    ] {
        let candidate = home.join(rel);
        if candidate.exists() {
            let count = quick_dir_count(&candidate);
            places.push(SidebarPlace {
                label: lang.tr_en(en, tr).into(),
                path: candidate,
                is_trash: false,
                is_mount: false,
                item_count: count,
            });
        }
    }

    let trash = trash_files_dir();
    let _ = fs::create_dir_all(&trash);
    let trash_count = quick_dir_count(&trash);
    places.push(SidebarPlace {
        label: lang.tr_en("Trash", "Çöp Kutusu").into(),
        path: trash,
        is_trash: true,
        is_mount: false,
        item_count: trash_count,
    });

    for mount in discover_mounts() {
        places.push(mount);
    }

    places
}

pub fn discover_mounts() -> Vec<SidebarPlace> {
    let mut mounts = Vec::new();
    let user = std::env::var("USER").unwrap_or_default();
    let mut roots = vec![PathBuf::from("/mnt")];
    if !user.is_empty() {
        roots.push(PathBuf::from(format!("/run/media/{user}")));
        roots.push(PathBuf::from(format!("/media/{user}")));
    }

    for root in roots {
        if let Ok(rd) = fs::read_dir(&root) {
            for item in rd.flatten() {
                let p = item.path();
                if p.is_dir() {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Disk".into());
                    let count = quick_dir_count(&p);
                    mounts.push(SidebarPlace {
                        label: name,
                        path: p,
                        is_trash: false,
                        is_mount: true,
                        item_count: count,
                    });
                }
            }
        }
    }
    mounts
}

pub fn unique_destination(dest_dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dest_dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }

    let path_obj = Path::new(file_name);
    let stem = path_obj
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| file_name.to_string());
    let ext = path_obj
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();

    for idx in 1..1000 {
        let suffix = if idx == 1 {
            " (kopya)".to_string()
        } else {
            format!(" (kopya {idx})")
        };
        let next = dest_dir.join(format!("{stem}{suffix}{ext}"));
        if !next.exists() {
            return next;
        }
    }
    dest_dir.join(format!("{file_name}.copy"))
}

pub fn copy_entry_recursive(src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let file_name = src
        .file_name()
        .ok_or_else(|| "Invalid source file name".to_string())?
        .to_string_lossy()
        .to_string();
    let target = unique_destination(dest_dir, &file_name);
    copy_path_to(src, &target)?;
    Ok(target)
}

fn copy_path_to(src: &Path, dst: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(src).map_err(|e| format!("Failed to read metadata: {e}"))?;
    if meta.is_dir() {
        fs::create_dir_all(dst).map_err(|e| format!("Failed to create folder: {e}"))?;
        let rd = fs::read_dir(src).map_err(|e| format!("Failed to read folder: {e}"))?;
        for item in rd.flatten() {
            let child_src = item.path();
            let child_dst = dst.join(item.file_name());
            copy_path_to(&child_src, &child_dst)?;
        }
        Ok(())
    } else {
        fs::copy(src, dst)
            .map(|_| ())
            .map_err(|e| format!("Failed to copy file: {e}"))
    }
}

pub fn move_entry(src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let file_name = src
        .file_name()
        .ok_or_else(|| "Invalid source file name".to_string())?
        .to_string_lossy()
        .to_string();
    let target = unique_destination(dest_dir, &file_name);
    match fs::rename(src, &target) {
        Ok(()) => Ok(target),
        Err(_) => {
            // Cross-device fallback: recursive copy + delete source
            copy_path_to(src, &target)?;
            delete_permanently(src)?;
            Ok(target)
        }
    }
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('/') {
        return Err("Invalid folder name".into());
    }
    let target = parent.join(trimmed);
    if target.exists() {
        return Err("An item with this name already exists".into());
    }
    fs::create_dir(&target).map_err(|e| format!("Failed to create folder: {e}"))?;
    Ok(target)
}

pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('/') {
        return Err("Invalid file name".into());
    }
    let target = parent.join(trimmed);
    if target.exists() {
        return Err("An item with this name already exists".into());
    }
    fs::File::create(&target).map_err(|e| format!("Failed to create file: {e}"))?;
    Ok(target)
}

pub fn rename_entry(src: &Path, new_name: &str) -> Result<PathBuf, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || trimmed.contains('/') {
        return Err("Invalid new name".into());
    }
    let parent = src
        .parent()
        .ok_or_else(|| "Parent directory not found".to_string())?;
    let target = parent.join(trimmed);
    if target == src {
        return Ok(target);
    }
    if target.exists() {
        return Err("Target name is already in use".into());
    }
    fs::rename(src, &target).map_err(|e| format!("Failed to rename: {e}"))?;
    Ok(target)
}

pub fn move_to_trash(src: &Path) -> Result<PathBuf, String> {
    move_to_trash_in(src, &trash_files_dir(), &trash_info_dir())
}

pub fn move_to_trash_in(src: &Path, files_dir: &Path, info_dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(files_dir).map_err(|e| format!("Failed to create trash directory: {e}"))?;
    fs::create_dir_all(info_dir)
        .map_err(|e| format!("Failed to create trash info directory: {e}"))?;

    let file_name = src
        .file_name()
        .ok_or_else(|| "Invalid file name".to_string())?
        .to_string_lossy()
        .to_string();
    let dest = unique_destination(files_dir, &file_name);
    let trashed_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(file_name);

    let info_path = info_dir.join(format!("{trashed_name}.trashinfo"));
    let abs_src = src.canonicalize().unwrap_or_else(|_| src.to_path_buf());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // Format YYYY-MM-DDTHH:MM:SS
    let days = now / 86400;
    let rem_secs = now % 86400;
    let hours = rem_secs / 3600;
    let minutes = (rem_secs % 3600) / 60;
    let seconds = rem_secs % 60;
    // Approximating standard date from unix epoch days
    let mut year = 1970;
    let mut d = days;
    loop {
        let leap = if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
            366
        } else {
            365
        };
        if d < leap {
            break;
        }
        d -= leap;
        year += 1;
    }
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [
        31,
        if is_leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1;
    for &md in &month_days {
        if d < md {
            break;
        }
        d -= md;
        month += 1;
    }
    let day = d + 1;
    let deletion_date =
        format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}");
    let info_contents = format!(
        "[Trash Info]\nPath={}\nDeletionDate={deletion_date}\n",
        abs_src.to_string_lossy()
    );
    let _ = fs::write(&info_path, info_contents);

    match fs::rename(src, &dest) {
        Ok(()) => Ok(dest),
        Err(_) => {
            copy_path_to(src, &dest)?;
            delete_permanently(src)?;
            Ok(dest)
        }
    }
}

pub fn restore_from_trash(trashed_path: &Path) -> Result<PathBuf, String> {
    restore_from_trash_in(trashed_path, &trash_info_dir())
}

pub fn restore_from_trash_in(trashed_path: &Path, info_dir: &Path) -> Result<PathBuf, String> {
    let name = trashed_path
        .file_name()
        .ok_or_else(|| "Invalid trash item".to_string())?
        .to_string_lossy()
        .to_string();
    let info_path = info_dir.join(format!("{name}.trashinfo"));
    let info_text = fs::read_to_string(&info_path)
        .map_err(|_| "Restore info (.trashinfo) not found for this item".to_string())?;

    let orig_path_str = info_text
        .lines()
        .find_map(|line| line.strip_prefix("Path="))
        .ok_or_else(|| "Failed to resolve restore path".to_string())?;

    let orig_path = PathBuf::from(orig_path_str.trim());
    let orig_parent = orig_path
        .parent()
        .ok_or_else(|| "Invalid destination parent folder".to_string())?;
    fs::create_dir_all(orig_parent)
        .map_err(|e| format!("Failed to create destination folder: {e}"))?;

    let orig_name = orig_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(name);
    let final_dest = unique_destination(orig_parent, &orig_name);

    match fs::rename(trashed_path, &final_dest) {
        Ok(()) => {
            let _ = fs::remove_file(&info_path);
            Ok(final_dest)
        }
        Err(_) => {
            copy_path_to(trashed_path, &final_dest)?;
            delete_permanently(trashed_path)?;
            let _ = fs::remove_file(&info_path);
            Ok(final_dest)
        }
    }
}

pub fn empty_trash() -> Result<(), String> {
    let files_dir = trash_files_dir();
    let info_dir = trash_info_dir();
    if files_dir.exists() {
        let _ = fs::remove_dir_all(&files_dir);
        let _ = fs::create_dir_all(&files_dir);
    }
    if info_dir.exists() {
        let _ = fs::remove_dir_all(&info_dir);
        let _ = fs::create_dir_all(&info_dir);
    }
    Ok(())
}

pub fn delete_permanently(target: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(target).map_err(|e| format!("File not found: {e}"))?;
    if meta.is_dir() {
        fs::remove_dir_all(target).map_err(|e| format!("Failed to delete folder: {e}"))
    } else {
        fs::remove_file(target).map_err(|e| format!("Failed to delete file: {e}"))
    }
}

pub fn open_with_system(path: &Path) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to start xdg-open: {e}"))
}

pub fn spawn_terminal_in(dir: &Path) -> Result<(), String> {
    let mut last_err = None;
    let wayland_display = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "corten-0".into());
    for prog in [
        "corten-terminal",
        "alacritty",
        "foot",
        "kitty",
        "konsole",
        "xterm",
        "pterm",
        "bash",
    ] {
        let mut cmd = Command::new(prog);
        cmd.current_dir(dir)
            .env("WAYLAND_DISPLAY", &wayland_display);
        match cmd.spawn() {
            Ok(_) => return Ok(()),
            Err(e) => last_err = Some(e),
        }
    }
    Err(format!(
        "Terminal not found: {}",
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "no terminal installed".into())
    ))
}

pub fn extract_archive(archive_path: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let file_name = archive_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = file_name.to_ascii_lowercase();
    let stem = lower
        .strip_suffix(".tar.gz")
        .or_else(|| lower.strip_suffix(".tar.xz"))
        .or_else(|| lower.strip_suffix(".tar.bz2"))
        .or_else(|| lower.strip_suffix(".tar.zst"))
        .or_else(|| archive_path.file_stem().and_then(|s| s.to_str()))
        .unwrap_or("extracted");

    let out_dir = unique_destination(dest_dir, stem);
    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Failed to create extraction directory: {e}"))?;

    let status = if lower.ends_with(".zip") {
        Command::new("unzip")
            .arg("-q")
            .arg(archive_path)
            .arg("-d")
            .arg(&out_dir)
            .status()
    } else {
        Command::new("tar")
            .arg("-xf")
            .arg(archive_path)
            .arg("-C")
            .arg(&out_dir)
            .status()
    };

    match status {
        Ok(s) if s.success() => Ok(out_dir),
        Ok(s) => Err(format!("Archive extraction error (code: {:?})", s.code())),
        Err(e) => Err(format!("Failed to launch archive tool: {e}")),
    }
}

pub fn create_archive(source_path: &Path, format: &str) -> Result<PathBuf, String> {
    let parent = source_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = source_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".into());
    let ext = match format {
        "zip" => "zip",
        "tar.zst" => "tar.zst",
        _ => "tar.gz",
    };
    let dest_name = format!("{}.{}", stem, ext);
    let dest_path = unique_destination(parent, &dest_name);
    let entry_name = source_path.file_name().unwrap_or_default();

    let status = match format {
        "zip" => Command::new("zip")
            .arg("-r")
            .arg(&dest_path)
            .arg(entry_name)
            .current_dir(parent)
            .status(),
        "tar.zst" => Command::new("tar")
            .args(["--zstd", "-cf"])
            .arg(&dest_path)
            .arg(entry_name)
            .current_dir(parent)
            .status(),
        _ => Command::new("tar")
            .arg("-czf")
            .arg(&dest_path)
            .arg(entry_name)
            .current_dir(parent)
            .status(),
    };

    match status {
        Ok(s) if s.success() => Ok(dest_path),
        Ok(s) => Err(format!("Archive creation error (code: {:?})", s.code())),
        Err(e) => Err(format!("Failed to launch archive tool (zip/tar): {e}")),
    }
}

pub fn breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let mut crumbs = Vec::new();
    let mut acc = PathBuf::new();
    for comp in path.components() {
        acc.push(comp);
        let label = match comp {
            std::path::Component::RootDir => "/".to_string(),
            other => other.as_os_str().to_string_lossy().to_string(),
        };
        crumbs.push((label, acc.clone()));
    }
    if crumbs.is_empty() {
        crumbs.push(("/".to_string(), PathBuf::from("/")));
    }
    crumbs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directories_sort_before_files_and_respect_direction() {
        let tmp = std::env::temp_dir().join("corten_files_test_sort");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("zeta_dir")).unwrap();
        fs::write(tmp.join("alpha.rs"), "fn main() {}").unwrap();
        fs::write(tmp.join("beta.txt"), "hello").unwrap();

        let list =
            read_directory(&tmp, false, "", SortColumn::Name, SortDirection::Ascending).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].name, "zeta_dir");
        assert!(list[0].is_dir);
        assert_eq!(list[1].name, "alpha.rs");
        assert_eq!(list[1].kind, EntryKind::Code);
        assert_eq!(list[2].name, "beta.txt");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn copy_rename_and_trash_roundtrip_work() {
        let tmp = std::env::temp_dir().join("corten_files_test_ops");
        let _ = fs::remove_dir_all(&tmp);
        let src_dir = tmp.join("src");
        let dst_dir = tmp.join("dst");
        let trash_files = tmp.join("trash/files");
        let trash_info = tmp.join("trash/info");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let file = create_file(&src_dir, "notes.md").unwrap();
        fs::write(&file, "# Corten Files").unwrap();

        let renamed = rename_entry(&file, "readme.md").unwrap();
        assert!(renamed.exists());

        let copied1 = copy_entry_recursive(&renamed, &dst_dir).unwrap();
        let copied2 = copy_entry_recursive(&renamed, &dst_dir).unwrap();
        assert!(copied1.exists());
        assert!(copied2.exists());
        assert_ne!(copied1, copied2);

        let trashed = move_to_trash_in(&renamed, &trash_files, &trash_info).unwrap();
        assert!(!renamed.exists());
        assert!(trashed.exists());

        let restored = restore_from_trash_in(&trashed, &trash_info).unwrap();
        assert!(restored.exists());
        assert_eq!(fs::read_to_string(&restored).unwrap(), "# Corten Files");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sibling_directories_and_enriched_inspection_work() {
        let tmp = std::env::temp_dir().join("corten_files_test_miller_inspect");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("alpha")).unwrap();
        fs::create_dir_all(tmp.join("beta")).unwrap();
        fs::create_dir_all(tmp.join(".hidden_dir")).unwrap();

        let siblings = sibling_directories(&tmp.join("alpha"), false);
        let names: Vec<String> = siblings.into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, vec!["alpha".to_string(), "beta".to_string()]);

        let png_path = tmp.join("alpha/sample.png");
        let mut png_bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png_bytes.extend_from_slice(&[0, 0, 0, 13, b'I', b'H', b'D', b'R']);
        png_bytes.extend_from_slice(&1920u32.to_be_bytes());
        png_bytes.extend_from_slice(&1080u32.to_be_bytes());
        png_bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        fs::write(&png_path, &png_bytes).unwrap();

        let entry = FileEntry::from_path(png_path).unwrap();
        let info_en = inspect_entry(&entry, Language::En);
        assert_eq!(info_en.extension_upper, "PNG");
        assert_eq!(info_en.image_dimensions, Some((1920, 1080)));
        assert_eq!(info_en.human_permissions, "Read & Write");

        let info_tr = inspect_entry(&entry, Language::Tr);
        assert_eq!(info_tr.human_permissions, "Okuma & Yazma");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_parse_git_status_porcelain_branch_and_files() {
        let porcelain = "\
## main...origin/main
 M Cargo.toml
A  src/new_file.rs
?? notes.txt
R  old.rs -> src/renamed.rs
";
        let root = parse_git_status_porcelain(porcelain, "");
        assert_eq!(root.branch.as_deref(), Some("main"));
        assert_eq!(root.files.get("Cargo.toml"), Some(&GitFileStatus::Modified));
        assert_eq!(root.files.get("src"), Some(&GitFileStatus::Added));
        assert_eq!(root.files.get("notes.txt"), Some(&GitFileStatus::Untracked));

        let sub = parse_git_status_porcelain(porcelain, "src/");
        assert_eq!(sub.files.get("new_file.rs"), Some(&GitFileStatus::Added));
        assert_eq!(sub.files.get("renamed.rs"), Some(&GitFileStatus::Renamed));
        assert!(!sub.files.contains_key("Cargo.toml"));

        // Higher-severity status in a directory beats earlier lower-severity files, and " -> " in a non-rename name is preserved.
        let edge_porcelain = "\
## feature/tr-üğş
?? dir/draft.txt
 M dir/lib.rs
?? not -> renamed.txt
 C dir/güzel dosya.rs
";
        let edge = parse_git_status_porcelain(edge_porcelain, "");
        assert_eq!(edge.files.get("dir"), Some(&GitFileStatus::Modified));
        assert_eq!(
            edge.files.get("not -> renamed.txt"),
            Some(&GitFileStatus::Untracked)
        );
    }

    #[test]
    fn test_create_and_extract_tar_gz_archive_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("corten_archive_rt_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("bundle")).unwrap();
        fs::write(tmp.join("bundle/hello.txt"), "corten archive ok\n").unwrap();

        let archive = create_archive(&tmp.join("bundle"), "tar.gz").expect("create tar.gz");
        assert!(archive.exists());
        assert!(archive.to_string_lossy().ends_with(".tar.gz"));

        let out_root = tmp.join("out");
        fs::create_dir_all(&out_root).unwrap();
        let extracted = extract_archive(&archive, &out_root).expect("extract tar.gz");
        let content = fs::read_to_string(extracted.join("bundle/hello.txt")).unwrap();
        assert_eq!(content, "corten archive ok\n");

        let _ = fs::remove_dir_all(&tmp);
    }
}
