# Qorvexa standard library

Qorvexa ships first-party modules shared by the source-language runtime and native Rust integrations. Source-level imports are resolved at compile time; the tree-walking interpreter and bytecode VM use the same runtime dispatcher so they agree on function names, arity, argument checks and error behaviour.

## Importing modules

```qorvexa
use std.math
use std.strings
use std.collections
use std.time
use std.encoding as bytes

print(math.factorial(5))
print(strings.to_upper("Qorvexa"))
print(collections.push([1, 2], 3))
print(time.is_leap_year(2000))
print(bytes.hex_encode("Hi"))
```

All imports must appear before declarations. Every default module alias can be renamed with `as`.

## Source-callable API

| Module | Functions |
|---|---|
| `std.math` | `checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `abs`, `min`, `max`, `is_even`, `is_odd`, `gcd`, `lcm`, `factorial`, `pow_i64`, `clamp`, `approximately_equal` |
| `std.strings` | `byte_length`, `length`, `is_empty`, `trim`, `reverse`, `contains`, `starts_with`, `ends_with`, `replace`, `split`, `split_whitespace`, `repeat`, `to_upper`, `to_lower`, `index_of`, `char_at`, `substring` |
| `std.collections` | `length`, `is_empty`, `contains`, `first`, `last`, `push`, `concat`, `reverse`, `slice` |
| `std.time` | `is_leap_year`, `days_in_month`, `is_valid_date`, `to_unix_seconds` |
| `std.encoding` | `hex_encode`, `hex_decode` |

### Collections

Lists are immutable values in the current language runtime. Collection helpers therefore return new lists rather than mutating the input. `push`, `concat`, `reverse`, and `slice` preserve list element types during static checking. `first` and `last` raise a runtime error for an empty list. `slice(list, start, end)` uses a zero-based, half-open range: it includes `start` and excludes `end`. Collection-producing calls are capped at one million entries.

### Strings

`length`, `index_of`, `char_at` and `substring` use Unicode scalar-value indices, not UTF-8 byte offsets or user-perceived grapheme clusters. `index_of` returns `-1` when it cannot find the requested text. `char_at` and `substring` reject out-of-range indices. `substring(value, start, end)` also uses a half-open range.

`repeat` caps the resulting string at 16 MiB. The byte length API is available separately as `byte_length`.

### Time

The time APIs use the proleptic Gregorian calendar and UTC only. Leap seconds and time zones are not modelled. `days_in_month(year, month)` returns `0` for an invalid month; `is_valid_date` validates year, month and day; `to_unix_seconds` validates all six UTC fields and rejects values outside years 1 through 9999.

### Math and numeric limits

Qorvexa integers are signed 64-bit values. Integer arithmetic detects overflow rather than wrapping. `abs` rejects `i64::MIN`, which has no positive signed 64-bit representation. `factorial` is callable only when the result fits the current integer type (inputs through 20). Floating-point helpers reject non-finite inputs where required.

## Examples and verification

Run the shared source-level example through the bytecode VM:

```sh
qorvexa vm examples/standard_library.qvx
```

The compiler test suite validates the same library in the tree-walking interpreter and bytecode VM, and the type checker checks function arity, argument types and inferred return types.

## What is not in the source library yet

Filesystem access, cryptography, compression, randomness, sockets, database drivers, async task spawning and platform-specific services are not yet exposed as unrestricted source-language standard-library functions. Qorvexa has separate host integration contracts for some of these areas. They need explicit permission, resource limits and platform adapters before they can safely become portable source APIs.

## Safety properties

Integer overflow is reported. String repetition and collection creation are bounded. Date fields are validated before conversion. Hex decoding rejects malformed input. Collection list operations do not mutate their source lists.
