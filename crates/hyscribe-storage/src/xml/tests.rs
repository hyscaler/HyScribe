// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn start(name: &str) -> Event {
    Event::Start(name.into())
}

fn end(name: &str) -> Event {
    Event::End(name.into())
}

fn text(text: &str) -> Event {
    Event::Text(text.into())
}

#[test]
fn elements_text_and_namespaces() {
    let input = br#"<?xml version="1.0" encoding="UTF-8"?>
<!-- a comment -->
<a:Root xmlns:a="urn:x" note='1 > 0'>
  <Item id="1">one &amp; two &lt;3 &#65;&#x42;</Item>
  <Empty/>
  <Raw><![CDATA[<b>&amp;</b>]]></Raw>
</a:Root>
"#;
    assert_eq!(
        parse(input).unwrap(),
        [
            start("Root"),
            start("Item"),
            text("one & two <3 AB"),
            end("Item"),
            start("Empty"),
            end("Empty"),
            start("Raw"),
            text("<b>&amp;</b>"),
            end("Raw"),
            end("Root"),
        ]
    );
    assert_eq!(parse(b"").unwrap(), []);
    assert_eq!(parse(b"  \n").unwrap(), []);
    assert_eq!(parse(b"<a/> \n").unwrap(), [start("a"), end("a")]);
}

#[test]
fn what_is_not_well_formed_is_refused() {
    for input in [
        &b"<a>"[..],
        b"</a>",
        b"<a></b>",
        b"<a><b></a></b>",
        b"<a>text",
        b"text",
        b"<a",
        b"<a b='>",
        b"</a",
        b"<>",
        b"<a b=\"1>",
        b"<a>&nope;</a>",
        b"<a>&amp</a>",
        b"<a>&#xZZ;</a>",
        b"<a>&#1114112;</a>",
        b"<a>&#;</a>",
        b"<!-- open",
        b"<?pi",
        b"<a><![CDATA[x</a>",
        b"<a\xff/>",
        b"<a/ >",
        b"</a >x",
        b"<a b/c>",
    ] {
        assert_eq!(parse(input), Err(Error::Syntax), "{input:?}");
    }
}

#[test]
fn a_dtd_is_never_read() {
    for input in [
        &b"<!DOCTYPE a [<!ENTITY x \"y\">]><a>&x;</a>"[..],
        b"<a><!ELEMENT b ANY></a>",
        b"<a><!x></a>",
    ] {
        assert_eq!(parse(input), Err(Error::Doctype), "{input:?}");
    }
}

#[test]
fn limits_hold() {
    let deep = |n: usize| "<a>".repeat(n) + &"</a>".repeat(n);
    assert!(parse(deep(16).as_bytes()).is_ok());
    assert_eq!(parse(deep(17).as_bytes()), Err(Error::TooLarge));
    let long = "n".repeat(65);
    assert_eq!(parse(format!("<{long}/>").as_bytes()), Err(Error::Syntax));
    assert!(parse(format!("<{}/>", "n".repeat(64)).as_bytes()).is_ok());
    let big = format!("<a>{}</a>", "x".repeat(MAX_TEXT + 1));
    assert_eq!(parse(big.as_bytes()), Err(Error::TooLarge));
    let cdata = format!("<a><![CDATA[{}]]></a>", "x".repeat(MAX_TEXT + 1));
    assert_eq!(parse(cdata.as_bytes()), Err(Error::TooLarge));
    assert_eq!(parse(&vec![b' '; MAX_BYTES + 1]), Err(Error::TooLarge));
}

#[test]
fn keys_are_percent_decoded() {
    assert_eq!(
        percent_decode("a%20b+c%2F%C3%A9%2B").as_deref(),
        Some("a b c/é+")
    );
    assert_eq!(percent_decode("plain").as_deref(), Some("plain"));
    for bad in ["%", "%4", "%zz", "%ff", "%c3", "%€"] {
        assert_eq!(percent_decode(bad), None, "{bad}");
    }
}

const LISTING: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
  <Name>bucket</Name>
  <Prefix>uploads/2026/</Prefix>
  <KeyCount>2</KeyCount>
  <IsTruncated>true</IsTruncated>
  <NextContinuationToken>1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>
  <Contents><Key>uploads/2026/a%20b.jpg</Key><Size>12</Size><ETag>"x"</ETag></Contents>
  <Contents><Key>uploads/2026/c.png</Key><Size>3</Size></Contents>
</ListBucketResult>"#;

#[test]
fn a_listing_gives_keys_sizes_and_the_next_page() {
    let page = listing(LISTING.as_bytes()).unwrap();
    assert!(page.truncated);
    assert_eq!(
        page.next.as_deref(),
        Some("1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=")
    );
    assert_eq!(
        page.objects,
        [
            Entry {
                key: "uploads/2026/a b.jpg".into(),
                size: 12
            },
            Entry {
                key: "uploads/2026/c.png".into(),
                size: 3
            },
        ]
    );
    let last = "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
    assert_eq!(listing(last.as_bytes()).unwrap(), Listing::default());
}

#[test]
fn a_listing_with_a_broken_entry_is_refused() {
    for input in [
        "<ListBucketResult><Contents><Key>a</Key></Contents></ListBucketResult>",
        "<ListBucketResult><Contents><Size>1</Size></Contents></ListBucketResult>",
        "<ListBucketResult><Contents><Key>a</Key><Size>x</Size></Contents></ListBucketResult>",
        "<ListBucketResult><Contents><Key>%zz</Key><Size>1</Size></Contents></ListBucketResult>",
        "<ListBucketResult>",
    ] {
        assert_eq!(listing(input.as_bytes()), Err(Error::Syntax), "{input}");
    }
}

#[test]
fn an_error_body_gives_its_code_and_message() {
    let body = br#"<?xml version="1.0"?>
<Error><Code>SignatureDoesNotMatch</Code><Message>The request signature we calculated does not match.</Message><RequestId>1</RequestId></Error>"#;
    assert_eq!(
        failure(body),
        Failure {
            code: "SignatureDoesNotMatch".into(),
            message: "The request signature we calculated does not match.".into()
        }
    );
    assert_eq!(failure(b"not xml"), Failure::default());
    assert_eq!(failure(b""), Failure::default());
    assert_eq!(
        failure(b"<Other><Code>x</Code></Other>"),
        Failure::default()
    );
}

#[test]
fn a_blob_listing_gives_names_sizes_and_the_next_marker() {
    let page = br#"<?xml version="1.0" encoding="utf-8"?>
<EnumerationResults ServiceEndpoint="http://x/acct/" ContainerName="c">
  <Prefix>uploads/</Prefix><MaxResults>2</MaxResults>
  <Blobs>
    <Blob><Name>uploads/a &amp; b.jpg</Name><Properties><Content-Length>12</Content-Length><Etag>0x1</Etag></Properties></Blob>
    <Blob><Name>uploads/c.jpg</Name><Properties><Content-Length>0</Content-Length></Properties></Blob>
  </Blobs>
  <NextMarker>2!88!MDAwMDI4</NextMarker>
</EnumerationResults>"#;
    let listed = azure_listing(page).unwrap();
    assert_eq!(
        listed.objects,
        [
            Entry {
                key: "uploads/a & b.jpg".into(),
                size: 12
            },
            Entry {
                key: "uploads/c.jpg".into(),
                size: 0
            },
        ]
    );
    assert_eq!(
        (listed.truncated, listed.next.as_deref()),
        (true, Some("2!88!MDAwMDI4"))
    );
    // The last page has an empty marker, and an empty listing no blobs.
    let last =
        azure_listing(b"<EnumerationResults><Blobs/><NextMarker/></EnumerationResults>").unwrap();
    assert_eq!(last, Listing::default());
    for bad in [
        &b"<EnumerationResults><Blobs><Blob><Properties><Content-Length>1</Content-Length></Properties></Blob></Blobs></EnumerationResults>"[..],
        b"<EnumerationResults><Blobs><Blob><Name>a</Name></Blob></Blobs></EnumerationResults>",
        b"<EnumerationResults><Blobs><Blob><Name>a</Name><Properties><Content-Length>x</Content-Length></Properties></Blob></Blobs></EnumerationResults>",
        b"<EnumerationResults>",
    ] {
        assert_eq!(azure_listing(bad), Err(Error::Syntax));
    }
}

#[test]
fn every_named_entity_and_a_missing_end_are_read() {
    let events = parse(b"<a>&gt;&quot;&apos;&amp;&lt;</a>").unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Text(t) if t == ">\"'&<"))
    );
    assert!(parse(b"<a></a b").is_err());
    assert!(parse(b"<a></>").is_err());
}

#[test]
fn what_fits_the_limits_exactly_is_read() {
    let fits = format!("<a>{}</a>", "x".repeat(MAX_TEXT));
    assert!(parse(fits.as_bytes()).is_ok());
    assert!(parse(&vec![b' '; MAX_BYTES]).is_ok());
}
