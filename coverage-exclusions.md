# Coverage exclusions

Every piece of shipped code that is excluded from the 100% coverage gate ([ADR 0007](docs/adr/0007-full-test-coverage.md)) is listed here with its reason. An exclusion needs `#[cfg_attr(coverage_nightly, coverage(off))]` on the item and review.

| File | Item | Reason | Reviewed |
| --- | --- | --- | --- |

None so far.

## Not measured

- `crates/*/tests/`: integration test files. Their only unexecuted code is failure reporting, which runs when a test fails
- `fuzz/`: fuzz targets, run by the fuzzer rather than the test suite
- Code compiled only for macOS: the coverage gate runs on Linux, so it never sees it. The only such item is the constant `SYSTEM` for `target_os = "macos"` in `crates/hyscribe-admin/src/site_health.rs` (the build target's name on Site Health), which holds no code to run; the macOS job of CI compiles it for both architectures. New macOS-only code needs a reason here and a test on the macOS runner
- Code compiled only for Windows (`#[cfg(windows)]`), for the same reason: the Windows job of CI compiles it with clippy and runs the tests of the crates that need no database. Each item is the Windows side of a Unix item the gate covers, kept small: `crates/hyscribe-service/src/windows.rs` (the stop requests' named pipe, tested by `stop_requests_come_through_the_pipe` and the service's lifecycle tests on the runner) and, in `hyscribe-service/src/lib.rs`, `lock_file`, `read_pid`, `write_at_start`, `pid_lock`, `background`, `signaller`, `listen`, `Shutdown::wait`, `effective_uid` and `disk_free`; `check_permissions` and `db_host` in `crates/hyscribe-config/src/lib.rs` (tested by `refuses_a_socket_host` and `permission_check_reports_missing_file` on the runner); `random_bytes` in `crates/hyscribe-auth/src/lib.rs` (the auth tests on the runner); `version` in `crates/hyscribe-ext/src/runtime.rs` and the clock's `ran` in `crates/hyscribe-ext/src/clock.rs` (wall time stands in for a thread's CPU time, ADR 0022's 2026-11-30 amendment; the extension host's tests on the runner); `portable` and `relative` in `crates/hyscribe-http/src/uploads.rs`; the `#[cfg(not(unix))]` `Local::open` in `crates/hyscribe-http/src/uploads/store.rs`; `env_mode` in `crates/hyscribe-http/src/admin.rs`; `echo_off` and `restore` in `crates/hyscribe/src/setup.rs`; the constant `SYSTEM` for Windows in `crates/hyscribe-admin/src/site_health.rs`. New Windows-only code needs a reason here and a test on the Windows runner

## Mutants excluded

Mutants that no input tells apart from the code, each searched for one that does, and excluded in `.cargo/mutants.toml`. `#[mutants::skip]` would need the `mutants` crate, which cargo vet has not audited.

| File | Item | Reason |
| --- | --- | --- |
| `crates/hyscribe-render/src/text_diff.rs` | `chunks` | The number of chunks `_diag()` splits into changes its speed, not the subsequence it finds: 800,000 random pairs gave no other table |
| `crates/hyscribe-render/src/text_diff.rs` | `corresponding_end` | When `$j` meets `$other_len`, both ends leave the run where the forward slide put it |
| `crates/hyscribe-image/src/classic.rs` | `save` (scale ratio bounds) | `<` against `<=` on the difference of two ratios rounded to hundredths from the bound 0.1: the differences of floats such as 1.33 and 1.23 are 0.10000000000000009 or 0.09999999999999987, never exactly 0.1, so no scale of a corpus image tells them apart |
| `crates/hyscribe-image/src/getid3/mp3.rs` | `within_a_percent` | `<` against `<=`: a Xing or VBRI header's bitrate is a byte count over a frame count by a sample rate over 576 or 1152, none of which make it exactly one percent from a frame's bitrate |
| `crates/hyscribe-image/src/pixels.rs` | `window` | The triangle filter weighs the samples at the window's edges 0: moving either edge outwards by the half pixel adds weights of 0, and inwards by it drops them, so no image resizes otherwise |
| `crates/hyscribe-image/src/pixels.rs` | `plan_turn` (bounds) | An angle of exactly -45 or 45 is a free turn whether it is kept or moved a quarter turn, and the shear of a negated or halved-and-wrapped angle has the same absolute value or, for `% 2.0` of an angle under 2, the same value: the mutants return the same turn. A shear is never exactly `EPSILON` in floats, so `<` against `<=` there changes nothing |
| `crates/hyscribe-image/src/pixels.rs` | `turned_size` (corner arithmetic) | The four corners of a rectangle are symmetric about its centre, so turning them the other way, or reflecting each through the centre, leaves the least and most of each axis and so the canvas: 1,872 recorded sizes cannot tell the mutants from the code |
| `crates/hyscribe-image/src/pixels.rs` | `Pixels::turn` | `>` against `>=` on the covered weight of 1e-9: a sum of products of floats from bilinear weights is never exactly 1e-9 |
| `crates/hyscribe-rest/src/posts/write.rs` | `finish` (context of an edit) | The edit's answer takes its context where the HTTP layer renders it: the mutant that always keeps the request's own context passes this crate's tests and fails the media edit golden of `hyscribe-http` over 136 recorded requests |
| `crates/hyscribe-write/src/posts/registered.rs` | `rows_filtered` (always true) | It only spares a save no extension filters the building of `$postarr`, which `prepare` then drops: the mutant stores the same row |
| `crates/hyscribe-render/src/text_diff.rs` | `up` | Only its first row's count is ever reached: 800,000 random pairs gave no other table |
| `crates/hyscribe-render/src/site.rs` | `Site::viewer` | The default, a site without users, is a visitor, which is what `Viewer::default()` gives: the mutant returns the same value |
| `crates/hyscribe-render/src/site.rs` | `Site::extension_scripts` | The default, a site without extensions, prints no script, which is what `vec![]` gives: the mutant returns the same value |
| `crates/hyscribe-render/src/site.rs` | `Site::rendered_styles` | The default, a site without extensions, has no style enqueued in a template, which is what `vec![]` gives: the mutant returns the same value |
| `crates/hyscribe-render/src/site.rs` | `Site::custom_css_post` | The default, a site with no Additional CSS post, answers an empty content, which is what `vec![]` gives: the mutant returns the same value |
| `crates/hyscribe-render/src/site.rs` | `Site::registered_templates` | Both `Arc::default()` and `Arc::new(vec![])` return a fresh shared empty vector, as asserted by `registered_templates_come_after_saved_ones_and_files` |
| `crates/hyscribe-render/src/site.rs` | `Site::loop_query`, `Site::nickname`, `Site::plugin_patterns` | The defaults, a site without extensions or users, answer their types' default values (`LoopFound::default()`, an empty nickname, `Arc::default()`), which is what the mutants return |
| `crates/hyscribe-render/src/site.rs` | `Site::post_types`, `Site::taxonomies` | The defaults, a site without extensions, register none, which is what an empty leaked list gives: the mutant returns the same value |
| `crates/hyscribe-render/src/classic/text.rs` | `numeric` (`&&` to `\|\|`) | The two checks keep out "inf" and "nan", which fail both. `str::parse::<f64>()` reads nothing else that fails one: a number needs a digit, and next to one it takes only digits, a point, an exponent and signs |
| `crates/hyscribe-render/src/classic/text.rs` | `round_half_up` (`<` to `<=`) | Only a number equal to zero tells them apart, and it rounds to zero, which the second half of the condition, `rounded > 0.0`, refuses |
| `crates/hyscribe-render/src/site.rs` | `Site::previewed_items` | The default, a site no Customizer preview changes, has none, which is what an empty leaked list gives: the mutant returns the same value |
| `crates/hyscribe-admin/src/dashboard.rs`, `crates/hyscribe-admin/src/admin_bar.rs` | `DashboardSite::extension_widgets`, `BarSite::extension_nodes` | The defaults return empty vectors for a site without extensions, exactly as `vec![]` does |
| `crates/hyscribe-admin/src/page.rs` | `PageSite::canvas_assets`, `PageSite::extension_block_styles` | The defaults, a site without extensions, have no styles of the editor alone and no block styles, which is what `vec![]` gives: the mutant returns the same value |
| `crates/hyscribe-model/src/hooks.rs` | `Dispatch::shortcode_tags`, `Dispatch::block_names`, `Dispatch::block_pieces`, `Dispatch::taxonomies`, `Dispatch::rewritten`, `Dispatch::widget_forms`, `Dispatch::settings`, `Dispatch::policy_content` | The defaults, a dispatcher whose extensions add no shortcode, block, block piece, taxonomy, rewrite rule, widget form, setting or privacy text, list none, which is what `vec![]` gives: the mutant returns the same value |
| `crates/hyscribe-theme-json/src/lib.rs` | `Memo::clone` | A copy of the derived values starts empty, which is what `Memo::default()` gives: the mutant returns the same value |
| `crates/hyscribe-storage/src/minio.rs` | the whole file | The test harness that reads where `db.sh up` put the MinIO and Azurite containers: only tests call it, and a wrong answer stops the test that asked |
| `crates/hyscribe-storage/src/lib.rs` | `fuzzing::xml`, `fuzzing::credentials` | They return nothing and assert inside: only the fuzz targets `storage_xml` and `storage_credentials` give them input that reaches the asserts |
| `crates/hyscribe-http/src/uploads/range.rs` | `fuzz` | It returns nothing and asserts inside: only the fuzz target `upload_range` gives it input that reaches the assert |
| `crates/hyscribe-http/src/uploads/download.rs` | `fuzz` | It returns nothing and asserts inside: only the fuzz target `download_range` gives it input that reaches the assert |
| `crates/hyscribe-ext/src/items.rs` | `every_field` | A pure compile-time destructuring guard: it is never called by the extension at run time (a test calls it only so that coverage counts it), nothing reads the names it lists, and it names every field of the grants and of the tables without `..` so that a field added to either stops the build there; no test input can tell its body from `()` |
| `crates/hyscribe-ext/src/asset_file.rs` | `Reader::number` (`||` against `&&`) | After a whole number the file's grammar allows white space, a comment, `,`, `=>` or a closing bracket and nothing else, so a number followed by a letter, digit, `.` or `_` fails to read whether or not the number's own check refuses it: no input tells them apart |
| `crates/hyscribe-image/src/steps.rs` | `run` | `>=` against `>` where the time of an extension's edit is up: `Instant::now()` is never exactly the limit's nanosecond, so no input tells them apart |
| `crates/hyscribe-http/src/uploads/serve.rs` | `Streamed::poll_frame` | `>` against `>=` in the idle cut off: `Instant::elapsed()` is never exactly the limit's nanosecond, so no input tells them apart |
| `crates/hyscribe-http/src/admin/saves.rs` | `Acting::added_image_sizes` | The trait's default answers no sizes: `Vec::new()` and `vec![]` are the same value |
| `crates/hyscribe-rest/src/lib.rs` | `Site::packaged_themes`, `Site::nav_menus`, `Site::extension_block_styles`, `Site::extension_variations` | The trait's defaults answer nothing, as asserted by `site_without_registered_objects_uses_default`: `Vec::new()` and `vec![]` are the same value |
| `crates/hyscribe-http/src/admin/saves/customize/menus.rs` | `Update::saved`, `Publishing::menu`, `Publishing::item` | `<` against `<=` and `>` against `>=` where the number of a menu or an item is compared with 0: `menus::find` answers no setting numbered 0, so none that is saved has that number |
