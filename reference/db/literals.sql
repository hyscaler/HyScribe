-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The table and rows reference/db/literals.list runs over: a column of each
-- kind a literal can stand beside. Each statement ends its line.
CREATE TABLE wp_hsl_kinds (id int NOT NULL PRIMARY KEY, n int NULL, b bigint unsigned NULL, s varchar(80) NULL, tx longtext NULL, d datetime NULL, dt date NULL, ti time NULL, f double NULL, dc decimal(10,2) NULL, l varchar(20) CHARACTER SET latin1 NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_520_ci;
INSERT INTO wp_hsl_kinds VALUES (1, 10, 7, '10', 'abc', '2026-01-02 03:04:05', '2026-01-02', '03:04:05', 1.5, 2.50, 'x'), (2, NULL, NULL, '', '', '2025-05-05 00:00:00', NULL, NULL, NULL, NULL, ''), (3, 9, 18446744073709551615, '9x', 'Zed', '2024-02-29 23:59:59', '2024-02-29', '00:00:01', 100, -3.10, 'y'), (4, 0, 0, NULL, NULL, NULL, '2023-12-31', '23:00:00', 0, 0, NULL);
