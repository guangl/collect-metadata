use serde_json::{Value, json};

use super::{Outcome, ScrapePersistence, ScrapeRun};
use crate::{
    Collector, LookupResponse,
    collect::Source,
    providers::media::emby::{
        EPISODE_QUERY_PREFIX, Emby, credit_role, has_provider_id, is_item_id, missing_people,
        record_people,
    },
};

impl<P: ScrapePersistence> ScrapeRun<'_, P> {
    async fn reread_item(&self, id: &str, item_type: &str) -> Result<Source, String> {
        self.emby
            .automatic_item(&self.collector.client, id, item_type)
            .await?
            .ok_or_else(|| "Emby 条目在写入期间已消失。".into())
    }

    pub(super) async fn enrich(
        &self,
        result: &mut LookupResponse,
        item_type: &str,
        server_id: Option<String>,
    ) -> Result<Option<Outcome>, String> {
        let (collector, emby, event) = (self.collector, self.emby, self.event);
        self.persistence.ensure_available().await?;
        if event.backfill && !has_verified_source(&result.record) {
            return Ok(Some(Outcome::NoVerifiedSource));
        }
        let data = crate::output::emby_source(&result.record).ok_or("缺少 Emby 文件关联。")?;
        let item = &data["item"];
        let mut people = Vec::new();
        if missing_people(item) {
            people = record_people(&result.record);
            if people.is_empty() && event.item_type == "Episode" {
                people = collector.verified_episode_people(emby, item).await;
            }
        }
        let write = collector.automatic_write_lock(&event.id).await;
        emby.enrich_automatic_item(
            &collector.client,
            item,
            &result.record,
            &people,
            self.timezone,
            event.backfill,
        )
        .await?;
        let fresh = self.reread_item(&event.id, item_type).await?;
        let source = result.record["sources"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|source| source["provider"] == "Emby")
            .ok_or("缺少 Emby 文件关联。")?;
        source["data"]["item"] = fresh.data["item"].clone();
        // Sidecars use the metadata actually saved by Emby, including concurrent manual edits.
        let fields: &[(&str, &str)] = match event.item_type {
            "Episode" => &[("title", "Name"), ("sort_title", "SortName")],
            "Season" => &[("description", "Overview")],
            _ => &[],
        };
        for &(key, field) in fields {
            let actual = &fresh.data["item"][field];
            if result.record["fields"][key] != *actual {
                result.record["fields"][key] = actual.clone();
                result.record["field_sources"][key] = json!("Emby");
            }
        }
        let server = match server_id {
            Some(server) => server,
            None => emby.automatic_server_id(&collector.client).await?,
        };
        let document = catalog_document(&fresh.data["item"], &result.record);
        self.persistence
            .save_emby_item(&server, &event.id, &document)
            .await?;
        // A portrait can hash to the same write lock as its series.
        drop(write);
        if event.item_type == "Series" {
            fill_cast_portraits(collector, emby, &document, &result.record).await;
        }
        Ok(event.backfill.then_some(Outcome::Enriched))
    }

    pub(super) async fn sync_mapped_episode(
        &self,
        server: &str,
        item: &Value,
        bangumi_id: Option<u32>,
    ) -> Result<Outcome, String> {
        let (collector, emby) = (self.collector, self.emby);
        let item_id = item["Id"].as_str().ok_or("Emby 条目缺少 ID。")?;
        let _write = collector.automatic_write_lock(item_id).await;
        let fresh;
        let item = if !has_provider_id(item, "Bangumi")
            && let Some(id) = bangumi_id
        {
            if emby
                .fill_episode_bangumi_id(&collector.client, item, id)
                .await?
            {
                eprintln!(
                    "Automatic scrape Episode {item_id} filled Bangumi ID {id} from PostgreSQL."
                );
            }
            fresh = self.reread_item(item_id, "Episode").await?;
            &fresh.data["item"]
        } else {
            item
        };
        let refreshed;
        let item = if self.central {
            let home = self.reread_item(item_id, "Episode").await?;
            let query = format!("{EPISODE_QUERY_PREFIX}{item_id}");
            let result = collector
                .existing_automatic_episode(emby, home, &query, item_id, true, self.timezone)
                .await?;
            let data = crate::output::emby_source(&result.record).ok_or("缺少 Emby 文件关联。")?;
            let people = record_people(&result.record);
            if has_verified_source(&result.record) {
                emby.enrich_automatic_item(
                    &collector.client,
                    &data["item"],
                    &result.record,
                    &people,
                    self.timezone,
                    true,
                )
                .await?;
            }
            refreshed = self.reread_item(item_id, "Episode").await?;
            &refreshed.data["item"]
        } else {
            item
        };
        self.persistence
            .save_emby_item(server, item_id, item)
            .await?;
        Ok(if self.central {
            Outcome::Enriched
        } else {
            Outcome::Skipped
        })
    }
}

fn has_verified_source(record: &Value) -> bool {
    record["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|source| {
            source["provider"] != "Emby"
                && matches!(source["status"].as_str(), Some("ok" | "partial"))
        })
}

fn catalog_document(item: &Value, record: &Value) -> Value {
    let catalog = [
        "official_url",
        "trailer_url",
        "videos",
        "network",
        "original_languages",
        "description_original",
    ]
    .into_iter()
    .filter_map(|key| Some((key.to_owned(), record["fields"].get(key)?.clone())))
    .collect::<serde_json::Map<_, _>>();
    let mut document = item.clone();
    if !catalog.is_empty() {
        document["_collect_metadata"]["catalog"] = Value::Object(catalog);
    }
    document
}

pub(super) async fn fill_cast_portraits(
    collector: &Collector,
    emby: &Emby,
    item: &Value,
    record: &Value,
) {
    let portraits: Vec<_> = crate::output::collected_portraits(record).collect();
    for person in item["People"].as_array().into_iter().flatten() {
        let Some(id) = person["Id"].as_str().filter(|id| is_item_id(id)) else {
            continue;
        };
        let Some(name) = person["Name"].as_str() else {
            continue;
        };
        if person["PrimaryImageTag"].is_string() {
            continue;
        }
        let role = credit_role(item, person);
        let mut sources = portraits.iter().filter(|(source_role, _, source_name)| {
            source_name == name
                && (*source_role == role
                    || matches!(
                        (*source_role, role),
                        ("actor", "voice") | ("voice", "actor")
                    ))
        });
        let Some((_, url, _)) = sources.next() else {
            continue;
        };
        if sources.any(|(_, other, _)| other.host_str() == url.host_str() && other != url) {
            continue;
        }
        let _write = collector.automatic_write_lock(id).await;
        if let Err(error) = emby
            .fill_collected_portrait(&collector.client, id, name, url)
            .await
        {
            eprintln!("Emby person {id}: {error}");
        }
    }
}
