mod app_error;
mod batch;
mod collect;
pub mod diagnostics;
mod output;
mod providers;
mod storage;

pub use app_error::{AppError, ErrorCode};
pub use collect::{
    BangumiSettings, BangumiStatus, Collector, EmbyEpisodeOverview, LanguageSettings, LanguageSettingsView,
    LookupResponse, TmdbSettings, TmdbStatus,
};
pub use output::{OutputOptions, OutputReport, OutputSettings, OutputSettingsView};
pub use providers::media::emby::{
    EmbyCredit, EmbyInput, EmbyLibrary, EmbyLibraryPreview, EmbyPreviewImage, EmbySeriesPreview,
    EmbySettings, EmbySettingsView, EmbyWorkPreview, ScrapeSourceLink,
};
pub use providers::media::{MediaKind, MediaProvider, SearchResult};
pub use storage::HistoryItem;

pub use batch::{
    AiBatchInput, BatchAction, BatchItemInput, BatchRow, BatchSummary, BatchView, CandidateChoice,
    EmbyOverwriteInput, EmbyScrapeScope, EmbyScrapeTarget, EmbySelectionInput, FolderBatchResult,
    FolderPreview, FolderSelection, FolderWorkPreview, MAX_FOLDER_FILES, WritebackPreview,
    preview_folder,
};
#[cfg(feature = "local-folder")]
pub use batch::{FolderWorkResult, preview_native_open_folder, scan_folder_paths, scan_native_folder};
#[cfg(feature = "web")]
pub use batch::{AutoScrape, browse_mounted_folders, scan_mounted_folder};

#[cfg(feature = "local-folder")]
#[path = "desktop/folder_browser.rs"]
pub mod folder_browser;
