// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe search-replace`: the old address of a site replaced by its new
//! one in the content, meta, options and links of the core tables, as
//! `wp search-replace` does it (`hyscribe_phpser::Replacer`). It lists what
//! it would change unless told to `--apply`, takes a plugin's table only
//! where `--tables` names it, writes in transactions of
//! [`BATCH`] rows, leaves `guid` alone unless asked and only ever runs
//! from the command line, never from a request or an extension.

use hyscribe_config::Config;
use hyscribe_db::cache::Table;
use hyscribe_db::{SEARCH_COLUMNS, SearchColumn, Writer};
use hyscribe_phpser::{Replacer, Rewrite};

/// Rows read, and written when applying, in one transaction.
const BATCH: usize = 500;

/// How many IDs of the values left as they are the report names.
const NAMED: usize = 10;

/// What the command line asked.
pub(crate) struct Args {
    pub(crate) old: String,
    pub(crate) new: String,
    pub(crate) apply: bool,
    pub(crate) tables: Vec<String>,
    pub(crate) skip_columns: Vec<String>,
    pub(crate) include_guid: bool,
}

/// What one column held.
#[derive(Default)]
struct Found {
    rows: u64,
    replaced: u64,
    /// The rows whose value holds the old text where it cannot be rewritten
    /// safely, or would not fit its column, so it was left as it is.
    skipped: Vec<u64>,
}

/// Replaces the address in the site's core tables and says what changed, or
/// what would, without `--apply`.
pub(crate) fn run(config: &Config, args: &Args) -> Result<String, String> {
    let prefix = config.database.prefix.as_str();
    let replacer = Replacer::new(&args.old, &args.new)
        .filter(|_| args.old != args.new)
        .ok_or("the old and the new text must differ, and the old text cannot be empty")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(crate::failed("cannot start the runtime".into()));
    let found = runtime.and_then(|runtime| {
        runtime.block_on(async {
            let writer = Writer::open(&config.database, config.mode).await;
            let writer = writer.map_err(|err| format!("cannot open the writer: {err}"))?;
            let Some(writer) = writer else {
                return Err(
                    "shadow mode writes nothing: set MODE=primary to search and replace".into(),
                );
            };
            let plugins = plugin_columns(&writer, args, prefix).await?;
            let mut found = Vec::new();
            for column in selected(args, prefix, plugins)? {
                let scanned = scan(&writer, &column, &replacer, args.apply).await;
                found.push((column, scanned.map_err(|err| stopped(err, args.apply))?));
            }
            Ok::<_, String>(found)
        })
    });
    if args.apply {
        hyscribe_db::cache::flush(&config.database);
    }
    found.map(|found| report(prefix, args, &found))
}

/// Why a run stopped, and that an applied one left the site half moved.
fn stopped(err: String, apply: bool) -> String {
    match apply {
        true => format!(
            "{err}\nThe run stopped part way: the rows it had written stay written. Restore the \
             dump, or run the command again if the new text does not hold the old one"
        ),
        false => err,
    }
}

/// The core table `name` is, with or without the prefix.
fn core_table(name: &str, prefix: &str) -> Option<Table> {
    let bare = name.strip_prefix(prefix).unwrap_or(name);
    Table::named(&bare.to_ascii_lowercase())
}

/// The text columns of the tables `--tables` names that are not core ones.
async fn plugin_columns(
    writer: &Writer,
    args: &Args,
    prefix: &str,
) -> Result<Vec<SearchColumn>, String> {
    let mut columns = Vec::new();
    let named = args.tables.iter();
    for name in named.filter(|name| core_table(name, prefix).is_none()) {
        let bare = name.strip_prefix(prefix).unwrap_or(name);
        if columns
            .iter()
            .any(|column: &SearchColumn| column.table == bare)
        {
            continue;
        }
        let mut write = writer.begin().await.map_err(|err| err.to_string())?;
        let found = write.plugin_columns(bare).await;
        columns.extend(found.map_err(|err| err.to_string())?);
    }
    Ok(columns)
}

/// The columns the arguments name: every one of the core tables, unless
/// `--tables` limits them, and the `plugins`' ones, but those of
/// `--skip-columns` and `guid`.
fn selected(
    args: &Args,
    prefix: &str,
    plugins: Vec<SearchColumn>,
) -> Result<Vec<SearchColumn>, String> {
    let named = |column: &SearchColumn| {
        let tables = args.tables.iter();
        let mut tables = tables.filter_map(|name| core_table(name, prefix));
        args.tables.is_empty() || tables.any(|table| table.name() == column.table)
    };
    let core = SEARCH_COLUMNS.iter().filter(|column| named(column));
    let mut columns: Vec<SearchColumn> = core.cloned().chain(plugins).collect();
    for name in &args.skip_columns {
        let mut known = SEARCH_COLUMNS.iter().chain(&columns);
        if !known.any(|column| column.column == name.as_str()) {
            let mut all: Vec<&str> = Vec::new();
            for column in SEARCH_COLUMNS.iter().chain(&columns) {
                if !all.contains(&column.column.as_ref()) {
                    all.push(&column.column);
                }
            }
            return Err(format!(
                "{name} is not a column that is searched: {}",
                all.join(", ")
            ));
        }
    }
    columns.retain(|column| {
        let skipped = args
            .skip_columns
            .iter()
            .any(|skip| column.column == skip.as_str());
        !skipped && (args.include_guid || !column.identity)
    });
    Ok(columns)
}

/// Goes through `column` in transactions of [`BATCH`] rows, in the order of
/// their IDs, writing the replacements only when applying.
async fn scan(
    writer: &Writer,
    column: &SearchColumn,
    replacer: &Replacer,
    apply: bool,
) -> Result<Found, String> {
    let failed = |err: hyscribe_db::DbError| format!("{}: {err}", column.column);
    let mut found = Found::default();
    let mut after = 0;
    loop {
        let mut write = writer.begin().await.map_err(failed)?;
        let rows = write.rows_holding(column, replacer.searches(), after, BATCH as u64);
        let rows = rows.await.map_err(failed)?;
        let more = rows.len() == BATCH;
        after = rows.last().map_or(after, |row| row.0);
        for (id, stored) in rows {
            match replacer.rewrite(&stored) {
                Rewrite::Unchanged => {}
                Rewrite::Skipped => found.skipped.push(id),
                Rewrite::Changed { value, .. } if !column.holds(&value) => found.skipped.push(id),
                Rewrite::Changed { value, replaced } => {
                    found.rows += 1;
                    found.replaced += replaced;
                    if apply {
                        write.set_column(column, id, &value).await.map_err(failed)?;
                    }
                }
            }
        }
        // A dry run drops its transaction, which rolls back.
        let ended = match apply {
            true => write.commit().await,
            false => Ok(()),
        };
        if ended.is_err() || !more {
            return ended.map(|()| found).map_err(failed);
        }
    }
}

/// What the run found, column by column.
fn report(prefix: &str, args: &Args, found: &[(SearchColumn, Found)]) -> String {
    let mut text =
        String::from("This command makes no backup of the database: dump it before applying.\n");
    let mut total = (0, 0, 0);
    for (column, found) in found {
        total.0 += found.rows;
        total.1 += found.replaced;
        total.2 += found.skipped.len();
        if found.rows == 0 && found.skipped.is_empty() {
            continue;
        }
        let table = &column.table;
        text.push_str(&format!(
            "{prefix}{table}.{}: {} rows, {} replacements\n",
            column.column, found.rows, found.replaced
        ));
        if !found.skipped.is_empty() {
            let named: Vec<_> = found
                .skipped
                .iter()
                .take(NAMED)
                .map(u64::to_string)
                .collect();
            let more = found.skipped.len().saturating_sub(NAMED);
            text.push_str(&format!(
                "  {} values hold the address where it cannot be rewritten safely and were \
                 left as they are, rows {}{}\n",
                found.skipped.len(),
                named.join(", "),
                if more == 0 {
                    String::new()
                } else {
                    format!(" and {more} more")
                }
            ));
        }
    }
    text.push_str(&format!(
        "Total: {} rows, {} replacements, {} values left as they are.\n",
        total.0, total.1, total.2
    ));
    text.push_str(if args.apply {
        "Written. The service's object cache is emptied on its next read.\n"
    } else {
        "Dry run, nothing was written. Run again with --apply to write these changes.\n"
    });
    text
}
