use reqwest::{Client, Url};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use super::{Bangumi, NAME, chinese_overview, id, text};
#[cfg(feature = "web")]
use crate::providers::{
    Failure,
    media::episode_title::{self, calendar_date},
};
use crate::{
    collect::Source,
    providers::{field_map, media::emby},
};

impl Bangumi {
    pub(crate) async fn emby_episode_overview(
        &self,
        client: &Client,
        emby: &emby::Emby,
        item: &Value,
    ) -> Option<Source> {
        let series_id = emby.series_provider_id(client, item, "Bangumi").await?;
        let episodes = self
            .complete_series_episodes(client, id(&series_id)?)
            .await?;
        let episode = matching_episode(&episodes, item)?;
        let description = text(&episode["desc"]).filter(|text| chinese_overview(text))?;
        let episode_id = episode["id"].as_u64().filter(|id| *id > 0)?;
        let page = Url::parse(&format!("https://bgm.tv/ep/{episode_id}")).ok()?;
        Some(Source::found(
            NAME,
            &page,
            field_map([("description", json!(description))]),
            json!({ "episode": episode, "overview_language": "zh" }),
        ))
    }

    #[cfg(feature = "web")]
    pub(crate) async fn automatic_episode(
        &self,
        client: &Client,
        subject: u32,
        item: &Value,
        language: &str,
    ) -> Option<Source> {
        let episodes = self.complete_series_episodes(client, subject).await?;
        let episode = automatic_episode_match(&episodes, item)?;
        automatic_episode_source(episode, item, language)
    }

    #[cfg(feature = "web")]
    pub(crate) async fn existing_episode(
        &self,
        client: &Client,
        item: &Value,
        language: &str,
    ) -> Result<Option<Source>, String> {
        let Some(id) = emby::provider_id(item, "Bangumi").and_then(id) else {
            return Ok(None);
        };
        match self.api(client, &format!("episodes/{id}"), None).await {
            Ok(episode) if episode["id"].as_u64() == Some(u64::from(id)) => {
                Ok(automatic_episode_source(&episode, item, language))
            }
            Ok(_) | Err(Failure::NotFound) => Ok(None),
            Err(error) => Err(format!("Bangumi：{}", error.description())),
        }
    }

    #[cfg(feature = "web")]
    pub(crate) async fn linked_episode(
        &self,
        client: &Client,
        subject: u32,
        item: &Value,
        tmdb: Option<&Source>,
        language: &str,
    ) -> Option<Source> {
        let episodes = self.complete_series_episodes(client, subject).await?;
        if let Some(tmdb) = tmdb
            && let Some(native) = tmdb.fields.get("title_original").and_then(Value::as_str)
            && let Some(date) = tmdb.fields.get("release_date").and_then(calendar_date)
        {
            let native = normalized_title(native);
            let mut hits = episodes.iter().filter(|episode| {
                episode["type"] == 0
                    && episode["subject_id"] == subject
                    && regular_episode_number(episode) == item["IndexNumber"].as_u64()
                    && text(&episode["name"]).is_some_and(|name| normalized_title(name) == native)
                    && calendar_date(&episode["airdate"])
                        .is_some_and(|airdate| (date - airdate).whole_days().abs() <= 1)
            });
            if let Some(episode) = hits.next().filter(|_| hits.next().is_none()) {
                return automatic_episode_source(episode, item, language);
            }
        }
        automatic_episode_match(&episodes, item)
            .and_then(|episode| automatic_episode_source(episode, item, language))
    }
}

pub(super) fn single_episode_number(item: &Value) -> Option<u64> {
    let number = item["IndexNumber"].as_u64().filter(|&number| number > 0)?;
    if item["IndexNumberEnd"]
        .as_u64()
        .is_some_and(|end| end > number)
    {
        return None;
    }
    Some(number)
}

fn matching_episode<'a>(episodes: &'a [Value], item: &Value) -> Option<&'a Value> {
    let number = single_episode_number(item)?;
    let season = item["ParentIndexNumber"]
        .as_u64()
        .filter(|&season| season > 0)?;
    let premiere = text(&item["PremiereDate"]).and_then(|date| date.get(..10));
    let titles = [&item["Name"], &item["OriginalTitle"]]
        .into_iter()
        .filter_map(text)
        .map(normalized_title)
        .filter(|title| !title.is_empty())
        .collect::<Vec<_>>();
    let mut matches = episodes.iter().filter(|episode| {
        if episode["type"] != 0 || regular_episode_number(episode) != Some(number) {
            return false;
        }
        match (premiere, text(&episode["airdate"])) {
            (Some(premiere), Some(airdate)) => premiere == airdate,
            _ => {
                season == 1
                    && [&episode["name_cn"], &episode["name"]]
                        .into_iter()
                        .filter_map(text)
                        .any(|name| titles.contains(&normalized_title(name)))
            }
        }
    });
    let matched = matches.next()?;
    matches.next().is_none().then_some(matched)
}

#[cfg(feature = "web")]
pub(super) fn automatic_episode_source(
    episode: &Value,
    item: &Value,
    language: &str,
) -> Option<Source> {
    let id = episode["id"].as_u64().filter(|id| *id > 0)?;
    let page = Url::parse(&format!("https://bgm.tv/ep/{id}")).ok()?;
    let native = episode_title::usable(&episode["name"], item);
    let chinese = episode_title::usable(&episode["name_cn"], item);
    let title = if language.starts_with("zh-") {
        chinese.or(native)
    } else {
        native.or(chinese)
    };
    Some(Source::found(
        NAME,
        &page,
        field_map([
            ("title", json!(title)),
            ("title_original", json!(native)),
            ("bangumi_id", json!(id.to_string())),
            ("description", episode["desc"].clone()),
            ("release_date", episode["airdate"].clone()),
            ("runtime_minutes", json!(episode_minutes(episode))),
        ]),
        json!({"episode":episode}),
    ))
}

#[cfg(feature = "web")]
fn automatic_episode_match<'a>(episodes: &'a [Value], item: &Value) -> Option<&'a Value> {
    let number = single_episode_number(item)?;
    if item["ParentIndexNumber"].as_u64()? == 0 {
        return None;
    }
    let expected_id = text(&item["ProviderIds"]["Bangumi"])
        .and_then(id)
        .map(u64::from);
    let premiere = calendar_date(&item["PremiereDate"]);
    let mut matches = episodes.iter().filter(|episode| {
        if episode["type"] != 0
            || !["ep", "sort"]
                .iter()
                .any(|key| episode[key].as_f64() == Some(number as f64))
        {
            return false;
        }
        let episode_id = episode["id"].as_u64();
        // Emby may store local midnight as the previous day in UTC.
        let date_matches = premiere
            .zip(calendar_date(&episode["airdate"]))
            .is_some_and(|(a, b)| (a - b).whole_days().abs() <= 1);
        if let Some(expected) = expected_id {
            episode_id == Some(expected)
                && (premiere.is_none() || episode["airdate"].is_null() || date_matches)
        } else {
            date_matches || (premiere.is_none() && item["ParentIndexNumber"] == 1)
        }
    });
    matches.next().filter(|_| matches.next().is_none())
}

pub(super) fn normalized_title(value: &str) -> String {
    value
        .nfkc()
        .filter(|value| value.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

// Matching requires a catalogued episode, even when its number is present.
fn regular_episode_number(episode: &Value) -> Option<u64> {
    episode["id"].as_u64()?;
    episode_number(episode, false).as_u64()
}

fn episode_number(episode: &Value, special: bool) -> Value {
    let number = if special {
        &episode["sort"]
    } else {
        episode
            .get("ep")
            .filter(|ep| ep.as_f64().is_some_and(|ep| ep > 0.0))
            .unwrap_or(&episode["sort"])
    };
    let number = number.as_f64().filter(|&number| number > 0.0);
    match number {
        Some(number) if number.fract() == 0.0 && number <= f64::from(u32::MAX) => {
            json!(number as u32)
        }
        _ => json!(number),
    }
}

pub(super) fn episode_fields(episode: &Value) -> Option<Value> {
    let id = episode["id"].as_u64()?;
    let special = match episode["type"].as_u64()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let title_cn = text(&episode["name_cn"]);
    let title = title_cn
        .or_else(|| text(&episode["name"]))
        .unwrap_or(if special {
            "特别篇"
        } else {
            "未命名分集"
        });
    let number = episode_number(episode, special);
    Some(json!({
        "id": id,
        "season": special.then_some(0),
        "number": number,
        "title": title,
        "title_cn": title_cn,
        "title_original": text(&episode["name"]),
        "description": text(&episode["desc"]),
        "date": text(&episode["airdate"]),
        "runtime_minutes": episode_minutes(episode),
        "url": format!("https://bgm.tv/ep/{id}"),
    }))
}

pub(super) fn episode_minutes(episode: &Value) -> Option<u64> {
    let seconds = episode["duration_seconds"].as_u64()?.checked_add(30)?;
    let minutes = seconds / 60;
    (minutes > 0).then_some(minutes)
}

#[cfg(all(test, feature = "web"))]
#[test]
fn automatic_episode_matches_date_and_catalog_number_without_crossing_seasons() {
    let episodes = vec![
        json!({"id":101,"type":0,"ep":7,"airdate":"2023-11-15"}),
        json!({"id":201,"type":0,"ep":7,"airdate":"2026-11-15"}),
        json!({"id":301,"type":1,"ep":7,"airdate":"2026-11-15"}),
    ];
    let mut item =
        json!({"IndexNumber":7,"ParentIndexNumber":2,"PremiereDate":"2026-11-14T16:00:00Z"});
    assert_eq!(
        automatic_episode_match(&episodes, &item).unwrap()["id"],
        201
    );
    item["PremiereDate"] = Value::Null;
    assert!(automatic_episode_match(&episodes, &item).is_none());
    item["ProviderIds"] = json!({"Bangumi":"201"});
    assert_eq!(
        automatic_episode_match(&episodes, &item).unwrap()["id"],
        201
    );
    item["IndexNumberEnd"] = json!(8);
    assert!(automatic_episode_match(&episodes, &item).is_none());
}

#[cfg(test)]
#[test]
fn matches_regular_episodes_by_number_and_date_or_first_season_title() {
    let episodes = vec![
        json!({"id":101,"type":0,"ep":9,"airdate":"2026-11-28","name_cn":"菲亚前往萨斯兰特"}),
        json!({"id":202,"type":1,"sort":9,"airdate":"2026-11-28","name_cn":"菲亚前往萨斯兰特"}),
    ];
    let mut emby = json!({
        "IndexNumber":9,"ParentIndexNumber":1,"PremiereDate":"2026-11-28T00:00:00Z",
        "Name":"菲亚，前往萨斯兰特"
    });
    assert_eq!(matching_episode(&episodes, &emby).unwrap()["id"], 101);
    emby["PremiereDate"] = json!("2026-11-27");
    assert!(matching_episode(&episodes, &emby).is_none());
    emby["PremiereDate"] = Value::Null;
    assert_eq!(matching_episode(&episodes, &emby).unwrap()["id"], 101);
    emby["IndexNumberEnd"] = json!(10);
    assert!(matching_episode(&episodes, &emby).is_none());
}
