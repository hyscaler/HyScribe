// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The default install at `home`, with `options` set and its rules rebuilt.
async fn site(home: &str, options: &[(&str, &str)]) -> Arc<Site> {
    let site = crate::tests::site_at(Some(home), None).await;
    let mut site = Arc::into_inner(site).unwrap();
    std::sync::Arc::make_mut(&mut site.options)
        .insert("permalink_structure".into(), b"/%postname%/".to_vec());
    for (name, value) in options {
        std::sync::Arc::make_mut(&mut site.options)
            .insert((*name).into(), value.as_bytes().to_vec());
    }
    site.build_rewriter();
    Arc::new(site)
}

/// The ID the URL names, the post's for one found.
async fn named(site: &Arc<Site>, url: &str) -> Option<u64> {
    let named = url_to_postid(site, url).await.unwrap();
    named.map(|named| match named {
        Named::Id(id) => id,
        Named::Post(post) => post.id,
    })
}

#[test]
fn an_id_argument_is_its_number() {
    assert_eq!(id_arg("http://a.test/?p=12"), Some(12));
    assert_eq!(id_arg("/?x=1&page_id=7#c"), Some(7));
    assert_eq!(id_arg("?pp=3&attachment_id=4"), Some(4));
    assert_eq!(id_arg("?p=&p=x"), None);
    assert_eq!(id_arg("?p=0"), Some(0));
    assert_eq!(id_arg("?p=99999999999999999999"), Some(i64::MAX as u64));
    assert_eq!(host("http://www.a.test/x"), b"a.test");
    assert_eq!(host("/x"), b"");
}

/// A home with `www.` adds it, a URL without a scheme gets one, and a
/// scheme of any case is the home's.
#[tokio::test]
async fn urls_are_read_as_the_home_url_is_written() {
    let site = site("http://www.site.test", &[]).await;
    for url in [
        "http://site.test/hello-world/",
        "//www.site.test/hello-world/",
        "HTTPS://site.test/hello-world/",
    ] {
        assert_eq!(named(&site, url).await, Some(1), "{url}");
    }
    assert_eq!(named(&site, "ftp-x://site.test/hello-world/").await, None);
    // A zero ID argument is no post's: the path is read.
    assert_eq!(
        named(&site, "http://site.test/hello-world/?p=0").await,
        Some(1)
    );
    assert_eq!(named(&site, "http://site.test/?p=7").await, Some(7));
    let site = self::site("http://site.test/blog", &[]).await;
    assert_eq!(named(&site, "/blog/hello-world/").await, Some(1));
}

/// The home URL is the page on the front, when it is there, and the page
/// for posts is no post.
#[tokio::test]
async fn the_front_and_the_posts_page() {
    let front = [("show_on_front", "page"), ("page_on_front", "2")];
    let site = site("http://site.test", &front).await;
    assert_eq!(named(&site, "http://site.test/").await, Some(2));
    let gone = [("show_on_front", "page"), ("page_on_front", "999")];
    let site = self::site("http://site.test", &gone).await;
    assert_eq!(named(&site, "http://site.test/").await, None);
    let posts = [("show_on_front", "page"), ("page_for_posts", "2")];
    let site = self::site("http://site.test", &posts).await;
    assert_eq!(named(&site, "http://site.test/sample-page/").await, None);
}

/// A structure of IDs finds a post by its ID, of the post type the rule names.
#[tokio::test]
async fn post_ids_in_the_path() {
    let ids = [("permalink_structure", "/archives/%post_id%")];
    let site = site("http://site.test", &ids).await;
    assert_eq!(named(&site, "http://site.test/archives/1").await, Some(1));
    assert_eq!(named(&site, "http://site.test/archives/2").await, None);
    let index = [("permalink_structure", "/index.php/%postname%/")];
    let site = self::site("http://site.test", &index).await;
    let url = "http://site.test/index.php/hello-world/";
    assert_eq!(named(&site, url).await, Some(1));
}

/// A database that fails any lookup fails the URL's, wherever it is made.
#[tokio::test]
async fn a_failed_lookup_fails_the_url() {
    let gone = hyscribe_config::Database {
        prefix: hyscribe_config::Prefix::new("missing_").unwrap(),
        ..hyscribe_testkit::fixture_database()
    };
    let broken = |site: Arc<Site>| async {
        let mut site = Arc::into_inner(site).unwrap();
        site.db = hyscribe_db::Db::connect(&gone).await.unwrap();
        Arc::new(site)
    };
    let front = [("show_on_front", "page"), ("page_on_front", "2")];
    let site = broken(site("http://site.test", &front).await).await;
    assert!(url_to_postid(&site, "http://site.test/").await.is_err());
    let site = broken(self::site("http://site.test", &[]).await).await;
    let url = "http://site.test/hello-world/";
    assert!(url_to_postid(&site, url).await.is_err());
    let ids = [("permalink_structure", "/archives/%post_id%")];
    let site = broken(self::site("http://site.test", &ids).await).await;
    let url = "http://site.test/archives/1";
    assert!(url_to_postid(&site, url).await.is_err());
    // A date structure names no page, so the name is looked up by itself.
    let dated = [(
        "permalink_structure",
        "/%year%/%monthnum%/%day%/%postname%/",
    )];
    let site = broken(self::site("http://site.test", &dated).await).await;
    let url = "http://site.test/2020/01/01/hello-world/";
    assert!(url_to_postid(&site, url).await.is_err());
}
