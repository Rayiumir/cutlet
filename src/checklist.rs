//! Pre-export preview, size/space estimation, and checklist validation.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::logic::{Rotation, sanitize_name};
use crate::preset::{OutputFormat, Quality, ScaleSize};

/// Safety factor for temporary `.part` files and container overhead.
pub const SPACE_MARGIN: f64 = 1.15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckLevel {
    Ok,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckItem {
    pub level: CheckLevel,
    pub message: String,
}

/// One output file planned for export.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedItem {
    pub source: Option<PathBuf>,
    pub output_name: String,
    pub duration: f64,
    pub source_duration: Option<f64>,
    pub source_size: Option<(u32, u32)>,
    pub source_bytes: Option<u64>,
    pub duplicate_in_batch: bool,
    pub exists_on_disk: bool,
    pub missing_source: bool,
}

/// Complete pre-export plan shown in the checklist modal.
#[derive(Clone, Debug)]
pub struct ExportPlan {
    pub items: Vec<PlannedItem>,
    pub dir: PathBuf,
    pub format: OutputFormat,
    pub quality: Quality,
    pub scale: ScaleSize,
    pub rotation: Rotation,
    pub watermark_enabled: bool,
    pub watermark_error: Option<String>,
    pub intro_enabled: bool,
    pub intro_error: Option<String>,
    pub free_bytes: Option<u64>,
    /// Total output bits per second, when the settings fix it.
    pub bitrate_bps: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Checklist {
    pub item_count: usize,
    pub total_duration: f64,
    pub estimated_bytes: u64,
    pub required_bytes: u64,
    pub free_bytes: Option<u64>,
    pub items: Vec<PlannedItem>,
    pub checks: Vec<CheckItem>,
}

impl Checklist {
    pub fn has_errors(&self) -> bool {
        self.checks.iter().any(|c| c.level == CheckLevel::Error)
    }
}

/// Estimates output bytes for a single planned item.
pub fn estimate_item_bytes(
    item: &PlannedItem,
    total_duration: Option<f64>,
    quality: Quality,
    scale: ScaleSize,
    reencodes: bool,
) -> u64 {
    let dur = item.duration.max(0.0);
    if dur <= 0.0 {
        return 0;
    }
    let effective_quality = if reencodes && quality.is_copy() {
        Quality::Balanced
    } else {
        quality
    };
    if let Some(src_bytes) = item.source_bytes
        && src_bytes > 0
    {
        let ratio = match total_duration {
            Some(total) if total > 0.0 => (dur / total).clamp(0.0, 1.0),
            _ => 1.0,
        };
        let scaled = if reencodes {
            scale.size_factor(item.source_size.map(|(_, h)| h))
        } else {
            1.0
        };
        let est = src_bytes as f64 * ratio * effective_quality.size_factor() * scaled;
        return est.round().max(1.0) as u64;
    }
    // Fallback heuristic when the source size is unavailable.
    let bytes = dur * effective_quality.fallback_bps() / 8.0;
    bytes.round().max(1.0) as u64
}

/// Evaluates an [`ExportPlan`] into a summary and actionable checklist.
pub fn build_checklist(plan: &ExportPlan) -> Checklist {
    let mut items = plan.items.clone();
    let mut checks = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut duplicate_count = 0usize;
    let mut existing_count = 0usize;
    let mut missing_count = 0usize;

    let ext = plan.format.extension();
    let reencodes = !plan.quality.is_copy()
        || plan.scale != ScaleSize::Original
        || plan.rotation != Rotation::None
        || plan.watermark_enabled
        || plan.intro_enabled;

    let mut total_duration = 0.0;
    let mut estimated_bytes = 0u64;

    for item in &mut items {
        let clean = sanitize_name(&item.output_name);
        let filename = format!("{clean}.{ext}");
        // Only Windows folds file-name case; elsewhere "Clip.mp4" and "clip.mp4" differ.
        #[cfg(windows)]
        let key = filename.to_lowercase();
        #[cfg(not(windows))]
        let key = filename.clone();
        if !seen_names.insert(key) {
            item.duplicate_in_batch = true;
            duplicate_count += 1;
        } else {
            item.duplicate_in_batch = false;
        }
        item.output_name = filename.clone();
        item.exists_on_disk = plan.dir.join(&filename).exists();
        if item.exists_on_disk {
            existing_count += 1;
        }
        if item.missing_source {
            missing_count += 1;
        }
        total_duration += item.duration.max(0.0);
        // A known bitrate (or sound only) says more than the size of the source.
        let bps = plan
            .bitrate_bps
            .or_else(|| plan.format.is_audio().then_some(192_000.0));
        let bytes = match bps {
            Some(bps) => (item.duration.max(0.0) * bps / 8.0).round() as u64,
            None => estimate_item_bytes(
                item,
                item.source_duration,
                plan.quality,
                plan.scale,
                reencodes,
            ),
        };
        estimated_bytes = estimated_bytes.saturating_add(bytes);
    }

    let required_bytes = ((estimated_bytes as f64) * SPACE_MARGIN).ceil() as u64;

    if items.is_empty() {
        checks.push(CheckItem {
            level: CheckLevel::Error,
            message: tr!("checklist.no_items").into(),
        });
    } else {
        checks.push(CheckItem {
            level: CheckLevel::Ok,
            message: trf!("checklist.ready_count", count = items.len()),
        });
    }

    if missing_count > 0 {
        checks.push(CheckItem {
            level: CheckLevel::Error,
            message: trf!("checklist.missing_source", count = missing_count),
        });
    }

    if plan.dir.exists() && !plan.dir.is_dir() {
        checks.push(CheckItem {
            level: CheckLevel::Error,
            message: tr!("checklist.output_not_folder").into(),
        });
    } else if plan.dir.exists() {
        checks.push(CheckItem {
            level: CheckLevel::Ok,
            message: tr!("checklist.output_folder_ok").into(),
        });
    } else {
        checks.push(CheckItem {
            level: CheckLevel::Warning,
            message: tr!("checklist.output_folder_missing").into(),
        });
    }

    if let Some(err) = &plan.watermark_error {
        checks.push(CheckItem {
            level: CheckLevel::Error,
            message: err.clone(),
        });
    }

    if let Some(err) = &plan.intro_error {
        checks.push(CheckItem {
            level: CheckLevel::Error,
            message: err.clone(),
        });
    }

    if duplicate_count > 0 {
        checks.push(CheckItem {
            level: CheckLevel::Warning,
            message: trf!("checklist.duplicate_names", count = duplicate_count),
        });
    }

    if existing_count > 0 {
        checks.push(CheckItem {
            level: CheckLevel::Warning,
            message: trf!("checklist.existing_files", count = existing_count),
        });
    }

    if plan.quality.is_copy() && reencodes {
        checks.push(CheckItem {
            level: CheckLevel::Warning,
            message: tr!("checklist.will_reencode").into(),
        });
    }

    match plan.free_bytes {
        Some(free) if free < required_bytes => checks.push(CheckItem {
            level: CheckLevel::Error,
            message: trf!(
                "checklist.low_space_error",
                free = format_bytes(free),
                required = format_bytes(required_bytes)
            ),
        }),
        Some(free) if free < required_bytes.saturating_mul(5) / 4 => checks.push(CheckItem {
            level: CheckLevel::Warning,
            message: trf!(
                "checklist.low_space_warning",
                free = format_bytes(free),
                required = format_bytes(required_bytes)
            ),
        }),
        Some(free) => checks.push(CheckItem {
            level: CheckLevel::Ok,
            message: trf!("checklist.space_ok", free = format_bytes(free)),
        }),
        None => checks.push(CheckItem {
            level: CheckLevel::Warning,
            message: tr!("checklist.space_unknown").into(),
        }),
    }

    Checklist {
        item_count: items.len(),
        total_duration,
        estimated_bytes,
        required_bytes,
        free_bytes: plan.free_bytes,
        items,
        checks,
    }
}

/// Human-readable binary size (e.g. `42.5 MB`, `1.2 GB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Available free space on the filesystem containing `dir`, using only safe Rust.
pub fn free_disk_space(dir: &Path) -> Option<u64> {
    let mut existing = dir;
    while !existing.exists() {
        existing = existing.parent()?;
    }
    #[cfg(unix)]
    {
        let out = crate::proc::command("df")
            .args(["-Pk"])
            .arg(existing)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().nth(1)?;
        let cols: Vec<&str> = line.split_whitespace().collect();
        let kb: u64 = cols.get(3)?.parse().ok()?;
        Some(kb.saturating_mul(1024))
    }
    #[cfg(windows)]
    {
        let text = existing.to_string_lossy();
        let drive = text.chars().next()?.to_ascii_uppercase();
        if !drive.is_ascii_alphabetic() {
            return None;
        }
        let script = format!("(Get-PSDrive -Name '{drive}').Free");
        let out = crate::proc::command("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(name: &str, duration: f64, bytes: u64) -> PlannedItem {
        PlannedItem {
            source: None,
            output_name: name.into(),
            duration,
            source_duration: Some(duration),
            source_size: Some((1920, 1080)),
            source_bytes: Some(bytes),
            duplicate_in_batch: false,
            exists_on_disk: false,
            missing_source: false,
        }
    }

    #[test]
    fn detects_duplicate_names_and_low_space() {
        let dir = std::env::temp_dir().join(format!("cutlet-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plan = ExportPlan {
            items: vec![
                sample_item("clip", 60.0, 50 * 1024 * 1024),
                sample_item("clip", 60.0, 50 * 1024 * 1024),
            ],
            dir: dir.clone(),
            format: OutputFormat::Mp4,
            quality: Quality::FastCopy,
            scale: ScaleSize::Original,
            rotation: Rotation::None,
            watermark_enabled: false,
            watermark_error: None,
            intro_enabled: false,
            intro_error: None,
            free_bytes: Some(10 * 1024 * 1024),
            bitrate_bps: None,
        };
        let list = build_checklist(&plan);
        assert!(list.items[1].duplicate_in_batch);
        assert!(list.has_errors());
        assert_eq!(list.item_count, 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A missing output folder is not an error; the export creates it.
    #[test]
    fn warns_when_the_output_folder_does_not_exist() {
        let dir = std::env::temp_dir().join(format!("cutlet-newdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plan = ExportPlan {
            items: vec![sample_item("clip", 10.0, 1024 * 1024)],
            dir: dir.clone(),
            format: OutputFormat::Mp4,
            quality: Quality::Balanced,
            scale: ScaleSize::Original,
            rotation: Rotation::None,
            watermark_enabled: false,
            watermark_error: None,
            intro_enabled: false,
            intro_error: None,
            free_bytes: Some(500 * 1024 * 1024),
            bitrate_bps: None,
        };
        let list = build_checklist(&plan);
        assert!(!list.has_errors());
        assert!(list.checks.iter().any(|c| c.level == CheckLevel::Warning));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_existing_file_on_disk() {
        let dir = std::env::temp_dir().join(format!("cutlet-exist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("taken.mp4"), b"abc").unwrap();
        let plan = ExportPlan {
            items: vec![sample_item("taken", 10.0, 1024 * 1024)],
            dir: dir.clone(),
            format: OutputFormat::Mp4,
            quality: Quality::Balanced,
            scale: ScaleSize::P720,
            rotation: Rotation::None,
            watermark_enabled: false,
            watermark_error: None,
            intro_enabled: false,
            intro_error: None,
            free_bytes: Some(500 * 1024 * 1024),
            bitrate_bps: None,
        };
        let list = build_checklist(&plan);
        assert!(list.items[0].exists_on_disk);
        assert!(!list.has_errors());
        assert!(list.checks.iter().any(|c| c.level == CheckLevel::Warning));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn formats_binary_sizes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GB");
    }
}
