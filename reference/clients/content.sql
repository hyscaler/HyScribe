-- SPDX-License-Identifier: AGPL-3.0-or-later
-- WooCommerce's REST API keys table, as its installer creates it, the
-- option that turns on the test extension's API client routes, and pretty
-- permalinks (reference/clients/golden.sh). keys.sql fills the table.
CREATE TABLE IF NOT EXISTS wp_woocommerce_api_keys (
  key_id bigint(20) unsigned NOT NULL auto_increment,
  user_id bigint(20) unsigned NOT NULL,
  description varchar(200) NULL,
  permissions varchar(10) NOT NULL,
  consumer_key char(64) NOT NULL,
  consumer_secret char(43) NOT NULL,
  nonces longtext NULL,
  truncated_key char(7) NOT NULL,
  last_access datetime NULL default null,
  PRIMARY KEY  (key_id),
  KEY consumer_key (consumer_key),
  KEY consumer_secret (consumer_secret)
) DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci;
DELETE FROM wp_options WHERE option_name = 'ext_clients';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_clients', '1', 'auto');
UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure';
DELETE FROM wp_options WHERE option_name = 'rewrite_rules';
