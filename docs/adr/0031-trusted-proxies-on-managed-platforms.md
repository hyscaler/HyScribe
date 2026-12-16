# 0031: Trusted proxies on managed platforms

- Status: Accepted (2026-12-14)
- Date: 2026-12-14

## Context

Behind a reverse proxy (`BEHIND_PROXY`), the client's address comes from the last `X-Forwarded-For` entry, and only when the connection's peer is in `TRUSTED_PROXIES` (S-10 in [SECURITY_MODEL.md](../SECURITY_MODEL.md)). The login limits, the comment flood check, the registration cap, the mail limits and a comment's stored address all count that address.

On a managed container platform, or behind a tunnel daemon, the load balancer's own address is not fixed: it is picked from the platform's private network and changes as the platform moves it. A fixed list of addresses does not fit. Left at loopback, every client is the load balancer's address, so one visitor's failed logins lock out everyone; widened to `0.0.0.0/0`, any peer can name any address.

## Decision

- `TRUSTED_PROXIES` takes the entry `private`, in any case, alone or beside addresses and ranges (`private,203.0.113.5`). It stands for these ranges, each counting towards the limit of 256:
  - loopback: `127.0.0.0/8` and `::1`
  - RFC 1918: `10.0.0.0/8`, `172.16.0.0/12` and `192.168.0.0/16`
  - shared address space (RFC 6598, carrier grade NAT, which some platforms use inside): `100.64.0.0/10`
  - IPv6 unique local addresses: `fc00::/7`
  - the IPv4-mapped IPv6 form of each IPv4 range, as every peer is read: `::ffff:10.0.0.1` is `10.0.0.1`
- A keyword in the existing key rather than a new key: the value already is the answer to "which peers are believed", an operator reads `TRUSTED_PROXIES=private` as what it does, it mixes with listed addresses with no rule for two keys disagreeing, and it changes nothing unless `BEHIND_PROXY` is on, as any other list
- Link-local addresses (`169.254.0.0/16`, `fe80::/10`) are left out. Any host on the same link can take one without being given it, cloud metadata services sit in `169.254.0.0/16`, and no load balancer is known to connect from one. An operator who needs them lists them
- IPv4-compatible (`::a.b.c.d`), NAT64 (`64:ff9b::/96`), 6to4 and Teredo forms are no private peer: only the mapped form is read as IPv4
- How the address is read does not change: from a believed peer, the last entry of the last `X-Forwarded-For` line, the one that peer appended; from any other peer, the peer itself. Entries to its left are never read, so a client's own entries name nothing. No other header (`Forwarded`, `X-Real-IP` or a provider's own) is a second source; `comment_post::client_ip` stays the only reader, which a test checks across the crates' sources
- With `BEHIND_PROXY` on and `private` named, the start log and `hyscribe config check` print a warning that the HTTP port must be reachable only through the platform's proxy, and name a `BIND_HOST` that is neither loopback nor private

## Security

- What `private` trusts is every peer on the private network, not one proxy: anything there that reaches the port directly (another container or tenant on a shared network, a compromised neighbour) can name any client address, as a peer could before S-10 was fixed. The warning says so at every start. The port must be reachable only through the platform's proxy; where the platform's network is shared, list the proxy's range instead
- A public peer is always its own address. A peer just outside a range (`100.63.255.255`, `100.128.0.0`, `172.32.0.0`, `fe80::1`) is its own address too. Tests cover each range's edges, mapped forms, chains mixing private and public entries, malformed entries and the login limits end to end
- When a further proxy sits in front of the platform's (a content delivery network), the platform's proxy appends that proxy's address, so every client behind it shares the address its edge connected from. That is the safe failure: the limits are shared, never bypassed. Listing the front proxy's ranges does not change it, as only the last entry is read
- A malformed last entry names no address, as before: `REMOTE_ADDR` is empty and a login guess is refused without counting against the proxy every client shares
- The `trusted_proxies` fuzz target checks that `private` holds an address exactly when the standard library calls it loopback, private or unique local, or it is in `100.64.0.0/10`

## Consequences

- A site on a platform whose proxy address changes sets `BEHIND_PROXY=true` and `TRUSTED_PROXIES=private` and counts its clients by their own addresses
- The default stays loopback; nothing changes for a site that does not name `private`
