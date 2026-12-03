use super::*;

#[tokio::test]
async fn mapped_episode_validates_archive_and_falls_back_to_the_live_season() {
    use axum::{
        Json, Router,
        extract::{Path, Query, State},
        routing::get,
    };
    use std::{
        collections::HashMap,
        sync::atomic::{AtomicUsize, Ordering},
    };

    let list_requests = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/episodes/{id}",
            get(|Path(id): Path<u64>| async move {
                // ID 99 has been moved to a different subject since the archive.
                let subject = if id == 101 { 11 } else { 90 };
                Json(json!({"id":id,"subject_id":subject,"sort":26,"type":0,
                "airdate":"2026-04-02","name_cn":"实时片名","desc":"实时简介"}))
            }),
        )
        .route(
            "/episodes",
            get(
                |State(requests): State<Arc<AtomicUsize>>,
                 Query(query): Query<HashMap<String, String>>| async move {
                    requests.fetch_add(1, Ordering::Relaxed);
                    let (id, subject, sort, title) = if query["subject_id"] == "11" {
                        (101, 11, 26, "上篇")
                    } else {
                        (202, 12, 27, "下篇")
                    };
                    Json(json!({"offset":0,"total":1,
                "data":[{"id":id,"subject_id":subject,"sort":sort,"type":0,"name_cn":title}]}))
                },
            ),
        )
        .with_state(Arc::clone(&list_requests));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_root = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let bangumi = Bangumi {
        api_root,
        ..Bangumi::default()
    };
    let client = Client::new();
    let mut archived = [
        json!({"id":101,"subject_id":11,"sort":26,"type":0,"airdate":"2026-04-02"}),
        json!({"id":202,"subject_id":12,"sort":27,"type":0}),
    ];
    let item = json!({"Type":"Episode","IndexNumber":1,"PremiereDate":"2026-04-01T16:00:00Z"});
    let source = bangumi
        .mapped_episode(
            &client,
            &[11, 12],
            &archived,
            &item,
            MappedAirdate::Legacy,
            "zh-CN",
        )
        .await
        .unwrap();
    assert_eq!(source.fields["description"], "实时简介");
    assert_eq!(list_requests.load(Ordering::Relaxed), 0);

    archived[1]["id"] = json!(99);
    let item = json!({"Type":"Episode","IndexNumber":2});
    let source = bangumi
        .mapped_episode(
            &client,
            &[11, 12],
            &archived,
            &item,
            MappedAirdate::Legacy,
            "zh-CN",
        )
        .await
        .unwrap();
    assert_eq!(source.fields["bangumi_id"], "202");
    assert_eq!(list_requests.load(Ordering::Relaxed), 2);
    server.abort();
}

#[test]
fn mapped_episode_uses_continuous_sort_across_cours_and_rejects_conflicts() {
    let episodes = vec![
        json!({"id":90,"sort":26,"ep":1,"airdate":"2020-07-08"}),
        json!({"id":91,"sort":27,"ep":2,"airdate":"2020-07-15"}),
        json!({"id":120,"sort":28,"ep":1,"airdate":"2021-01-06"}),
    ];
    let mut item = json!({"IndexNumber":3,"ParentIndexNumber":2});
    let legacy = MappedAirdate::Legacy;
    assert_eq!(
        mapped_episode_match(&episodes, &item, legacy).unwrap()["id"],
        120
    );
    assert!(mapped_episode_match(&episodes[1..], &item, legacy).is_none());
    assert!(
        mapped_episode_match(
            &[episodes[0].clone(), episodes[2].clone()],
            &json!({"IndexNumber":2}),
            legacy
        )
        .is_none()
    );
    item["ProviderIds"]["Bangumi"] = json!("90");
    assert!(mapped_episode_match(&episodes, &item, legacy).is_none());
    item["ProviderIds"]["Bangumi"] = json!("120");
    item["PremiereDate"] = json!("2020-07-08");
    assert!(mapped_episode_match(&episodes, &item, legacy).is_none());
    item["PremiereDate"] = json!("2021-01-05T16:00:00Z");
    assert!(mapped_episode_match(&episodes, &item, legacy).is_some());
    let local = MappedAirdate::Local(Some("2021-01-05".parse().unwrap()));
    assert!(mapped_episode_match(&episodes, &item, local).is_none());
    let local = MappedAirdate::Local(Some("2021-01-06".parse().unwrap()));
    assert!(mapped_episode_match(&episodes, &item, local).is_some());
    item["IndexNumberEnd"] = json!(4);
    assert!(mapped_episode_match(&episodes, &item, local).is_none());
}
