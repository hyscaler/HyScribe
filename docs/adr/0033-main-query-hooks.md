# 0033: The main query's hooks for extensions

- Status: Proposed
- Date: 2026-12-15

## Context

Shop and catalogue plugins change the main query of a page. WooCommerce's `WC_Query` is the reference case: on `pre_get_posts` it sets query vars (`orderby`, `order`, `meta_key`, `posts_per_page`, `tax_query` for the `product_visibility` exclusions and hidden out of stock items, `post__in`), and on `posts_clauses` it adds a `LEFT JOIN` to its `wc_product_meta_lookup` table and replaces the `ORDER BY` to sort by price, popularity or rating, or adds a `WHERE` condition for the price filter. In PHP those clauses are SQL text the plugin builds and WordPress pastes into its query.

HyScribe never runs SQL text an extension builds (ADR 0006). ADR 0025 gives extensions a guarded `$wpdb`: statements parsed, checked against the extension's grants and rebuilt with every value bound. The main query is the host's own statement, made by `hyscribe-db` from fixed fragments, so an extension cannot hand it text, but it needs to say the same things.

## Decision

The hooks cross under their WordPress names and argument order, and an extension changes the query through typed calls of a new `main-query` interface, valid only while one of the hooks runs for the main query of a front end request.

### The hooks

- `pre_get_posts` (an action) fires first, then the filters `posts_where`, `posts_join`, `posts_orderby` and `posts_clauses`, in the order `WP_Query::get_posts()` applies them. The argument standing in for `$query` is the query vars as an array; a clause filter's value is an empty string (`posts_clauses`: an array of the seven clause names, each empty), and what a callback answers is ignored, since the clauses are changed through the calls below
- Nothing fires when no running extension holds one of them, so a site without such an extension pays nothing. The hooks fire once a page view, under the extension's time budget, as every hook does
- Sticky posts not on the page are fetched without the extension's clauses. PHP fetches them with a query of its own that has the filters on, but that query is not the main query, so a callback guarded by `is_main_query()`, as WooCommerce's are, skips it; ours stand for that guarded case. A callback with no guard would also change the sticky fetch in PHP, which these hooks do not. A query a clause refused finds nothing, but its sticky posts still show on the first page, as PHP shows them when its SQL fails (`sticky-dangling` in `reference/main-query/requests.list`)

### The calls

- `get(name)` and `set(name, value)` are `$query->get()` and `$query->set()`; `set` is served in `pre_get_posts` only, at most 64 vars for each extension, names of at most 64 bytes and values of at most 64 KiB. The vars served are `posts_per_page` (1 to 100), `orderby` and `order` (any order the extension `query` call serves but `relevance`, the database's order (`none`, `false` or an empty list) and, with a `meta_query`, a key outside core's, whichever of the two is set first), `meta_key` set empty, `meta_query` (as the `query` call reads it, its keys under the manifest's meta grants), `tax_query` (first order clauses joined by `AND`, by `term_id`, `term_taxonomy_id` or `slug`, `IN` or `NOT IN`, the taxonomies the extension may read; children only for a category's terms) and `post__in` (post IDs; an empty list changes nothing, as in PHP). Any other var `WP_Query` reads is refused; a var of the extension's own (`wc_query`) is kept, as `WP_Query` keeps it
- `is(flag)` answers the query's conditional tags, including `is_main_query`, `is_home`, `is_front_page`, `is_archive`, `is_search`, `is_feed`, `is_paged`, `is_category`, `is_tag`, `is_tax`, `is_author`, `is_date`, `is_year`, `is_month`, `is_day`, `is_post_type_archive`, `is_singular`, `is_single`, `is_page`, `is_attachment` and `is_404`
- `add-join(table, alias, on, columns, left)` joins one of the extension's granted tables (own, read or write, ADR 0025) on `on = posts.ID`, reading at most 16 named columns. In `posts_join` or `posts_clauses`
- `add-where(column, compare, value)` adds `AND column compare value`: a column of `wp_posts` (but the password and the content) or `alias.column` of one of the extension's own joins; `=`, `!=`, `<>`, `<`, `<=`, `>`, `>=`, `IN`, `NOT IN`, `LIKE`, `NOT LIKE`, `IS NULL` or `IS NOT NULL`; an integer, a float, a text of at most 4096 bytes or a list of at most 1000 of them. In `posts_where` or `posts_clauses`
- `set-orderby(list)` replaces the order with at most 16 columns, each ascending or descending. In `posts_orderby` or `posts_clauses`

### What runs

- For a single post, page or attachment, the main query applies metadata and clause filters. A nonempty `post__in` restricts a slug or path lookup. An explicit `p`, `page_id` or `attachment_id` takes precedence over that list.
- `set_404()` clears the singular flags and preserves the feed flag. A 404 feed applies taxonomy filters too. Only the filtered query supplies feed items. The separate lookup for a canonical redirect checks whether the reader can see the target and cancels a redirect back to the requested URL.
- Each join is a derived table, `(SELECT on AS hs_k, column AS hs_c0, ... FROM {prefix}table) AS hs_jN ON hs_jN.hs_k = {prefix}posts.ID`, whose inner statement is checked by ADR 0025's checker under the extension's policy when it is added, so the grants, the secret columns and the scoped meta rules apply to it as to any statement of the extension. Conditions and orders name the derived table's columns by position, and every value is bound
- An extension names only its own joins. A condition may name a join added later, as `posts_where` runs before `posts_join`; a reference no join of its own answers when the hooks are done refuses all the clauses, reports the fault on the extension, and the query finds nothing, as PHP's query finds nothing when its SQL fails
- At most 8 joins, 64 conditions and one order of 16 columns a query, across the extensions. The query vars apply to the query as core reads them; `posts_per_page` is ignored in feeds, as `WP_Query` uses `posts_per_rss` there

### Checked against PHP

The test extension and the plugin it stands in for make WooCommerce's changes in each state of the option `ext_catalog` (orders by price both ways, popularity and rating through a lookup table, the price filter, a hidden tag by `term_taxonomy_id`, a page size and order) over `reference/main-query/content.sql`; the posts listed and the whole pages and feeds match PHP's (`reference/main-query/golden.sh`). The clause model is fuzzed (`ext_sql_clauses`).

## Consequences

- WooCommerce's catalogue orders, its price filter and its visibility and stock exclusions can be ported without SQL text
- The interface does not serve `GROUP BY`, `DISTINCT`, `fields` or `LIMIT` clauses, `OR` between conditions, conditions across joins, joins on keys other than the post ID, `posts_search`, other query filters, `the_posts`, relevance ordering, nested or `OR` tax queries, or `posts_per_page` above 100 or equal to `-1`. Only category queries can include children.
- The SDK's `main-query` interface is added at the end of the 0.9 world; earlier extensions are unchanged

## Amendment: the list screens of an extension's own types (2026-12-26, accepted 2026-12-30)

- In WordPress `edit.php` runs the main query, so a plugin filters its list with `pre_get_posts` or `request`. The hooks of this ADR now run for the list of a post type an extension registered, with the same typed calls and the same grants
- The type, the statuses and the authors a person may see are fields of the host's query, not vars, so a hook narrows the list and never widens it
- The lists of core's own types run no hook, as an extension's guard may be missing there
- The `request` filter is not served: it hands an extension the vars of every request before the host has checked them

## Amendment: tax queries under OR (2026-12-27, accepted 2026-12-30)

- `set` of `tax_query` takes what the `query` call takes: clauses under `AND` or `OR`, at most four deep, by `term_id`, `term_taxonomy_id`, `slug` or `name`, with `IN`, `NOT IN`, `AND`, `EXISTS` or `NOT EXISTS`. The host reads and builds it with the same code, under the same bounds, and every taxonomy named at any depth needs the extension's grant. `meta_query` already took `OR`
- An archive's own term is one more clause of the list under its `relation`, as `parse_tax_query()` adds it. Under `OR` a category's archive so lists the posts of the other clauses too. The type, the statuses and who may read a post are no part of the list, so `OR` widens none of them
- A subselect in `add_where` stays unserved. A condition joins one column to bound values; a subselect needs a statement of its own with its table, columns, conditions and limits checked by ADR 0025, and a bound on what it costs for each row, which is a new design. A join of a granted table or a `post__in` of IDs read first answers the cases seen so far

## Amendment: the filter of a query loop (2026-12-28, accepted 2026-12-30)

- `query_loop_block_query_vars` hands a plugin the whole list of arguments and takes a whole list back, where the main query's hooks take one var at a time. Its answer is read as those calls would be: what is answered as it was handed counts as not set, and what differs as set by the plugin that answered
- `tax_query` is one such argument. Left as it was, it may name a taxonomy the plugin cannot read, the block's own choice or an earlier plugin's. Changed, every taxonomy it names at any depth needs the plugin's grant, those already there included: the same taxonomy with other terms, or without the clause beside it, would tell which posts have a term
- The meta arguments (`meta_query`, `meta_key`, `meta_value`, `meta_compare`, `meta_type`) and `orderby` and `order` are taken together: all left as they were, or every key named is granted. Another value would test a key the plugin cannot read, and an order by `meta_value` would sort by it
- A plugin may take either out. It sees which posts a loop lists under a condition it left alone, as whoever reads the page does, so a condition is no secret of the plugin that set it
- A meta query matches its key byte for byte, in the main query, a query loop and the `query` and user query calls, as the grants name it. `WP_Meta_Query` compares by the database's collation

## Amendment: conditions another plugin set (2026-12-28, accepted 2026-12-30)

- `set` checked the grant of the var it was given alone. A plugin could so set `meta_value`, `meta_compare`, `orderby` or `order` over a `meta_key` another plugin had set and it may not read, and learn from the posts found what the key holds. The meta arguments and the order are now judged as in a query loop: with what the query holds once the var is set, unless the `set` changes nothing
- `wp_link_query_args` takes a list of arguments as the query loop's filter does, and follows the same rule. It served meta keys without a grant
- A clause by `term_taxonomy_id` finds only terms of the taxonomy it names, where `WP_Tax_Query` takes an ID of any taxonomy. The grant is for the taxonomy named

## Amendment: queries of comments (2026-12-28, accepted 2026-12-30)

- `comments_clauses` and `comment_feed_where` run for the comments the front end and `wp/v2/comments` list or count. A callback leaves comments out with a typed condition, `comments.add-where`: a column, a comparison and bound values, as `main-query.add-where` takes them, at most 64 a query
- The columns are the comment's ID, post, dates, karma, status, type, parent and user, and the type, status, author, parent and dates of the post it is on. The address, the name and the text of who wrote it are not among them, as a condition on one would tell what it holds by what is shown
- Conditions are joined with `AND` and never replace the host's own, so a callback shows fewer comments and never one the visitor may not see. It needs no permission beyond the hook, which the manifest names
- A condition that is refused, or a callback that does not run to its end, lists no comment: the callback may be the one that keeps them private

## Amendment: a list's own search, and a condition on children (2026-12-28, accepted 2026-12-30)

- On the list screen of a type the calling extension registered itself, `set` of `s` takes an empty text. On another extension's list it is refused, whatever `post_type` a hook set. WooCommerce searches its products by SKU this way: its `request` filter unsets `s` and sets `post__in`. The list then has no search and no order by relevance, and `post__in` narrows it. No other value is served, and none on the front end. The host's fields for the type, the statuses and the authors are untouched, so the list never widens
- `add-where-children(table, on, conditions, child)` adds `AND ID IN ( SELECT ... )`: the posts with a row of a granted table that meets every condition, and the parents of such posts of the type `child`. WooCommerce's stock and shipping class filters match a product by its variations with this statement, and a `post__in` of IDs read first is cut at some length
- It is the subselect left out above, with its shape fixed. The table is read through the same derived table as a join, checked under ADR 0025, the conditions are `add-where`'s over its columns, and every value is bound. `child` is a type the extension registered, and only its published posts count for their parent, as in WooCommerce. A post is still listed only where the host's own conditions list it
- At most 4 a query and 16 conditions each, counted in the query's conditions and the request's
- The function stands at the end of the `main-query` interface of 0.10
