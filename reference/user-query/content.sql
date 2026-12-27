-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Users of a shop as WordPress stores them, for reference/user-query/golden.sh:
-- customers, one with a second role, one whose login is a number, one with a
-- capability of their own, a role the site no longer defines and a role held
-- as false, an editor, and a user of no role at all. No two are equal in any
-- column a list sorts by. Their hashes, keys and sessions, which no list
-- tells, all read "secret". A statement ends its line with `;`.
UPDATE wp_options SET option_value = REPLACE(option_value, 'a:5:{s:13:"administrator"', 'a:6:{s:8:"customer";a:2:{s:4:"name";s:8:"Customer";s:12:"capabilities";a:1:{s:4:"read";b:1;}}s:13:"administrator"') WHERE option_name = 'wp_user_roles';
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (901, 'ann.smith', 'secret-hash', 'ann-smith', 'zed@shop.test', 'https://ann.example', '2026-11-05 10:00:00', 'secret-key', 0, 'Ann Smith'),
  (902, 'bob_99', 'secret-hash', 'bob_99', 'bob@shop.test', 'http://bob.example', '2026-11-02 10:00:00', 'secret-key', 0, '100% Bob'),
  (903, '12345', 'secret-hash', 'number', 'annette@other.test', 'https://number.example/ann', '2026-11-04 10:00:00', 'secret-key', 0, 'Zoé Number'),
  (904, 'wholesale', 'secret-hash', 'wholesale', 'buyer_1@shop.test', 'http://wholesale.example', '2026-11-01 10:00:00', 'secret-key', 0, 'Buyer 12345'),
  (905, 'norole', 'secret-hash', 'no-role', 'norole@shop.test', 'http://norole.example', '2026-11-03 10:00:00', 'secret-key', 0, 'No Role'),
  (906, 'oneil', 'secret-hash', 'oneil', 'oneil@staff.test', 'http://oneil.example', '2026-11-06 10:00:00', 'secret-key', 0, 'Pat O''Neil');
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (901, 901, 'wp_capabilities', 'a:1:{s:8:"customer";b:1;}'),
  (902, 902, 'wp_capabilities', 'a:2:{s:8:"customer";b:1;s:10:"subscriber";b:1;}'),
  (903, 903, 'wp_capabilities', 'a:2:{s:8:"customer";b:1;s:13:"secret-access";b:1;}'),
  (904, 904, 'wp_capabilities', 'a:3:{s:9:"wholesale";b:1;s:8:"customer";b:0;s:6:"author";b:1;}'),
  (906, 906, 'wp_capabilities', 'a:1:{s:6:"editor";b:1;}'),
  (907, 901, 'session_tokens', 'a:1:{s:6:"secret";i:1;}'),
  (908, 901, '_application_passwords', 'a:1:{s:6:"secret";i:1;}'),
  (909, 901, 'first_name', 'Annabel'),
  (910, 901, 'ext_title', 'Gold'),
  (911, 901, 'ext_title', 'Gold'),
  (912, 902, 'ext_title', 'Golden'),
  (913, 903, 'ext_title', '0'),
  (914, 904, 'ext_title', ''),
  (915, 902, 'ext_note_a', '7'),
  (916, 906, 'ext_note_a', '7');
