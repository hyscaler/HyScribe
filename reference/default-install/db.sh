#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Runs MariaDB (or MySQL with HYSCRIBE_DB_ENGINE=mysql) on 127.0.0.1 with a
# default install fixture loaded, for trying HyScribe against it and for the
# database tests:
#   reference/default-install/db.sh up [wordpress-version]   (default 7.2-twentytwentyfive)
#   reference/default-install/db.sh down
# Then: DB_HOST=127.0.0.1 DB_PORT=33061 DB_NAME=wordpress DB_USER=wordpress
#       DB_PASSWORD=reference-only
# or DB_HOST=localhost:${TMPDIR:-/tmp}/hyscribe-db-33061/mysqld.sock, its socket.
# The wordpress_terms database holds the same install with terms.sql added,
# wordpress_saves and wordpress_saves_2 to _8 nothing until a test loads the
# install into one (writing tests run side by side, one copy each), and
# wordpress_ttd the Theme Test Data fixture when it has been built
# (reference/theme-test-data/build.sh).
# HYSCRIBE_MINIO=on also starts two object stores for the tests of the
# storage clients (ADR 0029): MinIO (an S3 compatible store with the test
# keys in MINIO_ACCESS_KEY and MINIO_SECRET_KEY below, and no bucket) and
# Azurite (Azure Blob Storage's emulator, with its well known account), each
# on a port Docker picks on 127.0.0.1, or on HYSCRIBE_MINIO_PORT and
# HYSCRIBE_AZURITE_PORT (a CI job forwards those, scripts/ci-net.sh), and
# written to $TMPDIR/hyscribe-db-<port>/minio.endpoint and azurite.endpoint.
# Without it
# the storage tests that need them skip.
# Needs docker (or podman with DOCKER=podman).
set -euo pipefail

DOCKER="${DOCKER:-docker}"
case "${HYSCRIBE_DB_ENGINE:-mariadb}" in
  mariadb) IMAGE="${MARIADB_IMAGE:-mariadb:11.8@sha256:f9c8e1499321d4fef75cd16828bfa6e64a108710ab50c27a27e27812f22afc24}" CLIENT=mariadb ENVS=MARIADB SERVER=(--max-connections=2000) ;;
  mysql)
    IMAGE="${MYSQL_IMAGE:-mysql:8.4@sha256:8c233bad33d520a7aae1c1e619c3a9775f4a1ba2d463d692fada04ec7f40be00}"
    CLIENT=mysql ENVS=MYSQL
    # Writing tests run side by side, each with pools of its own: more than the default 151.
    # MariaDB's SQL modes: the tests' clients stand in for PHP, whose sessions
    # drop NO_ZERO_DATE. Binary logging stays on, the tests' triggers allowed.
    SERVER=(--sql-mode=STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION
      --log-bin-trust-function-creators=1 --max-connections=2000)
    ;;
  *) echo "HYSCRIBE_DB_ENGINE is mariadb or mysql" >&2; exit 2 ;;
esac
# Chainguard's build of MinIO's source, the maker's own images being gone.
MINIO_IMAGE="${MINIO_IMAGE:-cgr.dev/chainguard/minio@sha256:a5d54a78afeaed84a5e8b58e68bb19257945156cecf1ed3bf463e9301a514ac4}"
MINIO_ACCESS_KEY=hyscribe-test
MINIO_SECRET_KEY=reference-only-secret
# Microsoft's emulator of Azure Blob Storage, which checks every signature.
AZURITE_IMAGE="${AZURITE_IMAGE:-mcr.microsoft.com/azure-storage/azurite@sha256:c26024d62bf4a5b88a40968afd217234c00e1fc9a4790dc6105d1ca7979f6eec}"
NAME="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_DB_PORT:-33061}"
# php.sh joins this network to reach the database as "db".
NETWORK="${HYSCRIBE_REF_NETWORK:-hyscribe-ref}"
SOCKETS="${TMPDIR:-/tmp}/hyscribe-db-$PORT"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"

case "${1:-}" in
  up)
    version="${2:-7.2-twentytwentyfive}"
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
        /run/mysqld/mysqld.sock /run/mysqld/mysqld.sock.lock /run/mysqld/mysqld.pid \
        /run/mysqld/minio.endpoint /run/mysqld/azurite.endpoint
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
    # Many servers at once use up the kernel's asynchronous requests
    # (fs.aio-max-nr), and data in memory gains nothing from them.
    server=(--innodb-use-native-aio=0)
    "$DOCKER" run -d --name "$NAME" --network "$NETWORK" --network-alias db -p "127.0.0.1:$PORT:3306" \
      -v "$SOCKETS:/run/mysqld" "${data[@]}" \
      -e "${ENVS}_ROOT_PASSWORD=reference-only" -e "${ENVS}_DATABASE=wordpress" \
      -e "${ENVS}_USER=wordpress" -e "${ENVS}_PASSWORD=reference-only" "$IMAGE" "${server[@]}" "${tls[@]}" ${SERVER[@]+"${SERVER[@]}"} >/dev/null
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
    # Scratch copies for the tests whose requests really write, which load one afresh
    # each and run side by side, one test to a copy (hyscribe-testkit's saves module):
    # wordpress_saves, then wordpress_saves_2 to wordpress_saves_8.
    scratch=""
    for n in "" _2 _3 _4 _5 _6 _7 _8; do
      scratch="${scratch}CREATE DATABASE wordpress_saves$n; GRANT ALL ON wordpress_saves$n.* TO 'wordpress'@'%'; "
    done
    "$DOCKER" exec "$NAME" "$CLIENT" -uroot -preference-only -e "$scratch"
    ttd="$ROOT/target/fixtures/theme-test-data/$version/database.sql"
    if [ -f "$ttd" ]; then
      "$DOCKER" exec "$NAME" "$CLIENT" -uroot -preference-only \
        -e "CREATE DATABASE wordpress_ttd; GRANT ALL ON wordpress_ttd.* TO 'wordpress'@'%'"
      sql "$ttd" | "$DOCKER" exec -i "$NAME" "$CLIENT" -uroot -preference-only wordpress_ttd
    fi
    if [ "${HYSCRIBE_MINIO:-off}" = on ]; then
      "$DOCKER" rm -fv "$NAME-minio" >/dev/null 2>&1 || true
      "$DOCKER" run -d --name "$NAME-minio" --network "$NETWORK" --network-alias minio \
        -p "127.0.0.1:${HYSCRIBE_MINIO_PORT:-}:9000" --tmpfs /data:rw,size=1g \
        -e "MINIO_ROOT_USER=$MINIO_ACCESS_KEY" -e "MINIO_ROOT_PASSWORD=$MINIO_SECRET_KEY" \
        "$MINIO_IMAGE" server /data --address :9000 --console-address :9001 >/dev/null
      minio_port="$("$DOCKER" port "$NAME-minio" 9000/tcp | head -n 1 | sed 's/.*://')"
      tries=0
      until curl -fsS "http://127.0.0.1:$minio_port/minio/health/ready" >/dev/null 2>&1; do
        tries=$((tries + 1))
        if [ "$tries" -ge 60 ]; then
          "$DOCKER" logs --tail 20 "$NAME-minio" >&2 || true
          echo "$NAME-minio did not start within 60 seconds" >&2
          exit 1
        fi
        sleep 1
      done
      # The folder belongs to the database image's user by now.
      "$DOCKER" run --rm -v "$SOCKETS:/run/mysqld" --entrypoint sh "$IMAGE" -c \
        "echo http://127.0.0.1:$minio_port > /run/mysqld/minio.endpoint"
      "$DOCKER" rm -fv "$NAME-azurite" >/dev/null 2>&1 || true
      "$DOCKER" run -d --name "$NAME-azurite" --network "$NETWORK" --network-alias azurite \
        -p "127.0.0.1:${HYSCRIBE_AZURITE_PORT:-}:10000" "$AZURITE_IMAGE" \
        azurite-blob --blobHost 0.0.0.0 --blobPort 10000 --inMemoryPersistence --skipApiVersionCheck >/dev/null
      azurite_port="$("$DOCKER" port "$NAME-azurite" 10000/tcp | head -n 1 | sed 's/.*://')"
      tries=0
      until curl -sS -o /dev/null "http://127.0.0.1:$azurite_port/" >/dev/null 2>&1; do
        tries=$((tries + 1))
        if [ "$tries" -ge 60 ]; then
          "$DOCKER" logs --tail 20 "$NAME-azurite" >&2 || true
          echo "$NAME-azurite did not start within 60 seconds" >&2
          exit 1
        fi
        sleep 1
      done
      "$DOCKER" run --rm -v "$SOCKETS:/run/mysqld" --entrypoint sh "$IMAGE" -c \
        "echo http://127.0.0.1:$azurite_port > /run/mysqld/azurite.endpoint"
    fi
    echo "default install $version on 127.0.0.1:$PORT (databases wordpress and wordpress_terms$([ -f "$ttd" ] && echo ' and wordpress_ttd'), user wordpress)"
    ;;
  down)
    "$DOCKER" rm -fv "$NAME" >/dev/null
    "$DOCKER" rm -fv "$NAME-minio" "$NAME-azurite" >/dev/null 2>&1 || true
    # The image's user owns the certificate files once the server ran.
    if [ -e "$SOCKETS/ca.pem" ]; then
      "$DOCKER" run --rm -v "$SOCKETS:/run/mysqld" --entrypoint rm "$IMAGE" -f \
        /run/mysqld/ca.pem /run/mysqld/server-cert.pem /run/mysqld/server-key.pem \
        /run/mysqld/minio.endpoint /run/mysqld/azurite.endpoint
    fi
    "$DOCKER" network rm "$NETWORK" >/dev/null 2>&1 || true
    ;;
  *)
    echo "usage: $0 up [wordpress-version] | down" >&2
    exit 2
    ;;
esac
