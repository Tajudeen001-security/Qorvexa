# Qorvexa standard library foundation

`src/stdlib.rs` contains first-party native APIs that can be reused by Qorvexa host integrations.

## Modules currently implemented

- `strings`: UTF-8 byte length, Unicode scalar count, trim, reverse, search, prefix/suffix checks, replacement, splitting and bounded repetition. Scalar count is not grapheme-cluster count.
- `math`: checked signed integer arithmetic, GCD, LCM, bounded factorial, integer exponentiation, finite floating-point clamp and approximate comparison.
- `collections`: generic list, ordered map and ordered set containers. Ordered maps and sets provide deterministic key iteration.
- `time`: Gregorian leap-year and month validation, UTC date-time validation, and Unix timestamp conversion. Leap seconds and time zones are not currently modelled.
- `encoding`: hexadecimal byte encoding and decoding.

## Qorvexa source-language interface

The tree-walking interpreter and experimental IR bytecode VM now execute qualified standard-library calls in `.qvx` source. The semantic checker and type checker validate the same calls. Built-in modules can be imported at the top level with `use`. The default alias is the final module name; `as` chooses a custom alias. Calls are resolved to their canonical `std` names during parsing:

```qorvexa
use std.math
use std.strings
use std.encoding as bytes

print(math.factorial(5))
print(math.gcd(24, 18))
print(strings.reverse("Qorvexa"))
print(strings.length("café🙂"))
print(strings.split("red,blue", ","))
print(bytes.hex_encode("Hi"))
print(bytes.hex_decode("4869"))
```

Run the example with:

```sh
qorvexa vm examples/standard_library.qvx
```

### Functions currently callable from `.qvx`

- `std.math`: `checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `gcd`, `lcm`, `factorial`, `pow_i64`, `clamp`, `approximately_equal`.
- `std.strings`: `byte_length`, `length`, `is_empty`, `trim`, `reverse`, `contains`, `starts_with`, `ends_with`, `replace`, `split`, `split_whitespace`, `repeat`.
- `std.encoding`: `hex_encode`, `hex_decode`.

The tree-walking interpreter and bytecode VM share the same standard-library dispatcher, keeping function behaviour and runtime errors consistent. The semantic checker validates known function names; the type checker also checks arity and argument types and infers return types. The VM additionally applies its configured string-result size limit. Qorvexa's current integer runtime is signed 64-bit, so standard-library results outside that range are rejected rather than truncated. In particular, `factorial` is callable only when its result fits the current Qorvexa integer type (inputs through 20).

The generic `collections` APIs and UTC `time` APIs are currently available to Rust host integrations, but are not yet exposed as Qorvexa runtime values/functions. Source-level imports currently cover the built-in `std.math`, `std.strings`, and `std.encoding` modules only. Imports must appear at module scope and before code that uses their aliases; aliases are unique within a source file and cannot be redeclared as variables, functions, or structures. First-class module values and custom package imports are not implemented yet.

## Remaining standard-library work

Networking, filesystem, cryptography, async concurrency, compression and richer numerical/scientific libraries remain future work. The existing `network.rs` host integration is a separate transport contract, not yet a set of `std.net` source-language functions.

## Safety properties

Integer arithmetic reports overflow instead of wrapping. String repetition has a 16 MiB output cap. Date fields are validated before conversion. Hex decoding rejects malformed input. Collection ordering is deterministic.
