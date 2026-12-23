# Qorvexa standard library foundation

`src/stdlib.rs` contains first-party native APIs that can be reused by Qorvexa host integrations.

## Modules currently implemented

- `strings`: UTF-8 byte length, Unicode scalar count, trim, reverse, search, prefix/suffix checks, replacement, splitting and bounded repetition. Scalar count is not grapheme-cluster count.
- `math`: checked signed integer arithmetic, GCD, LCM, bounded factorial, integer exponentiation, finite floating-point clamp and approximate comparison.
- `collections`: generic list, ordered map and ordered set containers. Ordered maps and sets provide deterministic key iteration.
- `time`: Gregorian leap-year and month validation, UTC date-time validation, and Unix timestamp conversion. Leap seconds and time zones are not currently modelled.
- `encoding`: hexadecimal byte encoding and decoding.

## Current interface

The Rust library exposes these functions under `qorvexa::stdlib`. The CLI inventory command is:

```sh
qorvexa stdlib
```

Important maturity boundary: these are implemented host-library APIs and are not yet directly importable from `.qvx` source. The language module/import system and compiler bindings still need to connect them to Qorvexa programs. Networking, filesystem, cryptography, async concurrency, compression and richer numerical/scientific libraries remain future standard-library work.

## Safety properties

Integer arithmetic reports overflow instead of wrapping. String repetition has a 16 MiB output cap. Date fields are validated before conversion. Hex decoding rejects malformed input. Collection ordering is deterministic.
