// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe search-replace`: the old address of a site replaced by its new
//! one in the content, meta, options and links of the core tables, as
//! `wp search-replace` does it (`hyscribe_phpser::Replacer`). It lists what
//! it would change unless told to `--apply`, writes in transactions of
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
    let columns = selected(args, prefix)?;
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
            let mut found = Vec::new();
            for column in columns {
                let scanned = scan(&writer, column, &replacer, args.apply).await;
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

/// The columns the arguments name: every one of the core tables, but those
/// of `--skip-columns` and `guid`, unless `--tables` limits them.
fn selected(args: &Args, prefix: &str) -> Result<Vec<&'static SearchColumn>, String> {
    let mut tables = Vec::new();
    for name in &args.tables {
        let bare = name.strip_prefix(prefix).unwrap_or(name);
        let table = Table::named(bare).ok_or_else(|| {
            format!("{name} is not a core table: only the core tables are searched")
        })?;
        tables.push(table);
    }
    for name in &args.skip_columns {
        if !SEARCH_COLUMNS
            .iter()
            .any(|column| column.column == name.as_str())
        {
            let all: Vec<_> = SEARCH_COLUMNS.iter().map(|column| column.column).collect();
            return Err(format!(
                "{name} is not a column that is searched: {}",
                all.join(", ")
            ));
        }
    }
    let wanted = |column: &&SearchColumn| {
        (tables.is_empty() || tables.contains(&column.table))
            && !args
                .skip_columns
                .iter()
                .any(|skip| skip.as_str() == column.column)
            && (args.include_guid || !column.identity)
    };
    Ok(SEARCH_COLUMNS.iter().filter(wanted).collect())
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
fn report(prefix: &str, args: &Args, found: &[(&SearchColumn, Found)]) -> String {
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
        let table = column.table.name();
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
