//! `SwitchTable`: the jumps of a `switch` whose cases are constants, decoded once.

use std::collections::HashMap;

use crate::vm::program::reader::{BytecodeReader, VmError};
use apica_common::bytecodes::SwitchKey;
use apica_common::values::{Text, Value};

/// Most slots of a dense table, whatever the number of its keys.
const MAX_DENSE_SLOTS: i128 = 4096;

/// Where the value of a `switch` jumps.
#[derive(Debug)]
pub struct SwitchTable {
    kind: SwitchKey,
    lookup: Lookup,
    /// Distance of the values that match no key.
    default: u32,
    /// Bytes of the instruction after its table number.
    pub length: usize,
}

#[derive(Debug)]
enum Lookup {
    /// Keys close to each other: the distance of `first + i` at `i`, `None` for a missing key.
    Dense { first: i128, distances: Vec<Option<u32>> },
    Numbers(HashMap<i128, u32>),
    Texts(HashMap<Text, u32>),
}

impl SwitchTable {
    /// The table whose key kind follows `pc`, after the table number.
    pub fn decode(code: &[u8], pc: usize, texts: &[Text]) -> Result<Self, VmError> {
        let mut r = BytecodeReader::new(code, pc);
        let kind = SwitchKey::from_u8(r.read_u8()?).ok_or(VmError::CorruptedBytecode("Unknown SwitchKey"))?;
        let count = r.read_u16()? as usize;
        let mut numbers = Vec::new();
        let mut words = HashMap::new();
        for _ in 0..count {
            let key = match kind {
                SwitchKey::Int => i128::from(r.read_u64()? as i64),
                SwitchKey::UnsignedInt => i128::from(r.read_u64()?),
                SwitchKey::Char => i128::from(r.read_u32()?),
                SwitchKey::Text => {
                    let text = texts.get(r.read_u16()? as usize).ok_or(VmError::CorruptedBytecode("Unknown text"))?;
                    let distance = r.read_u32()?;
                    words.entry(text.clone()).or_insert(distance);
                    continue;
                }
            };
            numbers.push((key, r.read_u32()?));
        }
        let default = r.read_u32()?;
        let lookup = if kind == SwitchKey::Text {
            Lookup::Texts(words)
        } else {
            let first = numbers.iter().map(|(key, _)| *key).min().unwrap_or(0);
            let last = numbers.iter().map(|(key, _)| *key).max().unwrap_or(0);
            let span = last - first + 1;
            // Dense when most slots are used.
            if span <= MAX_DENSE_SLOTS && span <= 2 * count as i128 + 8 {
                let mut distances = vec![None; span as usize];
                for (key, distance) in numbers.into_iter().rev() {
                    distances[(key - first) as usize] = Some(distance);
                }
                Lookup::Dense { first, distances }
            } else {
                let mut map = HashMap::with_capacity(numbers.len());
                for (key, distance) in numbers {
                    map.entry(key).or_insert(distance);
                }
                Lookup::Numbers(map)
            }
        };
        Ok(Self { kind, lookup, default, length: r.pc - pc })
    }

    /// The distance `value` jumps.
    #[inline]
    pub fn distance(&self, value: &Value) -> u32 {
        let number = match (self.kind, value) {
            (SwitchKey::Int, Value::Integer(Some(v))) => i128::from(*v),
            (SwitchKey::UnsignedInt, Value::UnsignedInteger(Some(v))) => i128::from(*v),
            (SwitchKey::Char, Value::Character(Some(v))) => i128::from(*v),
            (SwitchKey::Text, Value::String(Some(text))) => {
                return match &self.lookup {
                    Lookup::Texts(map) => map.get(&**text).copied().unwrap_or(self.default),
                    _ => self.default,
                };
            }
            _ => return self.default,
        };
        let found = match &self.lookup {
            Lookup::Dense { first, distances } => {
                usize::try_from(number - first).ok().and_then(|i| distances.get(i).copied().flatten())
            }
            Lookup::Numbers(map) => map.get(&number).copied(),
            Lookup::Texts(_) => None,
        };
        found.unwrap_or(self.default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(kind: SwitchKey, keys: &[(u64, u32)], default: u32) -> Vec<u8> {
        let mut code = vec![kind as u8];
        code.extend_from_slice(&(keys.len() as u16).to_le_bytes());
        for (key, distance) in keys {
            match kind.size() {
                8 => code.extend_from_slice(&key.to_le_bytes()),
                4 => code.extend_from_slice(&(*key as u32).to_le_bytes()),
                _ => code.extend_from_slice(&(*key as u16).to_le_bytes()),
            }
            code.extend_from_slice(&distance.to_le_bytes());
        }
        code.extend_from_slice(&default.to_le_bytes());
        code
    }

    #[test]
    fn dense_and_sparse_tables() {
        let code = table(SwitchKey::Int, &[(3, 10), ((-1i64) as u64, 20), (3, 99)], 7);
        let switch = SwitchTable::decode(&code, 0, &[]).unwrap();
        assert!(matches!(switch.lookup, Lookup::Dense { .. }));
        assert_eq!(switch.length, code.len());
        assert_eq!(switch.distance(&Value::Integer(Some(3))), 10, "the first equal key wins");
        assert_eq!(switch.distance(&Value::Integer(Some(-1))), 20);
        assert_eq!(switch.distance(&Value::Integer(Some(0))), 7);
        assert_eq!(switch.distance(&Value::Integer(None)), 7);
        assert_eq!(switch.distance(&Value::UnsignedInteger(Some(3))), 7);

        let code = table(SwitchKey::UnsignedInt, &[(1, 1), (1_000_000, 2)], 0);
        let switch = SwitchTable::decode(&code, 0, &[]).unwrap();
        assert!(matches!(switch.lookup, Lookup::Numbers(_)));
        assert_eq!(switch.distance(&Value::UnsignedInteger(Some(1_000_000))), 2);
        assert_eq!(switch.distance(&Value::UnsignedInteger(Some(5))), 0);
    }

    #[test]
    fn text_tables() {
        let texts: Vec<Text> = vec!["north".into(), "south".into()];
        let code = table(SwitchKey::Text, &[(1, 4), (0, 8)], 2);
        let switch = SwitchTable::decode(&code, 0, &texts).unwrap();
        assert_eq!(switch.distance(&Value::string("north")), 8);
        assert_eq!(switch.distance(&Value::string("south")), 4);
        assert_eq!(switch.distance(&Value::string("east")), 2);
        assert_eq!(switch.distance(&Value::Integer(Some(0))), 2);
        assert!(SwitchTable::decode(&table(SwitchKey::Text, &[(5, 0)], 0), 0, &texts).is_err());
    }
}
