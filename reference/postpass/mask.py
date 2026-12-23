# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Prints the wp-postpass cookies of a response's header file as golden.sh
# records them, joined by "|": the hash as %hash% once PHP's own phpass has
# checked it against the password the request posted (a password over 4096
# bytes gives "*", %star%), the date of "expires" as %expires%. Run with
# python3 -I: mask.py <header file> <kind> <body file> <docker> <php container>.
import base64
import re
import subprocess
import sys
import urllib.parse

head, kind, body_file, docker, container = sys.argv[1:6]
body = open(body_file, "rb").read() if body_file != "-" else b""
password = None
if kind == "form":
    for name, value in urllib.parse.parse_qsl(body.decode("latin-1"), keep_blank_values=True, encoding="latin-1"):
        if name == "post_password":
            password = value.encode("latin-1")
elif kind == "json":
    password = b"pw"

CHECK = (
    'require "/var/www/html/wp-includes/class-phpass.php"; $h = new PasswordHash( 8, true );'
    'echo $h->CheckPassword( base64_decode( $argv[1] ), base64_decode( $argv[2] ) ) ? "1" : "0";'
)
out = []
for line in open(head, "rb").read().decode("latin-1").splitlines():
    if not line.lower().startswith("set-cookie: wp-postpass_"):
        continue
    cookie = line.split(": ", 1)[1]
    name, rest = cookie.split("=", 1)
    value, attrs = rest.split(";", 1)
    raw = urllib.parse.unquote_to_bytes(value)
    if raw == b"*" and password is not None and len(password) > 4096:
        mark = "%star%"
    else:
        ask = [docker, "exec", container, "php", "-r", CHECK,
               base64.b64encode(password or b"").decode(), base64.b64encode(raw).decode()]
        if subprocess.run(ask, capture_output=True, check=True).stdout != b"1":
            sys.exit(f"{cookie}: PHP's phpass does not verify it against the posted password")
        mark = "%hash%"
    attrs = re.sub(r"expires=[^;]*;", "expires=%expires%;", attrs)
    # PHP counts Max-Age down from its own clock, so a slow request reads one second less.
    attrs = attrs.replace("Max-Age=863999", "Max-Age=864000")
    out.append(f"{name}={mark};{attrs}")
print("|".join(out))
