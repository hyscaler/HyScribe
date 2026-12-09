#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Runs MariaDB (or MySQL with HYSCRIBE_DB_ENGINE=mysql) on 127.0.0.1 with a
# default install fixture loaded, for trying HyScribe against it and for the
# database tests:
#   reference/default-install/db.sh up [wordpress-version]   (default 7.1.3)
#   reference/default-install/db.sh down
# Then: DB_HOST=127.0.0.1 DB_PORT=33061 DB_NAME=wordpress DB_USER=wordpress
#       DB_PASSWORD=reference-only
# or DB_HOST=localhost:${TMPDIR:-/tmp}/hyscribe-db-33061/mysqld.sock, its socket.
# The wordpress_terms database holds the same install with terms.sql added,
# wordpress_saves nothing until a test loads the install into it, and
# wordpress_ttd the Theme Test Data fixture when it has been built
# (reference/theme-test-data/build.sh).
# Needs docker (or podman with DOCKER=podman).
set -euo pipefail

DOCKER="${DOCKER:-docker}"
case "${HYSCRIBE_DB_ENGINE:-mariadb}" in
  mariadb) IMAGE="${MARIADB_IMAGE:-mariadb:11.8@sha256:f9c8e1499321d4fef75cd16828bfa6e64a108710ab50c27a27e27812f22afc24}" CLIENT=mariadb ENVS=MARIADB SERVER=() ;;
  mysql)
    IMAGE="${MYSQL_IMAGE:-mysql:8.4@sha256:8c233bad33d520a7aae1c1e619c3a9775f4a1ba2d463d692fada04ec7f40be00}"
    CLIENT=mysql ENVS=MYSQL
    # MariaDB's SQL modes: the tests' clients stand in for PHP, whose sessions
    # drop NO_ZERO_DATE. Binary logging stays on, the tests' triggers allowed.
    SERVER=(--sql-mode=STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION
      --log-bin-trust-function-creators=1)
    ;;
  *) echo "HYSCRIBE_DB_ENGINE is mariadb or mysql" >&2; exit 2 ;;
esac
NAME="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_DB_PORT:-33061}"
# php.sh joins this network to reach the database as "db".
NETWORK="${HYSCRIBE_REF_NETWORK:-hyscribe-ref}"
SOCKETS="${TMPDIR:-/tmp}/hyscribe-db-$PORT"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"

case "${1:-}" in
  up)
    version="${2:-7.1.3}"
    dump="$ROOT/fixtures/default-install/$version/database.sql"
    test -f "$dump" || { echo "no fixture for $version" >&2; exit 1; }
    "$DOCKER" rm -fv "$NAME" >/dev/null 2>&1 || true
    "$DOCKER" network inspect "$NETWORK" >/dev/null 2>&1 || "$DOCKER" network create "$NETWORK" >/dev/null
    # The server's Unix socket, for the tests of a socket DB_HOST.
    mkdir -p "$SOCKETS"
    # A killed container's socket and lock stop the next server; the image's
    # user owns them, so the image removes them.
    if [ -n "$(ls -A "$SOCKETS")" ]; then
      "$DOCKER" run --rm -v "$SOCKETS:/run/mysqld" --entrypoint rm "$IMAGE" -f \
        /run/mysqld/mysqld.sock /run/mysqld/mysqld.sock.lock /run/mysqld/mysqld.pid
    fi
    # A certificate authority and the server's certificate, made afresh for
    # each server and never kept: the tests of DB_SSL_MODE read ca.pem here.
    "$DOCKER" run --rm -v "$SOCKETS:/run/mysqld" --entrypoint sh "$IMAGE" -c '
      set -e; cd /run/mysqld
      openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=hyscribe-test-ca \
        -keyout ca-key.pem -out ca.pem 2>/dev/null
      openssl req -newkey rsa:2048 -nodes -subj /CN=localhost \
        -keyout server-key.pem -out server.csr 2>/dev/null
      echo "subjectAltName=DNS:localhost,DNS:db,IP:127.0.0.1" > server.ext
      openssl x509 -req -in server.csr -CA ca.pem -CAkey ca-key.pem -CAcreateserial \
        -days 2 -extfile server.ext -out server-cert.pem 2>/dev/null
      rm -f ca-key.pem ca.srl server.csr server.ext
      chmod 644 ca.pem server-cert.pem server-key.pem'
    tls=(--ssl-ca=/run/mysqld/ca.pem --ssl-cert=/run/mysqld/server-cert.pem --ssl-key=/run/mysqld/server-key.pem)
    # The data lives in memory (HYSCRIBE_DB_TMPFS, a size or "off"): every test
    # run reloads the fixture, so nothing is lost, and writing tests no longer
    # wait on the disk.
    data=()
    [ "${HYSCRIBE_DB_TMPFS:-4g}" = off ] || data=(--tmpfs "/var/lib/mysql:rw,size=${HYSCRIBE_DB_TMPFS:-4g}")
    "$DOCKER" run -d --name "$NAME" --network "$NETWORK" --network-alias db -p "127.0.0.1:$PORT:3306" \
      -v "$SOCKETS:/run/mysqld" "${data[@]}" \
      -e "${ENVS}_ROOT_PASSWORD=reference-only" -e "${ENVS}_DATABASE=wordpress" \
      -e "${ENVS}_USER=wordpress" -e "${ENVS}_PASSWORD=reference-only" "$IMAGE" "${tls[@]}" ${SERVER[@]+"${SERVER[@]}"} >/dev/null
    # Over TCP: the image's first, initialising server listens on the socket only.
    # Five minutes at most, then the server's log says why it did not start.
    tries=0
    until "$DOCKER" exec "$NAME" "$CLIENT" --protocol=tcp -h127.0.0.1 -uroot -preference-only -e 'SELECT 1' >/dev/null 2>&1; do
      tries=$((tries + 1))
      if [ "$tries" -ge 300 ]; then
        "$DOCKER" logs --tail 20 "$NAME" >&2 || true
        echo "$NAME did not start within 300 seconds" >&2
        exit 1
      fi
      sleep 1
    done
    # MySQL's client takes the sandbox line MariaDB's dumps start with for a
    # command; to MariaDB's client and both servers it is a comment.
    sql() { sed '1{/^\/\*M!999999/d;}' "$@"; }
    sql "$dump" | "$DOCKER" exec -i "$NAME" "$CLIENT" -uroot -preference-only wordpress
    # A read only user, as DB_READ_USER names one (ADR 0010).
    "$DOCKER" exec "$NAME" "$CLIENT" -uroot -preference-only \
      -e "CREATE USER 'wordpress_read'@'%' IDENTIFIED BY 'reference-only'; GRANT SELECT ON wordpress.* TO 'wordpress_read'@'%'"
    "$DOCKER" exec "$NAME" "$CLIENT" -uroot -preference-only \
      -e "CREATE DATABASE wordpress_terms; GRANT ALL ON wordpress_terms.* TO 'wordpress'@'%'"
    sql "$dump" "$ROOT/reference/default-install/terms.sql" |
      "$DOCKER" exec -i "$NAME" "$CLIENT" -uroot -preference-only wordpress_terms
    # A scratch copy for the tests whose requests really write, which load it afresh.
    "$DOCKER" exec "$NAME" "$CLIENT" -uroot -preference-only \
      -e "CREATE DATABASE wordpress_saves; GRANT ALL ON wordpress_saves.* TO 'wordpress'@'%'"
    ttd="$ROOT/target/fixtures/theme-test-data/$version/database.sql"
    if [ -f "$ttd" ]; then
      "$DOCKER" exec "$NAME" "$CLIENT" -uroot -preference-only \
        -e "CREATE DATABASE wordpress_ttd; GRANT ALL ON wordpress_ttd.* TO 'wordpress'@'%'"
      sql "$ttd" | "$DOCKER" exec -i "$NAME" "$CLIENT" -uroot -preference-only wordpress_ttd
    fi
    echo "default install $version on 127.0.0.1:$PORT (databases wordpress and wordpress_terms$([ -f "$ttd" ] && echo ' and wordpress_ttd'), user wordpress)"
    ;;
  down)
    "$DOCKER" rm -fv "$NAME" >/dev/null
    # The image's user owns the certificate files once the server ran.
    if [ -e "$SOCKETS/ca.pem" ]; then
      "$DOCKER" run --rm -v "$SOCKETS:/run/mysqld" --entrypoint rm "$IMAGE" -f \
        /run/mysqld/ca.pem /run/mysqld/server-cert.pem /run/mysqld/server-key.pem
    fi
    "$DOCKER" network rm "$NETWORK" >/dev/null 2>&1 || true
    ;;
  *)
    echo "usage: $0 up [wordpress-version] | down" >&2
    exit 2
    ;;
esac
