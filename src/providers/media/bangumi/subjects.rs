use std::collections::HashSet;

use reqwest::{Client, Url};
use serde_json::{Value, json};

use super::episodes::{episode_fields, episode_minutes};
use super::{Bangumi, NAME, text};
use crate::{
    collect::{Fields, Source},
    providers::{
        Failure, field_map,
        media::{Candidate, MediaKind, MediaProvider, year},
    },
};

impl Bangumi {
    pub(crate) async fn search(
        &self,
        client: &Client,
        kind: MediaKind,
        query: &str,
    ) -> Result<Vec<Candidate>, Failure> {
        let body = json!({ "keyword": query, "filter": { "type": [2, 6] } });
        let result = self
            .api(client, "search/subjects?limit=12", Some(&body))
            .await?;
        let hits = result["data"]
            .as_array()
            .ok_or_else(Failure::format_changed)?;
        Ok(hits
            .iter()
            .filter(|hit| matches_kind(hit, kind))
            .filter_map(candidate)
            .collect())
    }

    pub(in crate::providers::media) async fn search_id(
        &self,
        client: &Client,
        kind: MediaKind,
        id: u32,
    ) -> Result<Vec<Candidate>, Failure> {
        let subject = self.subject(client, id).await?;
        if !supports_kind(&subject, kind) {
            return Err(wrong_kind());
        }
        candidate(&subject)
            .map(|candidate| vec![candidate])
            .ok_or_else(Failure::format_changed)
    }

    async fn people(&self, client: &Client, id: u32, section: &str) -> Result<Value, Failure> {
        let people = self
            .api(client, &format!("subjects/{id}/{section}"), None)
            .await?;
        people
            .is_array()
            .then_some(people)
            .ok_or_else(Failure::format_changed)
    }

    pub(crate) async fn details(&self, client: &Client, kind: MediaKind, id: u32) -> Source {
        let page = Url::parse(&format!("https://bgm.tv/subject/{id}")).unwrap();
        let subject = match self.subject(client, id).await {
            Ok(subject) if supports_kind(&subject, kind) => subject,
            Ok(_) => return Source::failure(NAME, &page, wrong_kind()),
            Err(error) => return Source::failure(NAME, &page, error),
        };
        let (persons, characters, (episodes, complete)) = tokio::join!(
            self.people(client, id, "persons"),
            self.people(client, id, "characters"),
            self.episodes(client, id, kind),
        );
        let mut missing = Vec::new();
        if persons.is_err() {
            missing.push("幕后人员");
        }
        if characters.is_err() {
            missing.push("角色与配音");
        }
        if !complete {
            missing.push("分集");
        }
        let data = json!({
            "subject": subject.as_ref(),
            "persons": persons.unwrap_or_default(),
            "characters": characters.unwrap_or_default(),
            "episodes": episodes,
        });
        let mut source = Source::found(NAME, &page, fields(&data, kind, id), data);
        if !missing.is_empty() {
            source.status = "partial";
            source.note = Some(format!(
                "已取得作品资料，部分{}资料未能读取。",
                missing.join("、")
            ));
        }
        source
    }
}

fn wrong_kind() -> Failure {
    Failure::Unavailable("条目类型与所选类别不一致。".into())
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn infobox<'a>(subject: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    list(&subject["infobox"])
        .filter(move |entry| entry["key"] == key)
        .flat_map(|entry| {
            let value = &entry["value"];
            text(value)
                .into_iter()
                .chain(list(value).filter_map(|entry| text(&entry["v"])))
        })
}

pub(super) fn matches_kind(subject: &Value, kind: MediaKind) -> bool {
    match (subject["type"].as_u64(), subject["platform"].as_str()) {
        (Some(2 | 6), Some("剧场版" | "电影" | "Movie")) => kind == MediaKind::Movie,
        (Some(2), Some("TV" | "OVA" | "OAD" | "WEB"))
        | (Some(6), Some("日剧" | "欧美剧" | "华语剧" | "电视剧" | "综艺")) => {
            kind == MediaKind::Series
        }
        _ => false,
    }
}

pub(super) fn image(value: &Value, sizes: &[&str]) -> Option<String> {
    sizes.iter().find_map(|&size| {
        let url = Url::parse(text(&value[size])?).ok()?;
        (url.scheme() == "https"
            && url.host_str() == Some("lain.bgm.tv")
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none()
            && (url.path().starts_with("/pic/") || url.path().starts_with("/r/")))
        .then(|| url.to_string())
    })
}

fn supports_kind(subject: &Value, kind: MediaKind) -> bool {
    matches_kind(subject, kind)
        || (kind != MediaKind::Av
            && matches!(subject["type"].as_u64(), Some(2 | 6))
            && subject["platform"] == "其他")
}

fn candidate(subject: &Value) -> Option<Candidate> {
    let id = u32::try_from(subject["id"].as_u64()?)
        .ok()
        .filter(|&id| id > 0)?;
    let title = text(&subject["name_cn"]).or_else(|| text(&subject["name"]))?;
    let match_titles = ["name_cn", "name"]
        .into_iter()
        .filter_map(|key| text(&subject[key]))
        .chain(infobox(subject, "别名"))
        .map(str::to_owned)
        .collect();
    Some(Candidate {
        provider: MediaProvider::Bangumi,
        id: id.to_string(),
        title: title.to_owned(),
        match_titles,
        year: text(&subject["date"]).and_then(year),
        original_languages: original_languages(subject),
        cover_url: image(&subject["images"], &["small", "common", "large"]),
        tvmaze_id: None,
        tmdb_id: None,
        bangumi_id: Some(id),
    })
}

pub(crate) fn is_cast(relation: &str) -> bool {
    matches!(relation, "主演" | "演员" | "配角")
}

fn language(value: &str) -> Option<&'static str> {
    Some(match value.trim() {
        "日语" | "日語" | "日本語" => "ja",
        "英语" | "英語" => "en",
        "汉语" | "漢語" | "中文" => "zh",
        "汉语普通话" | "普通话" | "普通話" | "国语" | "國語" => "cmn",
        "粤语" | "粵語" | "广东话" | "廣東話" => "yue",
        "韩语" | "韓語" | "朝鲜语" | "朝鮮語" => "ko",
        "法语" | "法語" => "fr",
        "德语" | "德語" => "de",
        "俄语" | "俄語" => "ru",
        "西班牙语" | "西班牙語" => "es",
        "意大利语" | "義大利語" => "it",
        "泰语" | "泰語" => "th",
        _ => return None,
    })
}

fn original_languages(subject: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    infobox(subject, "语言")
        .flat_map(|value| value.split(['、', '/', '／', '，', ',']))
        .filter_map(language)
        .filter(|code| seen.insert(*code))
        .map(str::to_owned)
        .collect()
}

fn fields(data: &Value, kind: MediaKind, id: u32) -> Fields {
    let subject = &data["subject"];
    let animation = subject["type"] == 2;
    let distinct = |names: Vec<&str>| {
        let mut seen = HashSet::new();
        json!(
            names
                .into_iter()
                .filter(|name| seen.insert(*name))
                .collect::<Vec<_>>()
        )
    };
    let staff = |roles: &[&str]| {
        distinct(
            list(&data["persons"])
                .filter(|person| {
                    text(&person["relation"]).is_some_and(|role| roles.contains(&role))
                })
                .filter_map(|person| text(&person["name"]))
                .collect(),
        )
    };
    let cast = list(&data["persons"])
        .filter(|person| !animation && text(&person["relation"]).is_some_and(is_cast));
    let actors = distinct(
        list(&data["characters"])
            .flat_map(|character| list(&character["actors"]))
            .chain(cast)
            .filter_map(|person| text(&person["name"]))
            .collect(),
    );
    let title_original = text(&subject["name"]);
    let title = text(&subject["name_cn"]).or(title_original);
    let episodes = if kind == MediaKind::Series {
        list(&data["episodes"])
            .filter_map(episode_fields)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let duration_key = if kind == MediaKind::Movie {
        "片长"
    } else {
        "单集片长"
    };
    let runtime = infobox(subject, duration_key)
        .find_map(|value| {
            value
                .trim_end_matches("分钟")
                .trim_end_matches("分")
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|&n| n > 0)
        })
        .or_else(|| {
            (kind == MediaKind::Movie)
                .then(|| list(&data["episodes"]).find_map(episode_minutes))
                .flatten()
        });
    let tags = list(&subject["tags"])
        .filter_map(|tag| text(&tag["name"]))
        .take(12)
        .collect::<Vec<_>>();
    let rating = subject["rating"]["score"]
        .as_f64()
        .filter(|&score| score > 0.0)
        .map(|score| json!({"value": score, "scale": 10, "count": subject["rating"]["total"]}));

    field_map([
        ("bangumi_id", json!(id.to_string())),
        ("title", json!(title)),
        ("title_original", json!(title_original)),
        ("original_languages", json!(original_languages(subject))),
        ("description", json!(text(&subject["summary"]))),
        ("release_date", json!(text(&subject["date"]))),
        ("runtime_minutes", json!(runtime)),
        (
            "episode_count",
            json!(
                subject["eps"]
                    .as_u64()
                    .filter(|&count| count > 0 && kind == MediaKind::Series)
            ),
        ),
        ("episodes", json!(episodes)),
        ("rating", json!(rating)),
        ("tags", json!(tags)),
        ("network", json!(infobox(subject, "播放电视台").next())),
        (
            "official_url",
            json!(infobox(subject, "官方网站").find(|url| {
                Url::parse(url).is_ok_and(|url| {
                    matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
                })
            })),
        ),
        ("directors", staff(&["导演", "监督"])),
        ("writers", staff(&["脚本", "编剧", "系列构成"])),
        ("producers", staff(&["制片人", "执行制片人"])),
        ("studio", staff(&["动画制作", "制作", "承制方/摄制"])),
        (if animation { "voice_actors" } else { "cast" }, actors),
        (
            "cover_url",
            json!(image(&subject["images"], &["large", "medium", "common"])),
        ),
    ])
}
