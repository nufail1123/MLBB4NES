use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCategory {
    Core,
    Optional,
}

#[derive(Debug, Clone)]
pub struct ToolStatus {
    pub name: &'static str,
    pub category: ToolCategory,
    pub available: bool,
    pub detail: String,
}

impl ToolStatus {
    fn found(name: &'static str, category: ToolCategory, detail: String) -> Self {
        Self {
            name,
            category,
            available: true,
            detail,
        }
    }

    fn missing(name: &'static str, category: ToolCategory) -> Self {
        Self {
            name,
            category,
            available: false,
            detail: "Not found".to_string(),
        }
    }
}

pub fn check_all_tools() -> Vec<ToolStatus> {
    vec![
        check_tool(
            "adb",
            ToolCategory::Core,
            &["adb"],
            &adb_extra_paths(),
            &["version"],
        ),
        check_tool(
            "uv",
            ToolCategory::Core,
            &["uv"],
            &uv_extra_paths(),
            &["--version"],
        ),
        check_tool(
            "ffmpeg",
            ToolCategory::Optional,
            &["ffmpeg"],
            &ffmpeg_extra_paths(),
            &["-version"],
        ),
        check_tool(
            "imagemagick",
            ToolCategory::Optional,
            &["magick", "convert"],
            &imagemagick_extra_paths(),
            &["--version"],
        ),
        check_tool(
            "blender",
            ToolCategory::Optional,
            &["blender"],
            &blender_extra_paths(),
            &["--version"],
        ),
        check_unity_editor(),
    ]
}

fn check_tool(
    display_name: &'static str,
    category: ToolCategory,
    bins: &[&str],
    extra_paths: &[PathBuf],
    version_args: &[&str],
) -> ToolStatus {
    for bin in bins {
        if let Some(path) = find_in_path(bin) {
            let detail = probe_version(&path, version_args)
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            return ToolStatus::found(display_name, category, detail);
        }
    }

    for candidate in extra_paths {
        if is_executable_file(candidate) {
            let detail = probe_version(candidate, version_args)
                .unwrap_or_else(|| candidate.to_string_lossy().into_owned());
            return ToolStatus::found(display_name, category, detail);
        }
    }

    ToolStatus::missing(display_name, category)
}

fn check_unity_editor() -> ToolStatus {
    const NAME: &str = "Unity Editor";
    const CAT: ToolCategory = ToolCategory::Optional;
    for bin in &["unity-editor", "unity", "Unity"] {
        if let Some(path) = find_in_path(bin) {
            return ToolStatus::found(NAME, CAT, path.to_string_lossy().into_owned());
        }
    }

    for hub_root in unity_hub_roots() {
        if let Ok(entries) = std::fs::read_dir(&hub_root) {
            let mut versions: Vec<(String, PathBuf)> = entries
                .filter_map(|e| e.ok())
                .filter_map(|entry| {
                    let version_name = entry.file_name().to_string_lossy().into_owned();
                    let editor_bin = if cfg!(windows) {
                        entry.path().join("Editor").join("Unity.exe")
                    } else {
                        entry.path().join("Editor").join("Unity")
                    };
                    if is_executable_file(&editor_bin) {
                        Some((version_name, editor_bin))
                    } else {
                        None
                    }
                })
                .collect();
            versions.sort_by(|a, b| b.0.cmp(&a.0));
            if let Some((ver, _)) = versions.into_iter().next() {
                return ToolStatus::found(NAME, CAT, ver);
            }
        }
    }

    for candidate in unity_extra_paths() {
        if is_executable_file(&candidate) {
            return ToolStatus::found(NAME, CAT, candidate.to_string_lossy().into_owned());
        }
    }

    ToolStatus::missing(NAME, CAT)
}

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = if cfg!(windows) && !bin.ends_with(".exe") {
            let exe = dir.join(format!("{bin}.exe"));
            if is_executable_file(&exe) {
                return Some(exe);
            }
            dir.join(bin)
        } else {
            dir.join(bin)
        };
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn probe_version(path: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new(path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    let raw = if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout)
    } else {
        String::from_utf8_lossy(&output.stderr)
    };
    let first_line = raw.lines().next()?.trim();
    if first_line.is_empty() {
        None
    } else {
        let truncated = if first_line.len() > 48 {
            format!("{}...", &first_line[..45])
        } else {
            first_line.to_string()
        };
        Some(truncated)
    }
}

fn adb_extra_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join("Android/Sdk/platform-tools/adb"));
        paths.push(home.join("Android/Sdk/platform-tools/adb.exe"));
    }
    if let Some(local_data) = dirs::data_local_dir() {
        paths.push(local_data.join("Android/Sdk/platform-tools/adb.exe"));
    }
    paths.push(PathBuf::from("/opt/android-sdk/platform-tools/adb"));
    paths.push(PathBuf::from("/usr/lib/android-sdk/platform-tools/adb"));
    paths
}

fn uv_extra_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join(".local/bin/uv"));
        paths.push(home.join(".cargo/bin/uv"));
        paths.push(home.join(".local/bin/uv.exe"));
        paths.push(home.join(".cargo/bin/uv.exe"));
    }
    paths
}

fn ffmpeg_extra_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/bin/ffmpeg"),
        PathBuf::from("/usr/local/bin/ffmpeg"),
        PathBuf::from("C:\\ffmpeg\\bin\\ffmpeg.exe"),
    ]
}

fn blender_extra_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/bin/blender"),
        PathBuf::from("/opt/blender/blender"),
        PathBuf::from("/usr/local/bin/blender"),
    ]
}

fn imagemagick_extra_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/bin/magick"),
        PathBuf::from("/usr/bin/convert"),
        PathBuf::from("/usr/local/bin/magick"),
    ]
}

fn unity_hub_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join("Unity/Hub/Editor"));
    }
    roots.push(PathBuf::from("/opt/Unity/Hub/Editor"));
    roots.push(PathBuf::from("C:\\Program Files\\Unity\\Hub\\Editor"));
    roots
}

fn unity_extra_paths() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/opt/unity/Editor/Unity"),
        PathBuf::from("/usr/bin/unity-editor"),
    ]
}
