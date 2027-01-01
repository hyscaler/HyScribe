// SPDX-License-Identifier: AGPL-3.0-or-later

//! PHP `serialize()` and `unserialize()` for WordPress data.
//!
//! WordPress stores arrays and objects in options and meta as PHP serialized
//! strings. This crate reads and writes that format with two guarantees:
//!
//! - **Data only.** Serialized objects, `Serializable` payloads and enums are
//!   kept as opaque values. Nothing is ever instantiated, so the PHP object
//!   injection bug class cannot exist here.
//! - **Byte-exact round trips.** For any input produced by PHP's `serialize()`,
//!   `encode(&decode(input)?) == input`. Floats keep their original text so
//!   values written with any `serialize_precision` survive unchanged.
//!
//! [`is_serialized`] and [`maybe_unserialize`] reproduce the WordPress
//! functions of the same name.

mod base64;
mod cast;
mod decode;
mod encode;
mod error;
mod float;
mod json;
mod md5;
mod natcmp;
mod nav_menu_data;
mod preg;
mod query;
mod replace;
mod value;
mod wp;

pub use base64::{base64_decode, base64_encode};
pub use cast::{
    absint, float_to_string, is_empty_string, isset, string_to_float, string_to_number,
};
pub use decode::{MAX_DEPTH, decode, unserialize};
pub use encode::encode;
pub use error::{Error, ErrorKind};
pub use float::Float;
pub use json::{
    JSON_MAX_DEPTH, JsonError, json_decode, json_decode_bounded, json_decode_checked,
    json_decode_objects, json_decode_substituting, json_encode, json_encode_hex_amp,
    json_encode_localized, json_encode_pretty, json_encode_pretty_slashes, json_encode_script_data,
    json_encode_unescaped, json_localize,
};
pub use md5::{bin2hex, hash_equals, hash_hmac_md5, md5, md5_raw};
pub use natcmp::strnatcasecmp;
pub use nav_menu_data::{MAX_FIELDS, MAX_PATH, nav_menu_data_sets, wp_expand_nav_menu_post_data};
pub use preg::{Captures, Pattern};
pub use query::{
    MAX_INPUT_VARS, add_query_arg, add_query_values, build_query, parse_str, rawurldecode,
    rawurlencode, rawurlencode_deep, register_pairs, remove_query_arg, urldecode, urlencode,
    urlencode_deep,
};
pub use replace::{NESTING, Replacer, Rewrite};
pub use value::{Key, Value, array_merge, lookup, wp_array_set};
pub use wp::{
    Maybe, addslashes, is_serialized, maybe_unserialize, php_trim, stripslashes, wp_basename,
    wp_parse_id_list, wp_slash,
};
