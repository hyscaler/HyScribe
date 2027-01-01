// SPDX-License-Identifier: AGPL-3.0-or-later

//! The SMTP relay through `lettre` (ADR 0016), the only module that uses
//! it: the message built and encoded by the library, the relay's
//! certificate checked against the host's store for `SMTP_HOST`.

use std::collections::BTreeSet;
use std::time::Duration;

use hyscribe_config::{Smtp, SmtpTls};
use lettre::message::header::{
    ContentDisposition, ContentTransferEncoding, ContentType, HeaderName, HeaderValue,
};
use lettre::message::{Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, CertificateStore, Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::transport::smtp::{AsyncSmtpTransport, Error};
use lettre::{Address, AsyncTransport, Message, Tokio1Executor};

use crate::mailer::{Outgoing, Recipient};
use crate::unsubscribe::ONE_CLICK;

/// The longest a whole SMTP conversation takes.
pub(crate) const LIMIT: Duration = Duration::from_secs(30);

/// The relay every message goes to.
pub(crate) struct Relay {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    /// The time a conversation may take.
    pub(crate) limit: Duration,
}

impl Relay {
    /// The relay of `smtp`, greeting it as `ehlo`; with TLS its
    /// certificate must be `name`'s, from one of `roots` (DER).
    pub(crate) fn new(
        smtp: &Smtp,
        name: &str,
        roots: &[Vec<u8>],
        ehlo: &str,
    ) -> Result<Relay, Error> {
        let parameters = || {
            let roots = roots
                .iter()
                .filter_map(|der| Certificate::from_der(der.clone()).ok());
            let builder = TlsParameters::builder(name.to_string());
            let builder = roots.fold(
                builder.certificate_store(CertificateStore::None),
                lettre::transport::smtp::client::TlsParametersBuilder::add_root_certificate,
            );
            builder.build_rustls()
        };
        let tls = match smtp.tls {
            SmtpTls::StartTls => Tls::Required(parameters()?),
            SmtpTls::Tls => Tls::Wrapper(parameters()?),
            SmtpTls::None => Tls::None,
        };
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host)
            .port(smtp.port)
            .tls(tls)
            .hello_name(ClientId::Domain(ehlo.to_string()))
            .timeout(Some(LIMIT));
        if let Some((user, password)) = &smtp.login {
            let password = password.expose().to_string();
            builder = builder.credentials(Credentials::new(user.clone(), password));
        }
        Ok(Relay {
            transport: builder.build(),
            limit: LIMIT,
        })
    }

    /// Sends `message`: the relay's reply code, else the error's code and
    /// kind, never its text, which can echo the message.
    pub(crate) async fn deliver(&self, message: &Message) -> Result<String, String> {
        match tokio::time::timeout(self.limit, self.transport.send(message.clone())).await {
            Ok(Ok(response)) => Ok(response.code().to_string()),
            Ok(Err(err)) => {
                let code = err
                    .status()
                    .map_or_else(|| "no reply".into(), |code| code.to_string());
                let kind = if err.is_permanent() {
                    "refused"
                } else if err.is_transient() {
                    "deferred"
                } else {
                    "connection failed"
                };
                Err(format!("{kind}, {code}"))
            }
            Err(_) => Err("timed out".into()),
        }
    }
}

/// `message` as the library builds it, from `out`'s checked fields, its
/// ID at `domain`; none when it has no recipient or the library refuses the
/// sender's address. One it refuses among the others is left out.
pub(crate) fn message(out: &Outgoing, id: &str) -> Option<Message> {
    let from: Address = out.from.parse().ok()?;
    let name = Some(out.from_name.clone()).filter(|name| !name.is_empty());
    let mut builder = Message::builder()
        .from(Mailbox::new(name, from))
        .subject(out.subject.clone())
        .message_id(Some(id.to_string()));
    for to in out.to.iter().filter_map(mailbox) {
        builder = builder.to(to);
    }
    for reply_to in out.reply_to.iter().filter_map(mailbox) {
        builder = builder.reply_to(reply_to);
    }
    if let Some(unsubscribe) = &out.unsubscribe {
        let list = HeaderName::new_from_ascii_str("List-Unsubscribe");
        builder = builder.raw_header(HeaderValue::new(list, unsubscribe.addresses.clone()));
        if unsubscribe.one_click {
            let post = HeaderName::new_from_ascii_str("List-Unsubscribe-Post");
            builder = builder.raw_header(HeaderValue::new(post, ONE_CLICK.into()));
        }
    }
    let kind = if out.html {
        ContentType::TEXT_HTML
    } else {
        ContentType::TEXT_PLAIN
    };
    let part = SinglePart::builder()
        .header(kind)
        .header(ContentTransferEncoding::QuotedPrintable)
        .body(out.body.clone());
    // PHPMailer attaches a file named twice once.
    let mut paths = BTreeSet::new();
    let files = out
        .attachments
        .iter()
        .filter(|file| paths.insert(&file.path));
    let files: Vec<_> = files.filter_map(|f| Some((f, f.bytes.as_ref()?))).collect();
    if files.is_empty() {
        return builder.singlepart(part).ok();
    }
    let mut parts = MultiPart::mixed().singlepart(part);
    for (file, bytes) in files {
        let (mut kind, name) = (file.kind().to_string(), file.name());
        // The disposition holds a name this one has no quoting for.
        if name.is_ascii() && !name.contains(['"', '\\']) {
            kind.push_str(&format!("; name=\"{name}\""));
        }
        let kind = ContentType::parse(&kind).ok()?;
        let attached = SinglePart::builder()
            .header(kind)
            .header(ContentTransferEncoding::Base64)
            .header(ContentDisposition::attachment(file.name()))
            .body(bytes.to_vec());
        parts = parts.singlepart(attached);
    }
    builder.multipart(parts).ok()
}

/// `recipient` through the library's address parser.
pub(crate) fn mailbox(recipient: &Recipient) -> Option<Mailbox> {
    let address: Address = recipient.address.parse().ok()?;
    let name = Some(recipient.name.clone()).filter(|name| !name.is_empty());
    Some(Mailbox::new(name, address))
}
