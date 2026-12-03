use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use collect_metadata::{
    BangumiSettings, Collector, EmbySettings, LanguageSettings, OutputSettings, TmdbSettings,
    diagnostics::startup_step,
};

/// File-backed preferences shared by collectors created during this application's lifetime.
pub(super) struct AppSettings {
    tmdb: Arc<TmdbSettings>,
    bangumi: Arc<BangumiSettings>,
    pub(super) output: Arc<OutputSettings>,
    pub(super) emby: Arc<EmbySettings>,
    languages: Arc<LanguageSettings>,
    ai_file: PathBuf,
}

impl AppSettings {
    pub(super) fn load(
        tmdb_file: &Path,
        output_root: Option<PathBuf>,
        emby_root: Option<PathBuf>,
    ) -> Result<Self, String> {
        let tmdb = startup_step("tmdb_config", TmdbSettings::from_file(tmdb_file.to_owned()))?;
        let bangumi = startup_step(
            "bangumi_config",
            BangumiSettings::from_file(tmdb_file.with_file_name("bangumi-token")),
        )?;
        let output = startup_step(
            "output_config",
            OutputSettings::load(
                tmdb_file.with_file_name("output-settings.json"),
                output_root,
            ),
        )?
        .with_emby_root(emby_root);
        let emby = startup_step(
            "emby_config",
            EmbySettings::load(tmdb_file.with_file_name("emby-settings.json")),
        )?;
        let languages = startup_step(
            "language_config",
            LanguageSettings::load(Some(tmdb_file.with_file_name("metadata-languages.json"))),
        )?;
        Ok(Self {
            tmdb: Arc::new(tmdb),
            bangumi: Arc::new(bangumi),
            output: Arc::new(output),
            emby: Arc::new(emby),
            languages: Arc::new(languages),
            ai_file: tmdb_file.with_file_name("ai.json"),
        })
    }

    pub(super) fn collector_from_environment(
        &self,
        database_url: Option<String>,
    ) -> Result<Collector, String> {
        let collector = startup_step(
            "collector_config",
            Collector::from_environment(database_url),
        )?;
        startup_step("ai_config", self.configure(collector))
    }

    pub(super) fn configure(&self, collector: Collector) -> Result<Collector, String> {
        Ok(collector
            .with_ai_config_file(&self.ai_file)?
            .with_tmdb_settings(Arc::clone(&self.tmdb))
            .with_bangumi_settings(Arc::clone(&self.bangumi))
            .with_output_settings(Arc::clone(&self.output))
            .with_emby_settings(Arc::clone(&self.emby))
            .with_language_settings(Arc::clone(&self.languages)))
    }
}
