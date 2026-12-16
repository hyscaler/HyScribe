# 0028: mimalloc as the allocator of the musl builds

- Status: Accepted (2026-12-04)
- Date: 2026-12-04

## Context

The Linux release binaries are static musl builds (ADR 0005). Rust allocates through the C library's `malloc()` unless a program sets a global allocator, and HyScribe set none, so every allocation went through musl's `mallocng`, which takes one lock for the whole process. Rendering a page allocates a great deal (block markup, filters, escaping, PHP values), and each request runs on its own thread, so the threads queued on that lock and spun.

Under concurrent requests musl's allocator serialized the threads: the server's CPU time per request grew with the number of connections while the work per request stayed the same, and throughput fell as connections rose. The same source built for glibc, or for musl with mimalloc, kept the CPU time per request flat with concurrency, so the cause is the allocator alone.

## Decision

- The musl builds allocate with mimalloc through the `mimalloc` crate (0.1.52, which builds `libmimalloc-sys` 0.1.49, Microsoft's mimalloc v3.3.2 in C) with its `secure` feature only: no `override` of `malloc()`, no `extended` API, release settings (`MI_DEBUG=0`, `NDEBUG`)
- Only the musl targets (`cfg(target_env = "musl")`): glibc, macOS and Windows keep their system allocator, which showed no such contention, so they gain nothing from more C code. The development and test builds on glibc keep the system allocator too; the release workflow's smoke test and switch-back suite run the musl binary
- The C of the musl builds is compiled against musl's own headers (Debian's `musl-dev`, `-nostdinc -isystem /usr/include/<arch>-linux-musl` and the compiler's own headers), in `scripts/package.sh` for both Linux targets and in CI's musl build, not against the build machine's glibc headers, whose fortified calls such as `__memcpy_chk` musl does not have
- mimalloc's C embeds `__DATE__`; the reproducible build sets `SOURCE_DATE_EPOCH`, which clang honours for it from clang 18 (CI's image has clang 19)
- `scripts/third-party-notices.sh` adds the vendored C's own licence file (MIT, Microsoft Corporation) to the archive's notices, beside the crate's (MIT)
- `hyscribe service start` leaves `MIMALLOC_*` variables (in any case, as mimalloc reads them) out of the server's environment

## Security

- musl's `mallocng` hardens its heap: metadata kept apart from the blocks, and a double or invalid free ends the process. Secure mode (`MI_SECURE=4`, mimalloc v3's levels 1 to 4) gives mimalloc's counterpart: guard pages around its metadata, randomized arena addresses and allocation order within pages, free lists encoded with per page keys, padding after each block checked when it is freed, and a double free check. A corrupted free list or metadata, or a write past a block's end found at its free, ends the process; a double free is found and ignored rather than ending it, and so is a free of a pointer mimalloc does not own, which `mallocng` ends the process for. What remains: guard pages at the end of each page (level 5, which mimalloc calls expensive) are off, so an overflow that crosses into the next block before its padding is checked, and a use after free of a block already given out again, are not caught, as with `mallocng`. Rust's ownership rules are the defence against both in HyScribe's own code
- C code in the binary is not new: `ring` (ADR 0019) already compiles C and assembly into it, and wasmtime compiles C helpers
- Rust's allocations go to mimalloc, while C code calling `malloc()` itself still gets musl's. No memory may cross between the two: a block from C's `malloc()` must never be freed by Rust's `dealloc()`, nor a Rust allocation by C's `free()`. No such transfer exists in the crates linked today; a new crate that hands ownership of memory across the C boundary has to be checked for it
- Both crates have a cargo vet audit in `supply-chain/audits.toml` (safe-to-deploy) covering the Rust wrapper, the build script, which fetches nothing, and the compiled C: what it does at start, the environment variables it reads, the files it opens and the system calls it makes; the vendored C was compared with Microsoft's tagged release
- mimalloc reads `MIMALLOC_*` options from the environment at start: the printing ones (`MIMALLOC_VERBOSE`, `MIMALLOC_SHOW_STATS`, `MIMALLOC_SHOW_ERRORS`) and the memory ones (`MIMALLOC_RESERVE_OS_MEMORY`, `MIMALLOC_RESERVE_HUGE_OS_PAGES`, `MIMALLOC_ARENA_RESERVE`, `MIMALLOC_DISALLOW_OS_ALLOC`, `MIMALLOC_ALLOW_LARGE_OS_PAGES`, `MIMALLOC_PURGE_DELAY`, `MIMALLOC_DESTROY_ON_EXIT`) among others. `service start` does not pass them to the server; a server started otherwise takes them from whoever starts it, who controls the process anyway
- No `unsafe` is added to HyScribe's own code: the global allocator is a declaration

## Consequences

- The CPU time per request stays flat as connections rise, so throughput holds instead of falling; secure mode costs a little of it
- The binary grows by a few hundred kilobytes
- Secure mode commits mimalloc's whole page map at start: a few megabytes more resident memory
- A new mimalloc release is a new audit, as for any dependency

## Amendment (2026-12-16): a bound on requests answered at once

- Under 50 uncached page views at once on two CPUs, a build with mimalloc grew to over 3 GB and kept it. Each request answered holds its page's memory and several threads, and mimalloc keeps memory for each thread; nothing bounded the threads but tokio's limit of 512
- HyScribe answers at most two requests a CPU at once, no fewer than 8 and no more than 64. The others wait, first come first served, within `REQUEST_TIME_LIMIT`, after which they get its 503
- The bound is inside the page cache and after the body is read: a cached page, a static file or a slow upload takes no turn
- Measured with 5,000 page views, 50 at once, on two CPUs: 3,172 MB at the peak and 427 requests a second without the bound; 305 MB and 478 with 8 at once; 1,089 MB and 439 with 16
- Not chosen: a shorter purge delay of mimalloc (`MIMALLOC_PURGE_DELAY`), which gives memory back after the load but leaves the peak, and threads kept alive for longer, which changed neither
- A request that waits on a slow server elsewhere keeps its turn while it waits, as a PHP worker does. A request to the site itself from within a request takes a second turn; if every turn waits so, the time limit ends them
