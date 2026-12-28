//! Qorvexa first-party standard-library primitives.
//! These APIs are host-language foundations; compiler-level imports and namespacing are future work.

pub mod strings {
    pub fn byte_length(value: &str) -> usize { value.len() }
    /// Counts Unicode scalar values, not user-perceived grapheme clusters.
    pub fn length(value: &str) -> usize { value.chars().count() }
    pub fn is_empty(value: &str) -> bool { value.is_empty() }
    pub fn trim(value: &str) -> String { value.trim().to_owned() }
    pub fn reverse(value: &str) -> String { value.chars().rev().collect() }
    pub fn contains(value: &str, needle: &str) -> bool { value.contains(needle) }
    pub fn starts_with(value: &str, prefix: &str) -> bool { value.starts_with(prefix) }
    pub fn ends_with(value: &str, suffix: &str) -> bool { value.ends_with(suffix) }
    pub fn replace(value: &str, from: &str, to: &str) -> String { value.replace(from, to) }
    pub fn split(value: &str, delimiter: &str) -> Vec<String> { if delimiter.is_empty() { return value.chars().map(|c| c.to_string()).collect(); } value.split(delimiter).map(str::to_owned).collect() }
    pub fn split_whitespace(value: &str) -> Vec<String> { value.split_whitespace().map(str::to_owned).collect() }
    pub fn repeat(value: &str, count: usize) -> Result<String, String> { value.len().checked_mul(count).filter(|size| *size <= 16 * 1024 * 1024).ok_or_else(|| "repeated string exceeds 16 MiB limit".to_string()).map(|_| value.repeat(count)) }
    pub fn to_upper(value: &str) -> String { value.to_uppercase() }
    pub fn to_lower(value: &str) -> String { value.to_lowercase() }
    /// Returns a Unicode-scalar index, or -1 when the substring is absent.
    pub fn index_of(value: &str, needle: &str) -> i64 {
        value.find(needle).map(|byte_index| value[..byte_index].chars().count() as i64).unwrap_or(-1)
    }
    pub fn char_at(value: &str, index: usize) -> Result<String, String> {
        value.chars().nth(index).map(|character| character.to_string())
            .ok_or_else(|| format!("character index {index} is out of bounds"))
    }
    /// Extracts Unicode scalar values in the half-open range [start, end).
    pub fn substring(value: &str, start: usize, end: usize) -> Result<String, String> {
        let length = value.chars().count();
        if start > end || end > length {
            return Err(format!("substring range {start}..{end} is out of bounds for length {length}"));
        }
        Ok(value.chars().skip(start).take(end - start).collect())
    }
}

pub mod math {
    pub fn checked_add(a: i64, b: i64) -> Result<i64, String> { a.checked_add(b).ok_or_else(|| "integer addition overflow".into()) }
    pub fn checked_sub(a: i64, b: i64) -> Result<i64, String> { a.checked_sub(b).ok_or_else(|| "integer subtraction overflow".into()) }
    pub fn checked_mul(a: i64, b: i64) -> Result<i64, String> { a.checked_mul(b).ok_or_else(|| "integer multiplication overflow".into()) }
    pub fn checked_div(a: i64, b: i64) -> Result<i64, String> { a.checked_div(b).ok_or_else(|| "integer division by zero or overflow".into()) }
    pub fn abs(value: i64) -> Result<i64, String> { value.checked_abs().ok_or_else(|| "absolute value overflow".into()) }
    pub fn min(a: i64, b: i64) -> i64 { a.min(b) }
    pub fn max(a: i64, b: i64) -> i64 { a.max(b) }
    pub fn is_even(value: i64) -> bool { value % 2 == 0 }
    pub fn is_odd(value: i64) -> bool { value % 2 != 0 }
    pub fn gcd(a: i64, b: i64) -> u64 { let (mut x, mut y) = (a.unsigned_abs(), b.unsigned_abs()); while y != 0 { let r = x % y; x = y; y = r; } x }
    pub fn lcm(a: i64, b: i64) -> Result<u64, String> { if a == 0 || b == 0 { return Ok(0); } (a.unsigned_abs() / gcd(a,b)).checked_mul(b.unsigned_abs()).ok_or_else(|| "least common multiple overflow".into()) }
    pub fn factorial(value: u32) -> Result<u128, String> { if value > 34 { return Err("factorial input exceeds supported maximum 34".into()); } (2..=value as u128).try_fold(1u128, |acc,n| acc.checked_mul(n).ok_or_else(|| "factorial overflow".to_string())) }
    pub fn pow_i64(base: i64, exponent: u32) -> Result<i64, String> { let mut result=1i64; let mut factor=base; let mut power=exponent; while power>0 { if power&1==1 { result=result.checked_mul(factor).ok_or_else(|| "integer exponentiation overflow".to_string())?; } power >>= 1; if power>0 { factor=factor.checked_mul(factor).ok_or_else(|| "integer exponentiation overflow".to_string())?; } } Ok(result) }
    pub fn clamp(value: f64, minimum: f64, maximum: f64) -> Result<f64, String> { if !value.is_finite() || !minimum.is_finite() || !maximum.is_finite() || minimum > maximum { return Err("clamp requires finite values and minimum <= maximum".into()); } Ok(value.max(minimum).min(maximum)) }
    pub fn approximately_equal(a: f64, b: f64, absolute_tolerance: f64) -> bool { absolute_tolerance.is_finite() && absolute_tolerance >= 0.0 && (a-b).abs() <= absolute_tolerance }
}

pub mod collections {
    use std::collections::{BTreeMap, BTreeSet};
    #[derive(Debug, Clone, PartialEq, Eq, Default)] pub struct QxList<T>(Vec<T>);
    impl<T> QxList<T> {
        pub fn new() -> Self { Self(Vec::new()) }
        pub fn from_vec(values: Vec<T>) -> Self { Self(values) }
        pub fn len(&self) -> usize { self.0.len() }
        pub fn is_empty(&self) -> bool { self.0.is_empty() }
        pub fn clear(&mut self) { self.0.clear(); }
        pub fn push(&mut self, value: T) { self.0.push(value); }
        pub fn extend<I: IntoIterator<Item = T>>(&mut self, values: I) { self.0.extend(values); }
        pub fn reverse(&mut self) { self.0.reverse(); }
        pub fn pop(&mut self) -> Option<T> { self.0.pop() }
        pub fn get(&self, index: usize) -> Option<&T> { self.0.get(index) }
        pub fn get_mut(&mut self, index: usize) -> Option<&mut T> { self.0.get_mut(index) }
        pub fn iter(&self) -> std::slice::Iter<'_, T> { self.0.iter() }
        pub fn into_vec(self) -> Vec<T> { self.0 }
    }
    #[derive(Debug, Clone, PartialEq, Eq, Default)] pub struct QxMap<K: Ord,V>(BTreeMap<K,V>);
    impl<K: Ord,V> QxMap<K,V> {
        pub fn new() -> Self { Self(BTreeMap::new()) }
        pub fn insert(&mut self, key: K, value: V) -> Option<V> { self.0.insert(key,value) }
        pub fn get(&self, key: &K) -> Option<&V> { self.0.get(key) }
        pub fn remove(&mut self, key: &K) -> Option<V> { self.0.remove(key) }
        pub fn contains_key(&self, key: &K) -> bool { self.0.contains_key(key) }
        pub fn len(&self) -> usize { self.0.len() }
        pub fn is_empty(&self) -> bool { self.0.is_empty() }
        pub fn iter(&self) -> std::collections::btree_map::Iter<'_,K,V> { self.0.iter() }
    }
    #[derive(Debug, Clone, PartialEq, Eq, Default)] pub struct QxSet<T: Ord>(BTreeSet<T>);
    impl<T: Ord> QxSet<T> {
        pub fn new() -> Self { Self(BTreeSet::new()) }
        pub fn insert(&mut self, value: T) -> bool { self.0.insert(value) }
        pub fn contains(&self, value: &T) -> bool { self.0.contains(value) }
        pub fn remove(&mut self, value: &T) -> bool { self.0.remove(value) }
        pub fn len(&self) -> usize { self.0.len() }
        pub fn is_empty(&self) -> bool { self.0.is_empty() }
        pub fn iter(&self) -> std::collections::btree_set::Iter<'_,T> { self.0.iter() }
    }
}

pub mod time {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct UtcDateTime { pub year:i32, pub month:u8, pub day:u8, pub hour:u8, pub minute:u8, pub second:u8 }
    pub fn is_leap_year(year: i32) -> bool { year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) }
    pub fn is_valid_date(year: i32, month: u8, day: u8) -> bool {
        (1..=9999).contains(&year) && days_in_month(year, month).is_some_and(|maximum| day >= 1 && day <= maximum)
    }
    pub fn days_in_month(year: i32, month: u8) -> Option<u8> { Some(match month { 1|3|5|7|8|10|12=>31, 4|6|9|11=>30, 2 if is_leap_year(year)=>29, 2=>28, _=>return None }) }
    fn days_from_civil(year:i32, month:u8, day:u8)->i64 { let y=year as i64 - if month<=2 {1} else {0}; let era=y.div_euclid(400); let yoe=y-era*400; let mp=month as i64 + if month>2 {-3} else {9}; let doy=(153*mp+2)/5+day as i64-1; let doe=yoe*365+yoe/4-yoe/100+doy; era*146097+doe-719468 }
    fn civil_from_days(days:i64)->(i32,u8,u8) { let z=days+719468; let era=z.div_euclid(146097); let doe=z-era*146097; let yoe=(doe-doe/1460+doe/36524-doe/146096)/365; let mut y=yoe+era*400; let doy=doe-(365*yoe+yoe/4-yoe/100); let mp=(5*doy+2)/153; let d=doy-(153*mp+2)/5+1; let m=mp+if mp<10 {3} else {-9}; y+=if m<=2 {1} else {0}; (y as i32,m as u8,d as u8) }
    pub fn validate(value: UtcDateTime) -> Result<(),String> { if !(1..=9999).contains(&value.year) || days_in_month(value.year,value.month).map_or(true, |max| value.day==0 || value.day>max) || value.hour>23 || value.minute>59 || value.second>59 { return Err("invalid UTC date/time fields".into()); } Ok(()) }
    pub fn to_unix_seconds(value: UtcDateTime) -> Result<i64,String> { validate(value)?; Ok(days_from_civil(value.year,value.month,value.day)*86400 + value.hour as i64*3600 + value.minute as i64*60 + value.second as i64) }
    pub fn from_unix_seconds(timestamp:i64)->Result<UtcDateTime,String> { let days=timestamp.div_euclid(86400); let seconds=timestamp.rem_euclid(86400); let (year,month,day)=civil_from_days(days); if !(1..=9999).contains(&year) { return Err("timestamp is outside supported years 1..9999".into()); } Ok(UtcDateTime {year,month,day,hour:(seconds/3600) as u8,minute:((seconds%3600)/60) as u8,second:(seconds%60) as u8}) }
}

pub mod encoding {
    pub fn hex_encode(bytes: &[u8]) -> String { const HEX:&[u8;16]=b"0123456789abcdef"; let mut out=String::with_capacity(bytes.len()*2); for byte in bytes { out.push(HEX[(byte>>4) as usize] as char); out.push(HEX[(byte&15) as usize] as char); } out }
    pub fn hex_decode(value:&str)->Result<Vec<u8>,String> { if value.len()%2!=0 { return Err("hex input must contain an even number of characters".into()); } let bytes=value.as_bytes(); let mut out=Vec::with_capacity(bytes.len()/2); for pair in bytes.chunks_exact(2) { let digit=|b:u8| match b { b'0'..=b'9'=>Some(b-b'0'), b'a'..=b'f'=>Some(b-b'a'+10), b'A'..=b'F'=>Some(b-b'A'+10), _=>None }; let high=digit(pair[0]).ok_or_else(|| "invalid hexadecimal character".to_string())?; let low=digit(pair[1]).ok_or_else(|| "invalid hexadecimal character".to_string())?; out.push((high<<4)|low); } Ok(out) }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn unicode_string_length_counts_scalars_and_reverse_preserves_utf8() { assert_eq!(strings::length("café"),4); assert_eq!(strings::reverse("abc"),"cba"); assert_eq!(strings::split("a,b",","),vec!["a","b"]); }
    #[test] fn checked_math_rejects_overflow_and_division_by_zero() { assert!(math::checked_add(i64::MAX,1).is_err()); assert!(math::checked_div(4,0).is_err()); assert_eq!(math::gcd(-24,18),6); assert_eq!(math::lcm(12,18).unwrap(),36); assert_eq!(math::factorial(5).unwrap(),120); }
    #[test] fn unicode_string_helpers_use_scalar_indices_and_validate_ranges() {
        assert_eq!(strings::to_upper("Qorvexa"), "QORVEXA");
        assert_eq!(strings::to_lower("QORVEXA"), "qorvexa");
        assert_eq!(strings::index_of("a🙂b", "b"), 2);
        assert_eq!(strings::char_at("a🙂b", 1).unwrap(), "🙂");
        assert_eq!(strings::substring("a🙂bc", 1, 3).unwrap(), "🙂b");
        assert!(strings::substring("abc", 2, 4).is_err());
    }
    #[test] fn new_math_helpers_handle_signed_boundaries() {
        assert_eq!(math::abs(-12).unwrap(), 12);
        assert!(math::abs(i64::MIN).is_err());
        assert!(math::is_even(-4));
        assert!(math::is_odd(5));
        assert_eq!(math::min(7, 2), 2);
        assert_eq!(math::max(7, 2), 7);
    }
    #[test] fn collections_provide_deterministic_ordered_containers() { let mut map=collections::QxMap::new(); map.insert("b",2); map.insert("a",1); assert_eq!(map.iter().map(|(k,_)|*k).collect::<Vec<_>>(),vec!["a","b"]); let mut set=collections::QxSet::new(); assert!(set.insert(2)); assert!(!set.insert(2)); }
    #[test] fn utc_dates_round_trip_and_validate_leap_days() { let date=time::UtcDateTime{year:2000,month:2,day:29,hour:12,minute:34,second:56}; let seconds=time::to_unix_seconds(date).unwrap(); assert_eq!(time::from_unix_seconds(seconds).unwrap(),date); assert!(time::to_unix_seconds(time::UtcDateTime{year:1900,month:2,day:29,hour:0,minute:0,second:0}).is_err()); }
    #[test] fn hex_encoding_round_trips_and_rejects_invalid_input() { let bytes=[0,15,128,255]; assert_eq!(encoding::hex_decode(&encoding::hex_encode(&bytes)).unwrap(),bytes); assert!(encoding::hex_decode("xyz").is_err()); }
}