// SPDX-License-Identifier: AGPL-3.0-or-later

//! WordPress's REST hooks at their points (ADR 0013), through the hook
//! points every subsystem shares.

use hyscribe_model::hooks::{Unrun, checked, unserved};
pub(crate) use hyscribe_model::hooks::{apply_filters, apply_filters_truthy, do_action};

use crate::taxonomies::forbidden;
use crate::{Context, RestError};

/// The hooks that answer or refuse a request in PHP, whose arguments the host
/// does not give a callback.
const UNSERVED: [&str; 5] = [
    "rest_authentication_errors",
    "rest_endpoints",
    "rest_pre_dispatch",
    "rest_request_before_callbacks",
    "rest_dispatch_request",
];

/// Refuses a request, and each request of its batch with it, that a check of
/// an extension on [`UNSERVED`] cannot run over.
pub(crate) fn admitted(context: &Context) -> Result<(), RestError> {
    let mut hooks = UNSERVED.iter();
    hooks.try_for_each(|hook| served(context, hook))
}

/// Refuses a comment's save that `rest_preprocess_comment` cannot run over.
pub(crate) fn preprocess_comment(context: &Context) -> Result<(), RestError> {
    served(context, "rest_preprocess_comment")
}

fn served(context: &Context, hook: &str) -> Result<(), RestError> {
    unserved(hook).map_err(|Unrun| forbidden(context))
}

/// `rest_pre_insert_{$name}` of what a request saves, which is refused where
/// an extension's check of it cannot run.
pub(crate) fn pre_insert<T: 'static>(
    context: &Context,
    name: &str,
    save: T,
    params: &crate::Params,
) -> Result<T, RestError> {
    let hook = format!("rest_pre_insert_{name}");
    let (save, ran) = checked(&hook, || apply_filters(&hook, save, &[params]));
    ran.map(|()| save).map_err(|Unrun| forbidden(context))
}
