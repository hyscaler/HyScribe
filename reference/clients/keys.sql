-- SPDX-License-Identifier: AGPL-3.0-or-later
-- The keys of reference/clients/requests.list, put back before each request:
-- ck_1... reads and writes, ck_2... reads, ck_3... writes, ck_4... belongs to
-- no user, and ck_5... has used the nonce `used` long ago. Each key is
-- `ck_` and forty of its digit, each secret `cs_` and forty of a letter;
-- the table keeps the key's wc_api_hash().
DELETE FROM wp_woocommerce_api_keys;
INSERT INTO wp_woocommerce_api_keys (key_id, user_id, description, permissions, consumer_key, consumer_secret, nonces, truncated_key, last_access) VALUES
(1, 1, 'read and write', 'read_write', '8e2757cfe8e0129e2db097ebf4648e49394b3d34c824a0ecaebcea2366a3472f', 'cs_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', NULL, '1111111', NULL),
(2, 1, 'read', 'read', '3e7938a23a6ab8cd94e76ed4998eb705d51fb8405e3da3eed9ed0111e320729d', 'cs_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', NULL, '2222222', NULL),
(3, 1, 'write', 'write', '9634acade7a05b90f7f4846778eb051817633b2705d400f3dab7cddb932936e0', 'cs_cccccccccccccccccccccccccccccccccccccccc', NULL, '3333333', NULL),
(4, 99, 'no user', 'read_write', 'a08e44623ad218daece1dd5bb3219eb5acd3e682e5ba7634c17ca2479efecba0', 'cs_dddddddddddddddddddddddddddddddddddddddd', NULL, '4444444', NULL),
(5, 1, 'used', 'read_write', '311e09a92790b30aba6abc33b30af3186a4e08a8894452236b3324330c6aec25', 'cs_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee', 'a:2:{i:1000000000;s:4:"used";s:3:"odd";s:1:"x";}', '5555555', '2001-09-09 01:46:40');
