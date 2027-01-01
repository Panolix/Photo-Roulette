//! Small, human-readable settings stored next to the app's platform config.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::deck::Round;

const DEFAULT_VOLUME: f32 = 0.85;
const MAX_RECENT_FOLDERS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaFilter {
    #[default]
    All,
    Photos,
    Videos,
}

impl MediaFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Photos => "Photos",
            Self::Videos => "Videos",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub last_folder: Option<PathBuf>,
    pub last_folders: Vec<PathBuf>,
    pub recent_folders: Vec<PathBuf>,
    pub volume: f32,
    pub show_filenames: bool,
    pub show_subfolder: bool,
    pub ambient_glow: bool,
    pub ffmpeg_path: Option<PathBuf>,
    pub media_filter: MediaFilter,
    pub auto_deal_secs: Option<u64>,
    pub dramatic_suspense: bool,
    pub loop_videos: bool,
    pub resume_round: bool,
    pub reduce_motion: bool,
    pub window_size: Option<[f32; 2]>,
    pub window_pos: Option<[f32; 2]>,
    pub window_maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            last_folder: None,
            last_folders: Vec::new(),
            recent_folders: Vec::new(),
            volume: DEFAULT_VOLUME,
            show_filenames: false,
            show_subfolder: false,
            ambient_glow: true,
            ffmpeg_path: None,
            media_filter: MediaFilter::All,
            auto_deal_secs: None,
            dramatic_suspense: true,
            loop_videos: false,
            resume_round: true,
            reduce_motion: false,
            window_size: None,
            window_pos: None,
            window_maximized: false,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let Some(path) = config_path("settings.json") else {
            return Self::default();
        };
        let Ok(bytes) = fs::read(&path) else {
            return Self::default();
        };
        let settings: Self = serde_json::from_slice(&bytes).unwrap_or_default();
        settings.normalized()
    }

    pub fn normalized(mut self) -> Self {
        self.volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_VOLUME
        };
        self.auto_deal_secs = self.auto_deal_secs.filter(|secs| *secs > 0 && *secs <= 300);
        self.window_size = self.window_size.filter(|[w, h]| {
            w.is_finite()
                && h.is_finite()
                && *w >= 400.0
                && *h >= 300.0
                && *w <= 10_000.0
                && *h <= 10_000.0
        });
        self.window_pos = self.window_pos.filter(|[x, y]| {
            x.is_finite()
                && y.is_finite()
                && *x > -10_000.0
                && *y > -10_000.0
                && *x < 20_000.0
                && *y < 20_000.0
        });
        self.recent_folders.truncate(MAX_RECENT_FOLDERS);
        self
    }

    pub fn record_recent_folder(&mut self, folder: PathBuf) {
        self.last_folder = Some(folder.clone());
        self.recent_folders.retain(|existing| existing != &folder);
        self.recent_folders.insert(0, folder);
        self.recent_folders.truncate(MAX_RECENT_FOLDERS);
    }

    pub fn save(&self) {
        let Some(path) = config_path("settings.json") else {
            return;
        };
        let Ok(json) = serde_json::to_vec_pretty(self) else {
            return;
        };
        atomic_write(&path, &json);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedRound {
    pub folder: PathBuf,
    #[serde(default)]
    pub folders: Vec<PathBuf>,
    pub media_filter: MediaFilter,
    pub last_shown: Option<PathBuf>,
    pub round: Round,
}

impl SavedRound {
    pub fn resolved_folders(&self) -> Vec<PathBuf> {
        let mut folders = if self.folders.is_empty() {
            vec![self.folder.clone()]
        } else {
            self.folders.clone()
        };
        for folder in &mut folders {
            if let Ok(canonical) = fs::canonicalize(&*folder) {
                *folder = canonical;
            }
        }
        folders.sort();
        folders.dedup();
        folders
    }
    pub fn load() -> Option<Self> {
        let path = config_path("session.json")?;
        let bytes = fs::read(path).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn save(&self) {
        let Some(path) = config_path("session.json") else {
            return;
        };
        let Ok(json) = serde_json::to_vec(self) else {
            return;
        };
        atomic_write(&path, &json);
    }

    pub fn clear() {
        if let Some(path) = config_path("session.json") {
            let _ = fs::remove_file(path);
        }
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, path).is_err() {
        // On Windows `rename` fails if the destination already exists.
        let _ = fs::remove_file(path);
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }
}

fn config_path(file_name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library/Application Support/com.panolix.photoroulette")
                .join(file_name),
        )
    }

    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
        Some(PathBuf::from(base).join("PhotoRoulette").join(file_name))
    }

    #[cfg(target_os = "linux")]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(base.join("photo-roulette").join(file_name))
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = file_name;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{MediaFilter, Settings};
    use std::path::PathBuf;

    #[test]
    fn settings_round_trip() {
        let settings = Settings {
            last_folder: Some("/photos/cringe".into()),
            last_folders: vec!["/photos/cringe".into(), "/photos/vacation".into()],
            recent_folders: vec!["/photos/cringe".into()],
            volume: 0.42,
            show_filenames: true,
            show_subfolder: true,
            ambient_glow: false,
            ffmpeg_path: Some("/opt/homebrew/bin/ffmpeg".into()),
            media_filter: MediaFilter::Videos,
            auto_deal_secs: Some(10),
            dramatic_suspense: false,
            loop_videos: true,
            resume_round: true,
            reduce_motion: true,
            window_size: Some([1200.0, 900.0]),
            window_pos: Some([100.0, 80.0]),
            window_maximized: false,
        };
        let json = serde_json::to_string(&settings).expect("serialize settings");
        let restored: Settings = serde_json::from_str(&json).expect("deserialize settings");

        assert_eq!(restored.last_folder, settings.last_folder);
        assert_eq!(restored.last_folders, settings.last_folders);
        assert!((restored.volume - settings.volume).abs() < f32::EPSILON);
        assert!(restored.show_filenames);
        assert!(restored.show_subfolder);
        assert!(!restored.ambient_glow);
        assert_eq!(restored.ffmpeg_path, settings.ffmpeg_path);
        assert_eq!(restored.media_filter, MediaFilter::Videos);
        assert_eq!(restored.auto_deal_secs, Some(10));
        assert!(!restored.dramatic_suspense);
        assert!(restored.loop_videos);
        assert!(restored.reduce_motion);
        assert_eq!(restored.window_size, Some([1200.0, 900.0]));
    }

    #[test]
    fn missing_fields_and_clamping_use_safe_defaults() {
        let parsed: Settings = serde_json::from_str("{\"volume\": 2.0}").expect("parse");
        let restored = parsed.normalized();
        assert_eq!(restored.volume, 1.0);
        assert!(!restored.show_filenames);
        assert!(restored.ambient_glow);
        assert!(restored.last_folders.is_empty());
        assert_eq!(restored.last_folder, None);
        assert_eq!(restored.media_filter, MediaFilter::All);
        assert!(restored.dramatic_suspense);
        assert!(restored.resume_round);
        assert!(!restored.reduce_motion);

        let negative = Settings {
            volume: -0.5,
            window_size: Some([50.0, 50.0]),
            ..Settings::default()
        }
        .normalized();
        assert_eq!(negative.volume, 0.0);
        assert_eq!(negative.window_size, None);

        let nan = Settings {
            volume: f32::NAN,
            ..Settings::default()
        }
        .normalized();
        assert!((nan.volume - 0.85).abs() < f32::EPSILON);
    }

    #[test]
    fn recent_folders_deduplicate_and_cap() {
        let mut settings = Settings::default();
        for i in 0..12 {
            settings.record_recent_folder(PathBuf::from(format!("/photos/{i}")));
        }
        assert_eq!(settings.recent_folders.len(), 8);
        assert_eq!(settings.recent_folders[0], PathBuf::from("/photos/11"));

        settings.record_recent_folder(PathBuf::from("/photos/8"));
        assert_eq!(settings.recent_folders.len(), 8);
        assert_eq!(settings.recent_folders[0], PathBuf::from("/photos/8"));
        assert_eq!(settings.last_folder, Some(PathBuf::from("/photos/8")));
    }
}
