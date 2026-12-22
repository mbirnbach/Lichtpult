//! Minimal reader for `NSKeyedArchiver` property lists: a flat object table
//! whose entries point at each other by index.

use plist::{Dictionary, Value};
use serde_json::Value as J;
use uuid::Uuid;

pub struct Archive {
    objects: Vec<Value>,
    top: Dictionary,
}

#[derive(Clone, Copy)]
pub struct Node<'a> {
    archive: &'a Archive,
    value: &'a Value,
}

impl Archive {
    pub fn parse(bytes: &[u8]) -> Result<Archive, String> {
        let root: Value = plist::from_bytes(bytes).map_err(|e| e.to_string())?;
        let mut d = root.into_dictionary().ok_or("not a dictionary")?;
        match (d.remove("$objects"), d.remove("$top")) {
            (Some(Value::Array(objects)), Some(Value::Dictionary(top))) => Ok(Archive { objects, top }),
            _ => Err("not a keyed archive".into()),
        }
    }

    pub fn top(&self, key: &str) -> Option<Node<'_>> {
        self.node(self.top.get(key)?)
    }

    fn node<'a>(&'a self, value: &'a Value) -> Option<Node<'a>> {
        let value = match value {
            Value::Uid(u) => self.objects.get(usize::try_from(u.get()).ok()?)?,
            v => v,
        };
        // Index 0 is the archive's null.
        (value.as_string() != Some("$null")).then_some(Node { archive: self, value })
    }
}

impl<'a> Node<'a> {
    pub fn get(self, key: &str) -> Option<Node<'a>> {
        self.archive.node(self.value.as_dictionary()?.get(key)?)
    }

    pub fn class(self) -> &'a str {
        self.get("$class")
            .and_then(|c| c.get("$classname"))
            .and_then(|n| n.value.as_string())
            .unwrap_or("")
    }

    /// Elements of an array or set.
    pub fn list(self) -> Vec<Node<'a>> {
        let items = self.value.as_dictionary().and_then(|d| d.get("NS.objects")).unwrap_or(self.value);
        items.as_array().into_iter().flatten().filter_map(|v| self.archive.node(v)).collect()
    }

    pub fn entries(self) -> Vec<(String, Node<'a>)> {
        let Some(d) = self.value.as_dictionary() else { return vec![] };
        let arr = |k| d.get(k).and_then(Value::as_array).into_iter().flatten();
        arr("NS.keys")
            .zip(arr("NS.objects"))
            .filter_map(|(k, v)| Some((self.archive.node(k)?.str()?.to_string(), self.archive.node(v)?)))
            .collect()
    }

    /// Looks a key up in an archived dictionary.
    pub fn entry(self, key: &str) -> Option<Node<'a>> {
        self.entries().into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn str(self) -> Option<&'a str> {
        self.value.as_string().or_else(|| self.get("NS.string")?.value.as_string())
    }

    pub fn f64(self) -> Option<f64> {
        number(self.value).filter(|v| v.is_finite())
    }

    pub fn i64(self) -> Option<i64> {
        self.f64().map(|v| v as i64)
    }

    pub fn bool(self) -> Option<bool> {
        self.value.as_boolean().or_else(|| self.f64().map(|v| v != 0.0))
    }

    pub fn data(self) -> Option<&'a [u8]> {
        self.value.as_data().or_else(|| self.get("NS.data")?.value.as_data())
    }

    /// A plain copy with every reference followed.
    pub fn json(self) -> J {
        self.plain(0)
    }

    fn plain(self, depth: usize) -> J {
        if depth > crate::MAX_DEPTH {
            return J::Null;
        }
        let list = |v: &[Value]| J::Array(v.iter().map(|v| self.archive.node(v).map_or(J::Null, |n| n.plain(depth + 1))).collect());
        match self.value {
            Value::Array(a) => list(a),
            Value::Dictionary(d) => match (d.get("NS.keys"), d.get("NS.objects")) {
                (Some(Value::Array(k)), Some(Value::Array(v))) => J::Object(k.iter().zip(v)
                    .filter_map(|(k, v)| {
                        let k = self.archive.node(k)?;
                        let k = k.str().map(String::from).or_else(|| Some(k.f64()?.to_string()))?;
                        Some((k, self.archive.node(v)?.plain(depth + 1)))
                    })
                    .collect()),
                (None, Some(Value::Array(v))) => list(v),
                _ => match self.str().map(J::from).or_else(|| self.uuid().map(|u| J::from(u.to_string()))) {
                    Some(plain) => plain,
                    None if d.contains_key("NS.data") => self.get("NS.data").map_or(J::Null, |n| n.plain(depth + 1)),
                    None => J::Object(d.iter().filter(|(k, _)| *k != "$class")
                        .filter_map(|(k, v)| Some((k.clone(), self.archive.node(v)?.plain(depth + 1))))
                        .collect()),
                },
            },
            v => crate::json(v, depth),
        }
    }

    pub fn uuid(self) -> Option<Uuid> {
        Uuid::from_slice(self.get("NS.uuidbytes")?.data()?).ok()
    }

    /// Numbers in a geometry string such as "{{1, 2}, {3, 4}}".
    pub fn numbers(self) -> Vec<f64> {
        self.str()
            .unwrap_or("")
            .split(|c: char| "{}, ".contains(c))
            .filter_map(|s| s.parse().ok())
            .collect()
    }

    /// Members of an index set.
    pub fn indexes(self) -> Vec<u16> {
        let span = |loc: u64, len: u64| {
            let end = loc.saturating_add(len).min(512);
            (loc.min(end)..end).map(|i| i as u16).collect::<Vec<_>>()
        };
        let int = |k| self.get(k).and_then(Node::i64).unwrap_or(0).max(0) as u64;
        match int("NSRangeCount") {
            0 => vec![],
            1 => span(int("NSLocation"), int("NSLength")),
            _ => {
                // Location/length pairs as little-endian base-128 integers.
                let bytes = self.get("NSRangeData").and_then(Node::data).unwrap_or(&[]);
                let (mut nums, mut cur, mut shift) = (vec![], 0u64, 0u32);
                for b in bytes {
                    cur |= ((b & 0x7f) as u64).checked_shl(shift).unwrap_or(0);
                    shift += 7;
                    if b & 0x80 == 0 {
                        nums.push(cur);
                        (cur, shift) = (0, 0);
                    }
                }
                nums.chunks_exact(2).flat_map(|p| span(p[0], p[1])).collect()
            }
        }
    }
}

pub fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Real(r) => Some(*r),
        Value::Integer(i) => i.as_signed().map(|i| i as f64).or(i.as_unsigned().map(|i| i as f64)),
        Value::Boolean(b) => Some(*b as u8 as f64),
        _ => None,
    }
}
