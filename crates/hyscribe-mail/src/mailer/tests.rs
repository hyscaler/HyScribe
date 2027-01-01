// SPDX-License-Identifier: AGPL-3.0-or-later

//! The transport against a local SMTP sink on 127.0.0.1, plain, with
//! STARTTLS or with TLS from the first byte, under the fetch client's
//! test certificates for `pages.test`; no network.

use std::sync::Arc;

use hyscribe_config::{Secret, Smtp, SmtpTls};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use super::*;
use crate::ExtHooks;
use crate::hooks::NoHooks;

/// What the sink was told: every command line, and each message's data.
#[derive(Default)]
struct Told {
    lines: Vec<String>,
    data: Vec<String>,
}

/// How the sink speaks.
#[derive(Clone, Copy, PartialEq)]
enum Sink {
    /// Plain text, offering nothing.
    Plain,
    /// STARTTLS and AUTH offered, TLS after STARTTLS.
    StartTls,
    /// TLS from the first byte, AUTH offered.
    Wrapped,
    /// Accepts and says nothing.
    Silent,
}

trait Duplex: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Duplex for T {}

fn acceptor() -> tokio_rustls::TlsAcceptor {
    let leaf = include_bytes!("../../../hyscribe-fetch/tests/tls/leaf.pem");
    let key = include_bytes!("../../../hyscribe-fetch/tests/tls/leaf-key.pem");
    let chain = CertificateDer::pem_slice_iter(leaf)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let key = PrivateKeyDer::from_pem_slice(key).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

/// The test CA, which signed `pages.test`'s certificate, as DER.
fn ca() -> Vec<Vec<u8>> {
    let pem = include_bytes!("../../../hyscribe-fetch/tests/tls/ca.pem");
    vec![CertificateDer::from_pem_slice(pem).unwrap().to_vec()]
}

/// A sink speaking `mode`, answering `RCPT` with `rcpt`: its port and
/// what it was told.
async fn sink(mode: Sink, rcpt: &'static str) -> (u16, Arc<Mutex<Told>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let told = Arc::new(Mutex::new(Told::default()));
    let kept = Arc::clone(&told);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let told = Arc::clone(&kept);
            tokio::spawn(async move {
                let stream: Box<dyn Duplex> = match mode {
                    Sink::Wrapped => match acceptor().accept(stream).await {
                        Ok(stream) => Box::new(stream),
                        // A client that refuses the certificate.
                        Err(_) => return,
                    },
                    Sink::Silent => {
                        tokio::time::sleep(Duration::from_secs(3600)).await;
                        return;
                    }
                    _ => Box::new(stream),
                };
                converse(stream, mode, rcpt, &told).await;
            });
        }
    });
    (port, told)
}

/// One SMTP conversation.
async fn converse(stream: Box<dyn Duplex>, mode: Sink, rcpt: &str, told: &Mutex<Told>) {
    let mut stream = BufReader::new(stream);
    let mut secured = mode == Sink::Wrapped;
    stream.write_all(b"220 sink ESMTP\r\n").await.unwrap();
    let mut line = String::new();
    loop {
        line.clear();
        if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let command = line.trim_end().to_string();
        told.lock().unwrap().lines.push(command.clone());
        let verb = command
            .split(' ')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        let reply = match verb.as_str() {
            "EHLO" if mode == Sink::StartTls && !secured => "250-sink\r\n250 STARTTLS\r\n",
            "EHLO" if secured => "250-sink\r\n250 AUTH PLAIN LOGIN\r\n",
            "STARTTLS" => {
                stream.write_all(b"220 go ahead\r\n").await.unwrap();
                let plain = stream.into_inner();
                let secure: Box<dyn Duplex> = Box::new(acceptor().accept(plain).await.unwrap());
                stream = BufReader::new(secure);
                secured = true;
                continue;
            }
            "AUTH" => "235 ok\r\n",
            "RCPT" => rcpt,
            "DATA" => {
                stream.write_all(b"354 go ahead\r\n").await.unwrap();
                let mut data = String::new();
                while data.is_empty() || !data.ends_with("\r\n.\r\n") {
                    stream.read_line(&mut data).await.unwrap();
                }
                told.lock().unwrap().data.push(data);
                "250 2.0.0 queued\r\n"
            }
            "QUIT" => {
                let _ = stream.write_all(b"221 bye\r\n").await;
                return;
            }
            _ => "250 ok\r\n",
        };
        stream.write_all(reply.as_bytes()).await.unwrap();
    }
}

fn smtp(port: u16, tls: SmtpTls, login: bool) -> Smtp {
    Smtp {
        host: "127.0.0.1".into(),
        port,
        tls,
        login: login.then(|| ("me".to_string(), Secret::new("pw"))),
    }
}

fn plain(port: u16) -> hyscribe_config::Mail {
    hyscribe_config::Mail {
        smtp: Some(smtp(port, SmtpTls::None, false)),
        from: Some("site@example.test".into()),
    }
}

/// The limits but the rate, which a test of many messages would wait out.
const UNHURRIED: Limits = Limits {
    per_window: 1000,
    ..LIMITS
};

/// A mailer on `mail` for `http://www.example.test`.
fn mailer(mail: &hyscribe_config::Mail, hooks: Arc<dyn Hooks>) -> Mailer {
    let (mailer, _) = Mailer::start(mail, b"http://www.example.test/", hooks, &[], UNHURRIED);
    mailer
}

fn mail(to: &[u8], subject: &[u8], headers: &[u8]) -> Mail {
    Mail {
        to: to.to_vec(),
        subject: subject.to_vec(),
        message: b"Line one\r\nline two\n".to_vec(),
        headers: headers.to_vec(),
        attachments: Vec::new(),
    }
}

/// A golden field as `run.php` printed it.
fn unescape(field: &str) -> Vec<u8> {
    let mut out = String::new();
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => out.push(match chars.next().unwrap() {
                't' => '\t',
                'n' => '\n',
                'r' => '\r',
                c => c,
            }),
            (c, false) => out.push(c),
        }
    }
    out.into_bytes()
}

/// The values of header `name` in a message's data, unfolded, with each
/// RFC 2047 word decoded.
fn header(data: &str, name: &str) -> Option<String> {
    let head = data.split("\r\n\r\n").next().unwrap().replace("\r\n ", " ");
    let line = head
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{name}: ")))?;
    let mut decoded = String::new();
    for word in line.split(' ') {
        if let Some(encoded) = word
            .strip_prefix("=?utf-8?b?")
            .and_then(|w| w.strip_suffix("?="))
        {
            decoded.push_str(&String::from_utf8(base64(encoded)).unwrap())
        } else {
            if !decoded.is_empty() {
                decoded.push(' ');
            }
            decoded.push_str(word);
        }
    }
    Some(decoded)
}

fn base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut count = 0;
    let mut out = Vec::new();
    for c in text.bytes().filter(|&c| c != b'=') {
        bits = bits << 6 | ALPHABET.iter().position(|&a| a == c).unwrap() as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

/// A message's body, decoded.
fn body(data: &str) -> Vec<u8> {
    let (_, body) = data.split_once("\r\n\r\n").unwrap();
    let body = body
        .strip_suffix(".\r\n")
        .unwrap()
        .replace("\r\n..", "\r\n.");
    let body = quoted_printable::decode(body, quoted_printable::ParseMode::Strict).unwrap();
    trimmed(&body)
}

/// `text` without its trailing line ends, which the library's framing adds.
fn trimmed(text: &[u8]) -> Vec<u8> {
    let end = text.iter().rposition(|&b| b != b'\r' && b != b'\n');
    text.get(..end.map_or(0, |end| end + 1)).unwrap().to_vec()
}

/// Lone line feeds as CRLF, as the library sends every line.
fn crlf(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, &b) in text.iter().enumerate() {
        if b == b'\n' && (i == 0 || text.get(i - 1) != Some(&b'\r')) {
            out.push(b'\r');
        }
        out.push(b);
    }
    out
}

/// Every message PHP's `wp_mail()` was handed (`reference/mail/`) leaves
/// with its recipient, subject, body, sender's name and `Reply-To`.
#[tokio::test]
async fn the_golden_messages_reach_the_relay() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let mailer = mailer(&plain(port), Arc::new(NoHooks));
    let golden = include_str!("../../tests/golden/mail.tsv");
    let (mut sent, mut refused) = (0, 0);
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [_, to, subject, message, headers] = fields[..] else {
            continue;
        };
        let mail = Mail {
            to: unescape(to),
            subject: unescape(subject),
            message: unescape(message),
            headers: unescape(headers),
            attachments: Vec::new(),
        };
        let delivered = mailer.wp_mail(mail.clone(), "golden", true).await;
        // A slashed address, as `wp_update_user()` passes one, is refused
        // by the parser, as PHPMailer refuses it.
        if mail.to.contains(&b'\\') {
            assert!(!delivered, "{line}");
            refused += 1;
            continue;
        }
        assert!(delivered, "{line}");
        let told = told.lock().unwrap();
        let data = told.data.last().unwrap();
        let address = String::from_utf8(mail.to.clone()).unwrap();
        assert_eq!(
            header(data, "To").unwrap().trim_matches(['<', '>']),
            address
        );
        assert_eq!(
            header(data, "Subject").unwrap().into_bytes(),
            mail.subject,
            "{line}"
        );
        assert_eq!(body(data), trimmed(&crlf(&mail.message)), "{line}");
        let parsed = parse(&mail.headers, false).unwrap();
        let name = parsed.from_name.unwrap_or_else(|| b"WordPress".to_vec());
        let from = shown(&Recipient {
            name: String::from_utf8(name).unwrap(),
            address: "site@example.test".into(),
        });
        assert_eq!(bare(&header(data, "From").unwrap()), from, "{line}");
        let reply_to: Vec<String> = parsed
            .reply_to
            .iter()
            .map(|r| shown(&recipient(r).unwrap()))
            .collect();
        let reply_to = Some(reply_to.join(", ")).filter(|r| !r.is_empty());
        let header = header(data, "Reply-To").map(|header| bare(&header));
        assert_eq!(header, reply_to, "{line}");
        assert!(
            told.lines
                .contains(&"MAIL FROM:<site@example.test>".to_string())
        );
        assert!(told.lines.contains(&format!("RCPT TO:<{address}>")));
        sent += 1;
    }
    assert_eq!((sent, refused), (95, 8));
    assert!(
        told.lock()
            .unwrap()
            .lines
            .contains(&"EHLO www.example.test".to_string())
    );
}

/// The lines of `data`'s head that name a list header, unfolded.
fn list_headers(data: &str) -> Vec<String> {
    let head = data.split("\r\n\r\n").next().unwrap();
    let head = head.replace("\r\n ", " ");
    head.split("\r\n")
        .filter(|line| line.to_ascii_lowercase().starts_with("list-"))
        .map(str::to_string)
        .collect()
}

/// An extension's `List-Unsubscribe` headers leave as PHPMailer writes them
/// for a relay (`reference/mail/unsubscribe.php`), and `ours` names what
/// leaves where PHP sends a value that no mail app may act on.
#[tokio::test]
async fn an_extension_s_unsubscribe_headers_reach_the_relay() {
    const LINK: &str = "List-Unsubscribe: <https://example.test/u?t=a1b2>";
    const POST: &str = "List-Unsubscribe-Post: List-Unsubscribe=One-Click";
    let ours = |case: &str| -> Option<Vec<&str>> {
        Some(match case {
            "mailto-one-click" => vec!["List-Unsubscribe: <mailto:leave@example.test>"],
            "lower-case" | "repeated-case" => vec![POST, LINK],
            "two-https" => {
                vec!["List-Unsubscribe: <https://example.test/u?t=a1b2>, <https://example.test/b>"]
            }
            "post-other" | "post-case" => vec![LINK],
            "repeated-bad" | "http" | "bare" | "folded" | "post-alone" | "empty" => vec![],
            _ => return None,
        })
    };
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let mailer = mailer(&plain(port), Arc::new(NoHooks));
    let golden = include_str!("../../tests/golden/unsubscribe.tsv");
    let (mut same, mut stricter) = (0, 0);
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [case, "smtp", headers, raw] = fields[..] else {
            continue;
        };
        let atts = mail(b"a@example.test", b"Hi", &unescape(headers));
        assert!(mailer.wp_mail(atts.clone(), "extension", true).await);
        // Another kind of message never carries them.
        assert!(mailer.wp_mail(atts, "wp_update_user", true).await);
        let told = told.lock().unwrap();
        let [.., sent, core] = &told.data[..] else {
            panic!("{case}");
        };
        assert_eq!(list_headers(core), [] as [&str; 0], "{case}");
        let mut sent = list_headers(sent);
        let mut php = list_headers(&String::from_utf8(unescape(raw)).unwrap());
        sent.sort();
        php.sort();
        match ours(case) {
            Some(ours) => {
                assert_ne!(sent, php, "{case}");
                assert_eq!(sent, ours, "{case}");
                stricter += 1;
            }
            None => {
                assert_eq!(sent, php, "{case}");
                same += 1;
            }
        }
    }
    assert_eq!((same, stricter), (8, 12));
}

/// Adds the headers to a message in the `wp_mail` filter, as a list.
struct Unsubscribing;

impl hyscribe_model::hooks::Dispatch for Unsubscribing {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_mail"
    }

    fn filter(
        &self,
        _: &str,
        _: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        let headers = br#"{"headers":["List-Unsubscribe: <https://example.test/u>","List-Unsubscribe-Post: List-Unsubscribe=One-Click"]}"#;
        hyscribe_phpser::json_decode(headers).unwrap()
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
}

/// The `wp_mail` filter gives an extension's message the headers, and a
/// message of the site's own none.
#[tokio::test]
async fn the_wp_mail_filter_adds_unsubscribe_headers_to_an_extension_s_mail() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let mailer = mailer(&plain(port), Arc::new(ExtHooks));
    for kind in ["extension", "wp_update_user"] {
        let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(Unsubscribing);
        let send = mailer.wp_mail(mail(b"a@example.test", b"Hi", b""), kind, true);
        assert!(hyscribe_model::hooks::within(Some(dispatch), send).await);
    }
    let told = told.lock().unwrap();
    assert_eq!(
        list_headers(&told.data[0]),
        [
            "List-Unsubscribe: <https://example.test/u>",
            "List-Unsubscribe-Post: List-Unsubscribe=One-Click"
        ]
    );
    assert_eq!(list_headers(&told.data[1]), [] as [&str; 0]);
}

/// A recipient as the library writes it.
fn shown(recipient: &Recipient) -> String {
    match recipient.name.as_str() {
        "" => recipient.address.clone(),
        name => bare(&format!("{name} <{}>", recipient.address)),
    }
}

/// A header without the quotes and escapes the library may write.
fn bare(header: &str) -> String {
    header.replace(['"', '\\'], "")
}

/// Every hook in order, recording what it was given.
#[derive(Default)]
struct Recorder {
    calls: Mutex<Vec<String>>,
    pre: Option<bool>,
    init: Option<bool>,
    from_name: Option<&'static [u8]>,
    content_type: Option<&'static [u8]>,
    charset: Option<&'static [u8]>,
    sent: Mutex<Vec<Outgoing>>,
}

impl Recorder {
    fn call(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl Hooks for Recorder {
    fn wp_mail(&self, mut atts: Mail) -> Mail {
        self.call("wp_mail".into());
        atts.subject.extend_from_slice(b" (filtered)");
        atts
    }
    fn pre_wp_mail(&self, atts: &Mail) -> Option<bool> {
        self.call(format!(
            "pre_wp_mail {}",
            String::from_utf8_lossy(&atts.subject)
        ));
        self.pre
    }
    fn wp_mail_from(&self, from_email: Vec<u8>) -> Vec<u8> {
        self.call(format!(
            "wp_mail_from {}",
            String::from_utf8_lossy(&from_email)
        ));
        b"other@example.test".to_vec()
    }
    fn wp_mail_from_name(&self, from_name: Vec<u8>) -> Vec<u8> {
        self.call(format!(
            "wp_mail_from_name {}",
            String::from_utf8_lossy(&from_name)
        ));
        self.from_name.map_or(from_name, <[u8]>::to_vec)
    }
    fn wp_mail_content_type(&self, content_type: Vec<u8>) -> Vec<u8> {
        self.call(format!(
            "wp_mail_content_type {}",
            String::from_utf8_lossy(&content_type)
        ));
        self.content_type.map_or(content_type, <[u8]>::to_vec)
    }
    fn wp_mail_charset(&self, charset: Vec<u8>) -> Vec<u8> {
        self.call(format!(
            "wp_mail_charset {}",
            String::from_utf8_lossy(&charset)
        ));
        self.charset.map_or(charset, <[u8]>::to_vec)
    }
    fn phpmailer_init(&self, message: &Outgoing) -> Option<bool> {
        self.call("phpmailer_init".into());
        self.sent.lock().unwrap().push(message.clone());
        self.init
    }
    fn wp_mail_succeeded(&self, mail_data: &Mail) {
        self.call(format!(
            "wp_mail_succeeded {}",
            String::from_utf8_lossy(&mail_data.subject)
        ));
    }
    fn wp_mail_failed(&self, _: &Mail, error: &str) {
        self.call(format!("wp_mail_failed {error}"));
    }
}

#[tokio::test]
async fn the_filters_run_in_wordpress_order() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let hooks = Arc::new(Recorder::default());
    let mailer = mailer(&plain(port), hooks.clone());
    let headers = b"From: \"Me\" <me@example.test>\nContent-Type: text/plain; charset=utf-8\n";
    assert!(
        mailer
            .wp_mail(mail(b"a@example.test", b"Hi", headers), "test", true)
            .await
    );
    assert_eq!(
        hooks.calls(),
        [
            "wp_mail",
            "pre_wp_mail Hi (filtered)",
            "wp_mail_from me@example.test",
            "wp_mail_from_name Me",
            "wp_mail_content_type text/plain",
            "wp_mail_charset utf-8",
            "phpmailer_init",
            "wp_mail_succeeded Hi (filtered)",
        ]
    );
    // The address is `MAIL_FROM`'s whatever the header and the filter say.
    let out = hooks.sent.lock().unwrap()[0].clone();
    let to = vec![Recipient {
        name: String::new(),
        address: "a@example.test".into(),
    }];
    let wanted = Outgoing {
        from: "site@example.test".into(),
        from_name: "Me".into(),
        to,
        unsubscribe: None,
        reply_to: Vec::new(),
        subject: "Hi (filtered)".into(),
        body: "Line one\r\nline two\n".into(),
        html: false,
        attachments: Vec::new(),
    };
    assert_eq!(out, wanted);
    let data = told.lock().unwrap().data[0].clone();
    assert!(data.contains("Content-Type: text/plain; charset=utf-8\r\n"));
    let id = header(&data, "Message-ID").unwrap();
    assert!(
        id.starts_with('<') && id.ends_with(".0@example.test>"),
        "{id}"
    );
    // The system clock's nanoseconds, so IDs differ across restarts.
    let nanos: u128 = id
        .trim_start_matches('<')
        .split('.')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(nanos > 1_700_000_000_000_000_000, "{id}");
}

#[tokio::test]
async fn a_hook_may_answer_for_the_transport() {
    let sent = |pre, init| async move {
        let hooks = Arc::new(Recorder {
            pre,
            init,
            ..Recorder::default()
        });
        let mailer = mailer(&hyscribe_config::Mail::default(), hooks.clone());
        let result = mailer
            .wp_mail(mail(b"a@example.test", b"Hi", b""), "test", true)
            .await;
        (result, hooks.calls().last().unwrap().clone())
    };
    assert_eq!(
        sent(Some(true), None).await,
        (true, "pre_wp_mail Hi (filtered)".into())
    );
    assert_eq!(
        sent(Some(false), None).await,
        (false, "pre_wp_mail Hi (filtered)".into())
    );
    let succeeded = "wp_mail_succeeded Hi (filtered)".to_string();
    assert_eq!(sent(None, Some(true)).await, (true, succeeded));
    let failed = "wp_mail_failed not sent by phpmailer_init".to_string();
    assert_eq!(sent(None, Some(false)).await, (false, failed));
    // With no hook to send it and no relay, nothing is sent.
    let off = "wp_mail_failed mail is off".to_string();
    assert_eq!(sent(None, None).await, (false, off));
}

#[tokio::test]
async fn html_is_sent_as_html_and_other_types_are_refused() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let refusal = |hooks: Recorder| async {
        let hooks = Arc::new(hooks);
        let mailer = mailer(&plain(port), hooks.clone());
        let sent = mailer
            .wp_mail(mail(b"a@example.test", b"Hi", b""), "test", true)
            .await;
        (sent, hooks.calls().last().unwrap().clone())
    };
    let html = Recorder {
        content_type: Some(b"text/html"),
        ..Recorder::default()
    };
    assert!(refusal(html).await.0);
    let data = told.lock().unwrap().data[0].clone();
    assert!(data.contains("Content-Type: text/html; charset=utf-8\r\n"));
    let other = Recorder {
        content_type: Some(b"multipart/alternative"),
        ..Recorder::default()
    };
    let why = "wp_mail_failed refused: a content type other than text/plain or text/html";
    assert_eq!(refusal(other).await, (false, why.into()));
    let latin = Recorder {
        charset: Some(b"ISO-8859-1"),
        ..Recorder::default()
    };
    let why = "wp_mail_failed refused: a charset other than UTF-8";
    assert_eq!(refusal(latin).await, (false, why.into()));
    let empty_name = Recorder {
        from_name: Some(b""),
        ..Recorder::default()
    };
    assert!(refusal(empty_name).await.0);
    let data = told.lock().unwrap().data[1].clone();
    assert!(data.starts_with("From: site@example.test\r\n"), "{data}");
    let injected = Recorder {
        from_name: Some(b"Me\r\nBcc: victim@example.test"),
        ..Recorder::default()
    };
    let why = "wp_mail_failed refused: a line break in the sender's name";
    assert_eq!(refusal(injected).await, (false, why.into()));
    assert_eq!(told.lock().unwrap().data.len(), 2);
}

/// A CR, LF or NUL anywhere a header is made refuses the message, which
/// never reaches the relay.
#[tokio::test]
async fn header_injection_is_refused() {
    // The recipient, subject and headers, and why they are refused.
    type Case = (&'static [u8], &'static [u8], &'static [u8], &'static str);
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let hooks = Arc::new(Recorder::default());
    let mailer = mailer(&plain(port), hooks.clone());
    let cases: [Case; 8] = [
        (
            b"a@example.test",
            b"Hi\r\nBcc: v@example.test",
            b"",
            "a line break in the subject or recipient",
        ),
        (
            b"a@example.test",
            b"Hi\nBcc: v@example.test",
            b"",
            "a line break in the subject or recipient",
        ),
        (
            b"a@example.test",
            b"Hi\0",
            b"",
            "a line break in the subject or recipient",
        ),
        (
            b"a@example.test\r\nBcc: v@example.test",
            b"Hi",
            b"",
            "a line break in the subject or recipient",
        ),
        (
            b"a@example.test",
            b"Hi",
            b"From: Me\r<me@example.test>\n",
            "a line break in the headers",
        ),
        (
            b"a@example.test",
            b"Hi",
            b"Reply-To: r@example.test\0Bcc: v@example.test",
            "a line break in the headers",
        ),
        (
            b"not an address, nor this",
            b"Hi",
            b"",
            "no address the parser takes",
        ),
        (
            b"\xff@example.test",
            b"Hi",
            b"",
            "no address the parser takes",
        ),
    ];
    for (to, subject, headers, why) in cases {
        assert!(
            !mailer
                .wp_mail(mail(to, subject, headers), "test", true)
                .await
        );
        assert_eq!(
            hooks.calls().last().unwrap(),
            &format!("wp_mail_failed refused: {why}")
        );
    }
    let no_recipient = mail(b"", b"Hi", b"");
    assert!(!mailer.wp_mail(no_recipient, "test", true).await);
    assert_eq!(told.lock().unwrap().data, [] as [String; 0]);
    // A comma list and names reach the relay, Bcc dropped.
    let list = mail(
        b"A <a@example.test>, b@example.test",
        b"Hi",
        b"Bcc: v@example.test\n",
    );
    assert!(mailer.wp_mail(list, "test", true).await);
    let told = told.lock().unwrap();
    assert!(told.lines.contains(&"RCPT TO:<b@example.test>".to_string()));
    assert!(
        !told
            .lines
            .iter()
            .any(|line| line.contains("v@example.test"))
    );
    assert_eq!(
        header(&told.data[0], "To").unwrap(),
        "A <a@example.test>, b@example.test"
    );
}

#[test]
fn recipients_are_split_as_wp_mail_splits_them() {
    let recipient = |entry: &[u8]| recipient(entry).map(|r| (r.name, r.address));
    let pair = |name: &str, address: &str| Some((name.to_string(), address.to_string()));
    assert_eq!(
        recipient(b" A B <a@example.test> "),
        pair("A B", "a@example.test")
    );
    assert_eq!(recipient(b"<a@example.test>"), pair("", "a@example.test"));
    assert_eq!(recipient(b"a@example.test"), pair("", "a@example.test"));
    assert_eq!(recipient(b"a<>"), pair("", "a<>"));
    assert_eq!(recipient(b"a>b<"), pair("", "a>b<"));
    assert_eq!(recipient(b"\xff <a@example.test>"), None);
    assert_eq!(
        domain(b"A <a@Mail.Example-1.test>, b@c.test"),
        "Mail.Example-1.test"
    );
    assert_eq!(domain(b"a@b.test\r\nBcc: c"), "b.test");
    assert_eq!(domain(b"nobody"), "");
}

#[tokio::test]
async fn the_relay_takes_starttls_tls_and_a_login() {
    let message = |mailer: &Mailer| {
        let atts = mail(b"a@example.test", b"Hi", b"");
        mailer.prepare(&atts, "test", true).unwrap().1
    };
    let off = mailer(&hyscribe_config::Mail::default(), Arc::new(NoHooks));
    for (mode, tls) in [
        (Sink::StartTls, SmtpTls::StartTls),
        (Sink::Wrapped, SmtpTls::Tls),
    ] {
        let (port, told) = sink(mode, "250 ok\r\n").await;
        let relay =
            Relay::new(&smtp(port, tls, true), "pages.test", &ca(), "example.test").unwrap();
        assert_eq!(relay.deliver(&message(&off)).await, Ok("250".into()));
        let told = told.lock().unwrap();
        // PLAIN of `me` and `pw`, only over TLS.
        assert!(
            told.lines.contains(&"AUTH PLAIN AG1lAHB3".to_string()),
            "{:?}",
            told.lines
        );
        assert_eq!(
            told.lines.contains(&"STARTTLS".to_string()),
            mode == Sink::StartTls
        );
    }
    // STARTTLS is required: a relay without it gets nothing.
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let relay = Relay::new(
        &smtp(port, SmtpTls::StartTls, true),
        "pages.test",
        &ca(),
        "example.test",
    );
    let failed = relay.unwrap().deliver(&message(&off)).await;
    assert_eq!(failed, Err("connection failed, no reply".into()));
    assert!(
        !told
            .lock()
            .unwrap()
            .lines
            .iter()
            .any(|line| line.starts_with("AUTH"))
    );
    // The certificate must be the relay's name's.
    let (port, _) = sink(Sink::Wrapped, "250 ok\r\n").await;
    let relay = Relay::new(
        &smtp(port, SmtpTls::Tls, false),
        "other.test",
        &ca(),
        "example.test",
    );
    let failed = relay.unwrap().deliver(&message(&off)).await;
    assert_eq!(failed, Err("connection failed, no reply".into()));
}

#[tokio::test]
async fn relay_errors_are_logged_by_code_and_kind() {
    let off = mailer(&hyscribe_config::Mail::default(), Arc::new(NoHooks));
    let message = off
        .prepare(&mail(b"a@example.test", b"Hi", b""), "test", true)
        .unwrap()
        .1;
    for (rcpt, wanted) in [
        ("550 5.1.1 no such user\r\n", "refused, 550"),
        ("451 4.3.0 try later\r\n", "deferred, 451"),
    ] {
        let (port, _) = sink(Sink::Plain, rcpt).await;
        let relay = Relay::new(&smtp(port, SmtpTls::None, false), "", &[], "example.test").unwrap();
        assert_eq!(relay.deliver(&message).await, Err(wanted.into()));
    }
    let (port, _) = sink(Sink::Silent, "").await;
    let mut relay = Relay::new(&smtp(port, SmtpTls::None, false), "", &[], "example.test").unwrap();
    relay.limit = Duration::from_millis(100);
    assert_eq!(relay.deliver(&message).await, Err("timed out".into()));
    let roots = [b"junk".to_vec()];
    let starttls = Relay::new(&smtp(port, SmtpTls::StartTls, false), "x", &roots, "x");
    assert!(starttls.is_err());
    let junk = Relay::new(
        &smtp(port, SmtpTls::Tls, false),
        "pages.test",
        &[b"junk".to_vec()],
        "x",
    );
    assert!(junk.is_err());
}

#[tokio::test]
async fn the_start_log_says_whether_mail_is_on() {
    let hooks = || -> Arc<dyn Hooks> { Arc::new(NoHooks) };
    let (off, line) = Mailer::new(
        &hyscribe_config::Mail::default(),
        b"http://www.example.test",
        hooks(),
    );
    assert_eq!(line, "mail off: SMTP_HOST is not set");
    assert_eq!(format!("{off:?}"), "Mailer { on: false, .. }");
    assert_eq!(off.from, "wordpress@example.test");
    let relay = hyscribe_config::Mail {
        smtp: Some(smtp(587, SmtpTls::StartTls, false)),
        from: None,
    };
    let (on, line) = Mailer::new(&relay, b"http://example.test", hooks());
    assert_eq!(
        (format!("{on:?}"), line.as_str()),
        (
            "Mailer { on: true, .. }".into(),
            "mail on through 127.0.0.1:587"
        )
    );
    let tls = hyscribe_config::Mail {
        smtp: Some(smtp(465, SmtpTls::Tls, false)),
        from: None,
    };
    let start =
        |roots: &[Vec<u8>]| Mailer::start(&tls, b"http://example.test", hooks(), roots, LIMITS);
    let line = "mail off: no certificate store was found to check the relay's";
    assert_eq!(start(&[]).1, line);
    assert!(
        start(&[b"junk".to_vec()])
            .1
            .starts_with("mail off: the relay's TLS: ")
    );
    let (on, line) = start(&ca());
    assert_eq!(line, "mail on through 127.0.0.1:465");
    assert_eq!(format!("{on:?}"), "Mailer { on: true, .. }");
    // A site without a host greets as `localhost`, and has no sender.
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let none = hyscribe_config::Mail {
        smtp: Some(smtp(port, SmtpTls::None, false)),
        from: None,
    };
    let (bare, _) = Mailer::start(&none, b"", hooks(), &[], LIMITS);
    assert_eq!(bare.from, "wordpress@");
    assert!(
        !bare
            .wp_mail(mail(b"a@example.test", b"Hi", b""), "test", true)
            .await
    );
    let named = hyscribe_config::Mail {
        from: Some("site@example.test".into()),
        ..none
    };
    let (bare, _) = Mailer::start(&named, b"", hooks(), &[], LIMITS);
    let hi = mail(b"a@example.test", b"Hi", b"");
    assert!(bare.wp_mail(hi, "test", true).await);
    assert!(
        told.lock()
            .unwrap()
            .lines
            .contains(&"EHLO localhost".to_string())
    );
}

/// Past the rate messages wait; a full queue refuses, and a caller that
/// cannot wait longer counts its message as not sent, which is dropped.
#[tokio::test]
async fn the_queue_is_bounded_and_rate_limited() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let hooks = Arc::new(Recorder::default());
    let limits = Limits {
        per_window: 1,
        window: Duration::from_millis(500),
        queue: 1,
        wait: Duration::from_millis(100),
        ..LIMITS
    };
    let home = b"http://example.test";
    let (mailer, _) = Mailer::start(&plain(port), home, hooks.clone(), &[], limits);
    let send = |wait| mailer.wp_mail(mail(b"a@example.test", b"Hi", b""), "test", wait);
    let pause = |ms| tokio::time::sleep(Duration::from_millis(ms));
    assert!(send(true).await);
    // The relay's task waits out the window.
    assert!(send(false).await);
    assert!(!send(false).await);
    assert_eq!(
        hooks.calls().last().unwrap(),
        "wp_mail_failed the queue is full"
    );
    pause(600).await;
    assert!(!send(true).await);
    pause(900).await;
    // The caller that gave up tells the hooks at once; the worker, which
    // drops its message, tells none, and the others' outcomes come as they leave.
    let late = "wp_mail_failed not sent in time".to_string();
    assert_eq!(
        hooks.calls().iter().filter(|call| **call == late).count(),
        1
    );
    assert_eq!(told.lock().unwrap().data.len(), 2);
}

/// Past the rate a message a caller waits for leaves before those none
/// does, which take a bounded number of bytes and never its room.
#[tokio::test]
async fn a_message_waited_for_leaves_first() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let limits = Limits {
        per_window: 1,
        window: Duration::from_millis(300),
        queue: 2,
        bytes: 90,
        ..LIMITS
    };
    let hooks = Arc::new(Recorder::default());
    let (mailer, _) = Mailer::start(&plain(port), b"http://example.test", hooks, &[], limits);
    let send = |subject: &'static [u8], wait| {
        mailer.wp_mail(mail(b"a@example.test", subject, b""), "test", wait)
    };
    // Each takes 45 bytes: two fill the room, a third is one too many.
    assert!(send(b"0", true).await);
    assert!(send(b"1", false).await);
    assert!(send(b"2", false).await);
    assert!(!send(b"3", false).await);
    assert!(send(b"4", true).await);
    for _ in 0..100 {
        if told.lock().unwrap().data.len() == 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let left = |told: &Told| -> Vec<_> {
        let of = |data: &String| header(data, "Subject").unwrap();
        told.data.iter().map(of).collect()
    };
    let order = ["0", "4", "1", "2"].map(|subject| format!("{subject} (filtered)"));
    assert_eq!(left(&told.lock().unwrap()), order);
    // What left gave its bytes back; a message larger than them never waits.
    assert!(send(b"5", false).await);
    assert!(!send(&[b'x'; 200], false).await);
}

/// The bytes held are those of each part of the messages waiting.
#[test]
fn a_message_weighs_its_parts() {
    let held = Arc::default();
    let one = Weight::of(&mail(b"ab", b"cde", b"f"), &held);
    let two = Weight::of(&mail(b"", b"", b""), &held);
    assert_eq!(held.load(Ordering::Relaxed), 2 * 19 + 6);
    drop(one);
    assert_eq!(held.load(Ordering::Relaxed), 19);
    drop(two);
    assert_eq!(held.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn password_resets_are_limited() {
    let hooks = Arc::new(Recorder {
        init: Some(true),
        ..Recorder::default()
    });
    let mailer = mailer(&hyscribe_config::Mail::default(), hooks.clone());
    let address: IpAddr = "192.0.2.1".parse().unwrap();
    let reset = |account| {
        mailer.retrieve_password(mail(b"a@example.test", b"Hi", b""), account, Some(address))
    };
    for _ in 0..3 {
        // Asking whether a mail would be refused counts nothing.
        assert!(!mailer.reset_refused(1, Some(address)));
        assert!(!mailer.reset_refused(1, Some(address)));
        assert!(reset(1).await);
    }
    assert!(mailer.reset_refused(1, None));
    assert!(!reset(1).await);
    for account in 2..9 {
        assert!(reset(account).await);
    }
    assert!(mailer.reset_refused(9, Some(address)));
    assert!(!mailer.reset_refused(9, None));
    assert!(!reset(9).await);
    let elsewhere = mailer.retrieve_password(mail(b"a@example.test", b"Hi", b""), 9, None);
    assert!(elsewhere.await);
    assert_eq!(hooks.sent.lock().unwrap().len(), 11);
}

/// A check counts nothing, and refuses what a mail would be refused.
#[test]
fn a_reset_check_counts_nothing() {
    let mut resets = Resets::default();
    let now = Instant::now();
    let address: IpAddr = "192.0.2.1".parse().unwrap();
    for account in 0..10 {
        assert_eq!(resets.check(account, Some(address), now), Ok(()));
        assert_eq!(resets.check(account, Some(address), now), Ok(()));
        let sent = resets.addresses.get(&address).map_or(0, Vec::len);
        assert_eq!(
            (resets.accounts.len(), sent),
            (account as usize, account as usize)
        );
        assert_eq!(resets.allow(account, Some(address), now), Ok(()));
    }
    let limit = "the client address's limit of 10 password resets an hour";
    assert_eq!(resets.check(10, Some(address), now), Err(limit));
    assert_eq!(resets.check(10, None, now), Ok(()));
    assert_eq!(resets.addresses.get(&address).map(Vec::len), Some(10));
    assert_eq!(resets.accounts.len(), 10);
}

#[test]
fn reset_counts_last_an_hour_and_are_bounded() {
    let mut resets = Resets::default();
    let start = Instant::now();
    let address: IpAddr = "192.0.2.1".parse().unwrap();
    for _ in 0..3 {
        assert_eq!(resets.allow(1, Some(address), start), Ok(()));
    }
    let account = "the account's limit of 3 password resets an hour";
    assert_eq!(
        resets.allow(1, None, start + HOUR - Duration::from_secs(1)),
        Err(account)
    );
    assert_eq!(resets.allow(1, None, start + HOUR), Ok(()));
    assert_eq!(resets.accounts.len(), 1);
    assert!(resets.addresses.is_empty());
    let later = start + HOUR * 2;
    for account in 0..TRACKED as u64 {
        resets.accounts.insert(account, vec![later]);
    }
    let full = "too many password resets in the hour to track";
    assert_eq!(resets.allow(u64::MAX, None, later), Err(full));
    resets.accounts.clear();
    for n in 0..TRACKED {
        resets
            .addresses
            .insert(IpAddr::from([10, 0, (n >> 8) as u8, n as u8]), vec![later]);
    }
    assert_eq!(resets.allow(1, None, later), Err(full));
    assert_eq!(resets.allow(1, None, later + HOUR), Ok(()));
}

/// A host holds its whole /64, so its addresses share one limit.
#[test]
fn resets_count_an_ipv6_client_by_its_network() {
    let mut resets = Resets::default();
    let now = Instant::now();
    let from = |ip: &str| Some(ip.parse::<IpAddr>().unwrap());
    for n in 0..10 {
        let address = from(&format!("2001:db8:0:1::{n}"));
        assert_eq!(resets.allow(n, address, now), Ok(()));
    }
    let limit = "the client address's limit of 10 password resets an hour";
    let same = from("2001:db8:0:1:ffff::1");
    assert_eq!(resets.allow(10, same, now), Err(limit));
    assert_eq!(resets.allow(10, from("2001:db8:0:2::1"), now), Ok(()));
}

#[test]
fn the_hooks_default_to_their_value() {
    let atts = mail(b"a@example.test", b"Hi", b"");
    assert_eq!(NoHooks.wp_mail(atts.clone()), atts);
    assert_eq!(NoHooks.pre_wp_mail(&atts), None);
    assert_eq!(NoHooks.wp_mail_from(b"a".to_vec()), b"a");
    assert_eq!(NoHooks.wp_mail_from_name(b"b".to_vec()), b"b");
    assert_eq!(NoHooks.wp_mail_content_type(b"c".to_vec()), b"c");
    assert_eq!(NoHooks.wp_mail_charset(b"d".to_vec()), b"d");
    let off = mailer(&hyscribe_config::Mail::default(), Arc::new(NoHooks));
    let out = off.prepare(&atts, "test", true).unwrap().0;
    assert_eq!(NoHooks.phpmailer_init(&out), None);
    NoHooks.wp_mail_succeeded(&atts);
    NoHooks.wp_mail_failed(&atts, "why");
    assert!(NoHooks.opens("any"));
}

/// What `recorder` has been handed, by hook name.
fn names(recorder: &hyscribe_testkit::hooks::Recorder) -> Vec<String> {
    recorder
        .fired()
        .into_iter()
        .map(|(hook, ..)| hook)
        .collect()
}

/// A recorder with every hook attached, and the dispatcher it is.
fn watched() -> (
    Arc<hyscribe_testkit::hooks::Recorder>,
    Arc<dyn hyscribe_model::hooks::Dispatch>,
) {
    let recorder = hyscribe_testkit::hooks::Recorder::new(&[], &[]);
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
    (recorder, dispatch)
}

/// A message of a kind that carries a key or a link is kept from the hooks
/// that carry its text: they never see it, and only the sender's filters,
/// which hold none of it, run. Any other kind runs them all, in WordPress's
/// order, core's own `wp_mail_content_type` call among them.
#[tokio::test]
async fn a_message_with_a_key_or_a_link_is_kept_from_the_hooks_that_carry_it() {
    let off = mailer(&hyscribe_config::Mail::default(), Arc::new(ExtHooks));
    let sent = |kind: &'static str| {
        let (recorder, dispatch) = watched();
        let off = &off;
        async move {
            let send = off.wp_mail(mail(b"a@example.test", b"Hi", b""), kind, true);
            let sent = hyscribe_model::hooks::within(Some(dispatch), send).await;
            (sent, names(&recorder))
        }
    };
    let open = [
        "wp_mail",
        "wp_mail_content_type",
        "pre_wp_mail",
        "wp_mail_from",
        "wp_mail_from_name",
        "wp_mail_content_type",
        "wp_mail_charset",
        "wp_mail_failed",
    ];
    assert_eq!(
        sent("extension").await,
        (false, open.map(String::from).to_vec())
    );
    let closed = [
        "wp_mail_from",
        "wp_mail_from_name",
        "wp_mail_content_type",
        "wp_mail_charset",
    ];
    for kind in [
        "retrieve_password",
        "wp_new_user_notification",
        "anything else",
    ] {
        assert_eq!(
            sent(kind).await,
            (false, closed.map(String::from).to_vec()),
            "{kind}"
        );
    }
}

/// Answers each filter as it was handed and, once, mails from inside the
/// first `wp_mail` callback, as an extension that mails from its own filter.
struct Nested {
    mailer: std::sync::OnceLock<Arc<Mailer>>,
    fired: Mutex<Vec<String>>,
    inner: Mutex<Vec<bool>>,
}

impl hyscribe_model::hooks::Dispatch for Nested {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(
        &self,
        hook: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        self.fired.lock().unwrap().push(hook.into());
        if hook == "wp_mail" {
            let mailer = self.mailer.get().unwrap().clone();
            let handle = tokio::runtime::Handle::current();
            let mail = mail(b"b@example.test", b"Inner", b"");
            let sent = tokio::task::block_in_place(|| {
                handle.block_on(mailer.wp_mail(mail, "extension", true))
            });
            self.inner.lock().unwrap().push(sent);
        }
        value
    }

    fn action(&self, hook: &str, args: &[hyscribe_phpser::Value]) {
        self.filter(hook, hyscribe_phpser::Value::Null, args);
    }
}

/// A message mailed from inside a mail hook's callback is checked and sent
/// as any other, but fires no hooks of its own, so a callback that mails from
/// its `wp_mail` filter, its `wp_mail_failed` action, or the filters of the
/// message it sends, cannot loop.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_mailed_from_a_hook_fires_no_hooks() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let nested = Arc::new(Nested {
        mailer: std::sync::OnceLock::new(),
        fired: Mutex::new(Vec::new()),
        inner: Mutex::new(Vec::new()),
    });
    let mailer = Arc::new(mailer(&plain(port), Arc::new(ExtHooks)));
    assert!(nested.mailer.set(mailer.clone()).is_ok());
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = nested.clone();
    let send = mailer.wp_mail(mail(b"a@example.test", b"Outer", b""), "extension", true);
    assert!(hyscribe_model::hooks::within(Some(dispatch), send).await);
    // Both messages left; the hooks ran once, for the outer one.
    assert_eq!(*nested.inner.lock().unwrap(), [true]);
    assert_eq!(told.lock().unwrap().data.len(), 2);
    let fired = nested.fired.lock().unwrap().clone();
    let outer = [
        "wp_mail",
        "wp_mail_content_type",
        "pre_wp_mail",
        "wp_mail_from",
        "wp_mail_from_name",
        "wp_mail_content_type",
        "wp_mail_charset",
        "wp_mail_succeeded",
    ];
    assert_eq!(fired, outer);
    // The mark is gone once the callback returns.
    assert!(!crate::ext_hooks::inside());
}

/// A message nobody waits for tells the hooks of the request that mailed
/// it, when the relay has answered: sent, or refused.
#[tokio::test]
async fn a_message_nobody_waits_for_tells_its_request_s_hooks_once_the_relay_answers() {
    for (rcpt, last) in [
        ("250 ok\r\n", "wp_mail_succeeded"),
        ("550 5.1.1 no\r\n", "wp_mail_failed"),
    ] {
        let (port, _) = sink(Sink::Plain, rcpt).await;
        let mailer = mailer(&plain(port), Arc::new(ExtHooks));
        let (recorder, dispatch) = watched();
        let send = mailer.wp_mail(mail(b"a@example.test", b"Hi", b""), "extension", false);
        assert!(hyscribe_model::hooks::within(Some(dispatch), send).await);
        for _ in 0..100 {
            if names(&recorder).last().map(String::as_str) == Some(last) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(names(&recorder).last().map(String::as_str), Some(last));
        let fired = recorder.fired();
        let told = fired.last().unwrap();
        if last == "wp_mail_failed" {
            let hyscribe_phpser::Value::Object { class, properties } = &told.2[0] else {
                panic!("{:?}", told.2);
            };
            assert_eq!(class, b"WP_Error");
            let message = properties[0].1.get_path(&["wp_mail_failed"]).unwrap();
            assert_eq!(
                message.as_array().unwrap()[0].1.as_bytes(),
                Some(&b"refused, 550"[..])
            );
        }
    }
    // A kind that carries a key tells no one.
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let mailer = mailer(&plain(port), Arc::new(ExtHooks));
    let (recorder, dispatch) = watched();
    let send = mailer.wp_mail(
        mail(b"a@example.test", b"Hi", b""),
        "retrieve_password",
        false,
    );
    assert!(hyscribe_model::hooks::within(Some(dispatch), send).await);
    for _ in 0..100 {
        if told.lock().unwrap().data.len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        !names(&recorder)
            .iter()
            .any(|hook| hook.starts_with("wp_mail_s") || hook == "wp_mail_failed")
    );
}

/// An extension whose `wp_mail_succeeded` callback mails and waits for it.
struct Echo(Arc<Mailer>, Mutex<Vec<bool>>);

impl hyscribe_model::hooks::Dispatch for Echo {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_mail_succeeded"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        value
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {
        let mail = mail(b"b@example.test", b"Echo", b"");
        let handle = tokio::runtime::Handle::current();
        let sent = handle.block_on(self.0.wp_mail(mail, "extension", true));
        self.1.lock().unwrap().push(sent);
    }
}

/// The relay goes on while the hooks are told of a message nobody waits for:
/// a callback that mails has its own message sent, not timed out.
#[tokio::test]
async fn a_callback_told_of_a_message_does_not_hold_the_relay() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let mailer = Arc::new(mailer(&plain(port), Arc::new(ExtHooks)));
    let echo = Arc::new(Echo(mailer.clone(), Mutex::default()));
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = echo.clone();
    let send = mailer.wp_mail(mail(b"a@example.test", b"Hi", b""), "extension", false);
    assert!(hyscribe_model::hooks::within(Some(dispatch), send).await);
    for _ in 0..100 {
        if !echo.1.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(*echo.1.lock().unwrap(), [true]);
    assert_eq!(told.lock().unwrap().data.len(), 2);
}

/// Hooks run off the async workers where the runtime has several, and where
/// it has one, in place.
#[tokio::test(flavor = "multi_thread")]
async fn the_hooks_run_in_place_or_off_the_workers() {
    assert_eq!(super::blocking(|| 7), 7);
    let single = std::thread::spawn(|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async { super::blocking(|| 8) })
    });
    assert_eq!(single.join().unwrap(), 8);
    assert_eq!(super::blocking(|| 9), 9);
}

/// A `Reply-To` or recipient that is no address is left out and the message
/// sent, as `wp_mail()` goes on past what PHPMailer refuses.
#[tokio::test]
async fn an_address_that_is_none_is_left_out() {
    let (port, told) = sink(Sink::Plain, "250 ok\r\n").await;
    let mailer = mailer(&plain(port), Arc::new(Recorder::default()));
    let headers: [&[u8]; 3] = [
        b"Reply-To: [your-email]\n",
        b"Reply-To: \xff\n",
        b"Reply-To: not an address, r@example.test\n",
    ];
    for headers in headers {
        let message = mail(b"not an address, a@example.test, \xff", b"Hi", headers);
        assert!(mailer.wp_mail(message, "test", true).await);
    }
    let told = told.lock().unwrap();
    let replies: Vec<_> = told.data.iter().map(|d| header(d, "Reply-To")).collect();
    assert_eq!(replies, [None, None, Some("r@example.test".into())]);
    for data in &told.data {
        assert_eq!(header(data, "To").unwrap(), "a@example.test");
    }
}
