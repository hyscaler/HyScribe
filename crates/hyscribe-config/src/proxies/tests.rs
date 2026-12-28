// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn a_single_address_matches_only_itself() {
    let one = Cidr::parse("192.0.2.1").unwrap();
    assert!(one.contains(ip("192.0.2.1")));
    assert!(!one.contains(ip("192.0.2.2")));
    let six = Cidr::parse("::1").unwrap();
    assert!(six.contains(ip("::1")));
    assert!(!six.contains(ip("::2")));
}

#[test]
fn a_client_is_counted_by_its_network() {
    assert_eq!(counted_as(ip("192.0.2.1")), ip("192.0.2.1"));
    assert_eq!(counted_as(ip("::ffff:192.0.2.1")), ip("192.0.2.1"));
    assert_eq!(counted_as(ip("2001:db8:1:2:3:4:5:6")), ip("2001:db8:1:2::"));
}

#[test]
fn ranges_match_by_prefix() {
    let net = Cidr::parse("10.0.0.0/8").unwrap();
    assert!(net.contains(ip("10.255.0.1")));
    assert!(!net.contains(ip("11.0.0.1")));
    let host_bits = Cidr::parse("10.1.2.3/8").unwrap();
    assert!(host_bits.contains(ip("10.9.9.9")));
    let v6 = Cidr::parse("fd00::/8").unwrap();
    assert!(v6.contains(ip("fd12::1")));
    assert!(!v6.contains(ip("fe00::1")));
    let all4 = Cidr::parse("0.0.0.0/0").unwrap();
    assert!(all4.contains(ip("203.0.113.9")));
    assert!(!all4.contains(ip("::1")));
    let all6 = Cidr::parse("::/0").unwrap();
    assert!(all6.contains(ip("2001:db8::1")));
    assert!(!all6.contains(ip("192.0.2.1")));
}

#[test]
fn a_mapped_address_counts_as_its_ipv4_address() {
    let net = Cidr::parse("127.0.0.1").unwrap();
    assert!(net.contains(ip("::ffff:127.0.0.1")));
    assert!(!Cidr::parse("::1").unwrap().contains(ip("127.0.0.1")));
}

/// Found by the `trusted_proxies` fuzz target: a mapped entry names the
/// IPv4 address its peers are read as, and a wider IPv6 range still holds
/// the mapped address.
#[test]
fn a_mapped_entry_matches_its_own_address() {
    let mapped = Cidr::parse("::ffff:04:0").unwrap();
    assert_eq!(mapped, Cidr::parse("0.4.0.0").unwrap());
    assert!(mapped.contains(ip("::ffff:04:0")));
    assert!(mapped.contains(ip("0.4.0.0")));
    let block = Cidr::parse("::ffff:192.0.2.0/120").unwrap();
    assert_eq!(block, Cidr::parse("192.0.2.0/24").unwrap());
    assert!(block.contains(ip("192.0.2.9")));
    assert!(!block.contains(ip("192.0.3.9")));
    let wide = Cidr::parse("::ffff:0:0/95").unwrap();
    assert!(wide.contains(ip("::ffff:0:0")));
    assert!(wide.contains(ip("::fffe:0:0")));
    assert!(!wide.contains(ip("0.0.0.0")));
    assert!(!wide.contains(ip("::1")));
}

#[test]
fn bad_entries_are_refused() {
    for entry in [
        "",
        "x",
        "10.0.0.0/33",
        "::/129",
        "10.0.0.0/-1",
        "10.0.0.0/+8",
        "10.0.0.0/",
        "10.0.0.0/8/8",
        "10.0.0.0/ 8",
        "10.0.0.0/99999999999",
        "1.2.3",
        "10.0.0.0:80",
    ] {
        assert_eq!(Cidr::parse(entry), None, "{entry:?}");
    }
}

#[test]
fn a_list_is_comma_separated_and_bounded() {
    assert_eq!(parse_list(""), Some(Vec::new()));
    assert_eq!(parse_list(" 10.0.0.0/8 ,, ::1 ").map(|l| l.len()), Some(2));
    assert_eq!(parse_list("10.0.0.0/8,nope"), None);
    let full = vec!["10.0.0.1"; MAX_PROXIES].join(",");
    assert_eq!(parse_list(&full).map(|l| l.len()), Some(MAX_PROXIES));
    let over = vec!["10.0.0.1"; MAX_PROXIES + 1].join(",");
    assert_eq!(parse_list(&over), None);
    assert_eq!(parse_list(&" ".repeat(MAX_TEXT + 1)), None);
    assert!(parse_list(&" ".repeat(MAX_TEXT)).is_some());
}

#[test]
fn loopback_is_the_default() {
    let list = default_list();
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|c| c.contains(ip("127.0.0.1"))));
    assert!(list.iter().any(|c| c.contains(ip("::1"))));
    assert!(!list.iter().any(|c| c.contains(ip("192.0.2.1"))));
}

/// `private` is seven ranges, in any case, beside other entries, and
/// counts as seven towards the limit.
#[test]
fn private_names_its_ranges() {
    assert_eq!(parse_list("private"), Some(private_list()));
    assert_eq!(private_list().len(), 7);
    let mixed = parse_list(" PRIVATE ,203.0.113.5").unwrap();
    assert_eq!(mixed.len(), 8);
    assert!(mixed.iter().any(|c| c.contains(ip("203.0.113.5"))));
    let full = ["private"]
        .into_iter()
        .chain(std::iter::repeat_n("10.0.0.1", MAX_PROXIES - 7))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(parse_list(&full).map(|l| l.len()), Some(MAX_PROXIES));
    assert_eq!(parse_list(&format!("{full},private")), None);
    assert_eq!(parse_list(&format!("{full},10.0.0.2")), None);
    assert_eq!(parse_list("privat"), None);
    assert_eq!(parse_list("private/8"), None);
    assert!(names_private(" Private ,10.0.0.0/8"));
    assert!(names_private("10.0.0.0/8, private"));
    assert!(!names_private("10.0.0.0/8"));
    assert!(!names_private("privates"));
}

/// The edges of every range `private` names, the ranges left out and the
/// IPv4-mapped forms.
#[test]
fn private_holds_loopback_and_private_ranges_only() {
    let inside = [
        "127.0.0.0",
        "127.255.255.255",
        "::1",
        "10.0.0.0",
        "10.255.255.255",
        "172.16.0.0",
        "172.31.255.255",
        "192.168.0.0",
        "192.168.255.255",
        "100.64.0.0",
        "100.127.255.255",
        "fc00::",
        "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        "::ffff:127.0.0.1",
        "::ffff:10.1.2.3",
        "::ffff:172.16.0.1",
        "::ffff:192.168.1.1",
        "::ffff:100.64.0.1",
    ];
    let outside = [
        "126.255.255.255",
        "128.0.0.0",
        "9.255.255.255",
        "11.0.0.0",
        "172.15.255.255",
        "172.32.0.0",
        "192.167.255.255",
        "192.169.0.0",
        "100.63.255.255",
        "100.128.0.0",
        "169.254.1.1",
        "0.0.0.0",
        "255.255.255.255",
        "203.0.113.5",
        "::",
        "::2",
        "fbff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        "fe00::",
        "fe80::1",
        "2001:db8::1",
        "::ffff:8.8.8.8",
        "::ffff:169.254.0.1",
        "::ffff:100.128.0.0",
        // IPv4-compatible and NAT64 forms are no mapped address.
        "::7f00:1",
        "::a00:1",
        "64:ff9b::a00:1",
    ];
    for address in inside {
        assert!(is_private(ip(address)), "{address}");
    }
    for address in outside {
        assert!(!is_private(ip(address)), "{address}");
    }
}

/// `private` agrees with the standard library's classes on every first
/// and second octet, plain and mapped.
#[test]
fn private_agrees_with_the_standard_classes() {
    for a in 0..=255u8 {
        for b in 0..=255u8 {
            let v4 = std::net::Ipv4Addr::new(a, b, 7, 9);
            let shared = a == 100 && (64..128).contains(&b);
            let expected = v4.is_loopback() || v4.is_private() || shared;
            assert_eq!(is_private(v4.into()), expected, "{v4}");
            assert_eq!(is_private(v4.to_ipv6_mapped().into()), expected, "{v4}");
            let v6 = std::net::Ipv6Addr::new(u16::from_be_bytes([a, b]), 0, 0, 0, 0, 0, 0, 1);
            let expected = v6.is_loopback() || v6.is_unique_local();
            assert_eq!(is_private(v6.into()), expected, "{v6}");
        }
    }
}
