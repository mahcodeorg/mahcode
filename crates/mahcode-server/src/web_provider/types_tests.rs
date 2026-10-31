use super::types::{CrawlRequest, FetchRequest, SearchRequest};

#[test]
fn search_limit_is_sent_using_donsetch_max_results_argument() {
    let arguments = SearchRequest {
        query: "Go best practices".into(),
        limit: Some(7),
        cursor: None,
    }
    .into_arguments();

    assert_eq!(arguments["query"], "Go best practices");
    assert_eq!(arguments["max_results"], 7);
    assert!(arguments.get("limit").is_none());
}

#[test]
fn unsupported_generic_search_and_fetch_cursors_are_not_forwarded() {
    let search = SearchRequest {
        query: "query".into(),
        limit: Some(4),
        cursor: Some("unused-search-cursor".into()),
    }
    .into_arguments();
    let fetch = FetchRequest {
        url: "https://example.test".into(),
        cursor: Some("unused-fetch-cursor".into()),
        offset: Some(20),
        max_chars: Some(1000),
    }
    .into_arguments();

    assert!(search.get("cursor").is_none());
    assert!(fetch.get("cursor").is_none());
    assert_eq!(fetch["offset"], 20);
}

#[test]
fn crawl_continuation_uses_resume_without_resending_url() {
    let arguments = CrawlRequest {
        url: "https://ignored.example".into(),
        max_pages: Some(5),
        cursor: Some("continuation-token".into()),
    }
    .into_arguments();

    assert_eq!(arguments["resume"], "continuation-token");
    assert_eq!(arguments["max_pages"], 5);
    assert!(arguments.get("url").is_none());
    assert!(arguments.get("cursor").is_none());
}

#[test]
fn first_crawl_uses_url_instead_of_resume() {
    let arguments = CrawlRequest {
        url: "https://example.test".into(),
        max_pages: Some(3),
        cursor: None,
    }
    .into_arguments();

    assert_eq!(arguments["url"], "https://example.test");
    assert!(arguments.get("resume").is_none());
}
