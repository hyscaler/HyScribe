CREATE TABLE wp_ext_fields (
  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  v5 varchar(5) NOT NULL DEFAULT '',
  m3 varchar(5) CHARACTER SET utf8mb3 COLLATE utf8mb3_general_ci NOT NULL DEFAULT '',
  l1 varchar(5) CHARACTER SET latin1 COLLATE latin1_swedish_ci NOT NULL DEFAULT '',
  a5 varchar(5) CHARACTER SET ascii COLLATE ascii_general_ci NOT NULL DEFAULT '',
  c3 char(3) NOT NULL DEFAULT '',
  tt tinytext,
  vb varbinary(4),
  n int,
  PRIMARY KEY (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_520_ci
