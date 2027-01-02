//! NBT (Named Binary Tag) parser and writer.
//!
//! Supports the full Java Edition NBT type set used by Litematica schematics:
//! Byte, Short, Int, Long, Float, Double, ByteArray, String, List, Compound,
//! IntArray and LongArray. Numbers are big-endian, strings are length-prefixed
//! UTF-8 (modified UTF-8 is read leniently).

/// NBT tag type ids as defined by the Java Edition format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NbtType {
    End = 0,
    Byte = 1,
    Short = 2,
    Int = 3,
    Long = 4,
    Float = 5,
    Double = 6,
    ByteArray = 7,
    String = 8,
    List = 9,
    Compound = 10,
    IntArray = 11,
    LongArray = 12,
}

impl NbtType {
    /// Convert a raw tag id into an `NbtType`.
    pub fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            0 => NbtType::End,
            1 => NbtType::Byte,
            2 => NbtType::Short,
            3 => NbtType::Int,
            4 => NbtType::Long,
            5 => NbtType::Float,
            6 => NbtType::Double,
            7 => NbtType::ByteArray,
            8 => NbtType::String,
            9 => NbtType::List,
            10 => NbtType::Compound,
            11 => NbtType::IntArray,
            12 => NbtType::LongArray,
            _ => return None,
        })
    }

    /// The raw tag id.
    pub fn id(self) -> u8 {
        self as u8
    }
}

impl std::fmt::Display for NbtType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                NbtType::End => "End",
                NbtType::Byte => "Byte",
                NbtType::Short => "Short",
                NbtType::Int => "Int",
                NbtType::Long => "Long",
                NbtType::Float => "Float",
                NbtType::Double => "Double",
                NbtType::ByteArray => "ByteArray",
                NbtType::String => "String",
                NbtType::List => "List",
                NbtType::Compound => "Compound",
                NbtType::IntArray => "IntArray",
                NbtType::LongArray => "LongArray",
            }
        )
    }
}

/// An NBT tree node.
#[derive(Clone, Debug, PartialEq)]
pub enum NbtNode {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    List(Vec<NbtNode>),
    ByteArray(Vec<i8>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
    Compound(Vec<(String, NbtNode)>),
}

impl NbtNode {
    /// Build a compound node from `(name, value)` pairs.
    pub fn compound<I, K>(fields: I) -> Self
    where
        I: IntoIterator<Item = (K, NbtNode)>,
        K: Into<String>,
    {
        NbtNode::Compound(
            fields
                .into_iter()
                .map(|(k, v)| (k.into(), v))
                .collect(),
        )
    }

    /// The NBT tag type of this node.
    pub fn tag(&self) -> NbtType {
        match self {
            NbtNode::End => NbtType::End,
            NbtNode::Byte(_) => NbtType::Byte,
            NbtNode::Short(_) => NbtType::Short,
            NbtNode::Int(_) => NbtType::Int,
            NbtNode::Long(_) => NbtType::Long,
            NbtNode::Float(_) => NbtType::Float,
            NbtNode::Double(_) => NbtType::Double,
            NbtNode::String(_) => NbtType::String,
            NbtNode::List(_) => NbtType::List,
            NbtNode::ByteArray(_) => NbtType::ByteArray,
            NbtNode::IntArray(_) => NbtType::IntArray,
            NbtNode::LongArray(_) => NbtType::LongArray,
            NbtNode::Compound(_) => NbtType::Compound,
        }
    }

    /// The compound fields, if this node is a compound.
    pub fn fields(&self) -> Option<&[(String, NbtNode)]> {
        match self {
            NbtNode::Compound(fields) => Some(fields),
            _ => None,
        }
    }

    /// The compound fields mutably, if this node is a compound.
    pub fn fields_mut(&mut self) -> Option<&mut Vec<(String, NbtNode)>> {
        match self {
            NbtNode::Compound(fields) => Some(fields),
            _ => None,
        }
    }

    /// Look up a field of a compound.
    pub fn get(&self, key: &str) -> Option<&NbtNode> {
        let NbtNode::Compound(fields) = self else {
            return None;
        };
        fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    /// Set (or insert) a field of a compound. Returns false if not a compound.
    pub fn set(&mut self, key: &str, value: NbtNode) -> bool {
        let NbtNode::Compound(fields) = self else {
            return false;
        };
        if let Some(entry) = fields.iter_mut().find(|(k, _)| k == key) {
            entry.1 = value;
        } else {
            fields.push((key.to_string(), value));
        }
        true
    }

    /// Get an integer value from a compound field. Accepts any integral tag.
    pub fn get_int(&self, key: &str) -> Option<i32> {
        let value = self.get(key)?.as_i64()?;
        i32::try_from(value).ok()
    }

    /// Get a long value from a compound field. Accepts any integral tag.
    pub fn get_long(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_i64()
    }

    /// Get a short value from a compound field.
    pub fn get_short(&self, key: &str) -> Option<i16> {
        let value = self.get(key)?.as_i64()?;
        i16::try_from(value).ok()
    }

    /// Get a byte value from a compound field.
    pub fn get_byte(&self, key: &str) -> Option<i8> {
        let value = self.get(key)?.as_i64()?;
        i8::try_from(value).ok()
    }

    /// Get a boolean (stored as a byte) from a compound field.
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get_byte(key).map(|v| v != 0)
    }

    /// Get a floating point value from a compound field.
    pub fn get_double(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }

    /// Get a string field from a compound.
    pub fn get_string(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            NbtNode::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Get a compound field as its field vector.
    pub fn get_compound(&self, key: &str) -> Option<&Vec<(String, NbtNode)>> {
        match self.get(key)? {
            NbtNode::Compound(fields) => Some(fields),
            _ => None,
        }
    }

    /// Get a compound field as a node.
    pub fn get_compound_node(&self, key: &str) -> Option<&NbtNode> {
        match self.get(key)? {
            node @ NbtNode::Compound(_) => Some(node),
            _ => None,
        }
    }

    /// Get a list field.
    pub fn get_list(&self, key: &str) -> Option<&Vec<NbtNode>> {
        match self.get(key)? {
            NbtNode::List(list) => Some(list),
            _ => None,
        }
    }

    /// Get a long array field.
    pub fn get_long_array(&self, key: &str) -> Option<&Vec<i64>> {
        match self.get(key)? {
            NbtNode::LongArray(array) => Some(array),
            _ => None,
        }
    }

    /// Get an int array field.
    pub fn get_int_array(&self, key: &str) -> Option<&Vec<i32>> {
        match self.get(key)? {
            NbtNode::IntArray(array) => Some(array),
            _ => None,
        }
    }

    /// Get a byte array field.
    pub fn get_byte_array(&self, key: &str) -> Option<&Vec<i8>> {
        match self.get(key)? {
            NbtNode::ByteArray(array) => Some(array),
            _ => None,
        }
    }

    /// Read this node as an integer.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            NbtNode::Byte(v) => Some(*v as i64),
            NbtNode::Short(v) => Some(*v as i64),
            NbtNode::Int(v) => Some(*v as i64),
            NbtNode::Long(v) => Some(*v),
            _ => None,
        }
    }

    /// Read this node as an `i32`.
    pub fn as_i32(&self) -> Option<i32> {
        i32::try_from(self.as_i64()?).ok()
    }

    /// Read this node as an `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            NbtNode::Float(v) => Some(*v as f64),
            NbtNode::Double(v) => Some(*v),
            NbtNode::Byte(v) => Some(*v as f64),
            NbtNode::Short(v) => Some(*v as f64),
            NbtNode::Int(v) => Some(*v as f64),
            NbtNode::Long(v) => Some(*v as f64),
            _ => None,
        }
    }

    /// Read this node as a string slice.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            NbtNode::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Read this node as a list slice.
    pub fn as_list(&self) -> Option<&[NbtNode]> {
        match self {
            NbtNode::List(list) => Some(list.as_slice()),
            _ => None,
        }
    }

    /// Read this node as a compound field slice.
    pub fn as_compound(&self) -> Option<&[(String, NbtNode)]> {
        self.fields()
    }
}

/// Parse error for NBT data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NbtError {
    /// Not enough bytes to read the value.
    UnexpectedEnd,
    /// Unknown tag type id.
    InvalidType(u8),
    /// Malformed tag contents.
    InvalidTag(String),
    /// Integer overflow while converting a length or value.
    Overflow,
    /// Declared size does not match available data.
    SizeExceeded { expected: usize, actual: usize },
    /// Nesting is deeper than the configured limit.
    DepthExceeded,
}

impl std::fmt::Display for NbtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NbtError::UnexpectedEnd => write!(f, "unexpected end of data"),
            NbtError::InvalidType(t) => write!(f, "invalid NBT type: {t}"),
            NbtError::InvalidTag(t) => write!(f, "invalid NBT tag: {t}"),
            NbtError::Overflow => write!(f, "integer overflow"),
            NbtError::SizeExceeded { expected, actual } => {
                write!(f, "size mismatch: expected {expected}, got {actual}")
            }
            NbtError::DepthExceeded => write!(f, "NBT nesting is too deep"),
        }
    }
}

impl std::error::Error for NbtError {}

/// Maximum nesting depth accepted by the parser.
pub const MAX_DEPTH: usize = 512;
/// Maximum element count of any single array/list.
pub const MAX_COLLECTION: usize = 16 * 1024 * 1024;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            depth: 0,
        }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], NbtError> {
        if self.remaining() < len {
            return Err(NbtError::UnexpectedEnd);
        }
        let slice = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, NbtError> {
        Ok(self.take(1)?[0])
    }

    fn read_i8(&mut self) -> Result<i8, NbtError> {
        Ok(self.read_u8()? as i8)
    }

    fn read_u16(&mut self) -> Result<u16, NbtError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i16(&mut self) -> Result<i16, NbtError> {
        let b = self.take(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i32(&mut self) -> Result<i32, NbtError> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i64(&mut self) -> Result<i64, NbtError> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_f32(&mut self) -> Result<f32, NbtError> {
        let b = self.take(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f64(&mut self) -> Result<f64, NbtError> {
        let b = self.take(8)?;
        Ok(f64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_len(&mut self, min_bytes_per_element: usize) -> Result<usize, NbtError> {
        let raw = self.read_i32()?;
        if raw < 0 {
            return Err(NbtError::InvalidTag(format!(
                "negative collection length {raw}"
            )));
        }
        let len = raw as usize;
        if len > MAX_COLLECTION {
            return Err(NbtError::SizeExceeded {
                expected: MAX_COLLECTION,
                actual: len,
            });
        }
        if min_bytes_per_element > 0 {
            let needed = len
                .checked_mul(min_bytes_per_element)
                .ok_or(NbtError::Overflow)?;
            if self.remaining() < needed {
                return Err(NbtError::UnexpectedEnd);
            }
        } else if len > self.remaining() {
            // Every element consumes at least one byte (list elements cannot be End).
            return Err(NbtError::UnexpectedEnd);
        }
        Ok(len)
    }

    fn read_string(&mut self) -> Result<String, NbtError> {
        let len = self.read_u16()? as usize;
        let bytes = self.take(len)?;
        // NBT uses modified UTF-8; lenient decoding keeps unusual names readable.
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn read_payload(&mut self, tag: NbtType) -> Result<NbtNode, NbtError> {
        Ok(match tag {
            NbtType::End => {
                return Err(NbtError::InvalidTag(
                    "unexpected End tag in payload".to_string(),
                ))
            }
            NbtType::Byte => NbtNode::Byte(self.read_i8()?),
            NbtType::Short => NbtNode::Short(self.read_i16()?),
            NbtType::Int => NbtNode::Int(self.read_i32()?),
            NbtType::Long => NbtNode::Long(self.read_i64()?),
            NbtType::Float => NbtNode::Float(self.read_f32()?),
            NbtType::Double => NbtNode::Double(self.read_f64()?),
            NbtType::String => NbtNode::String(self.read_string()?),
            NbtType::ByteArray => {
                let len = self.read_len(1)?;
                let bytes = self.take(len)?;
                NbtNode::ByteArray(bytes.iter().map(|&b| b as i8).collect())
            }
            NbtType::IntArray => {
                let len = self.read_len(4)?;
                let mut values = Vec::with_capacity(len);
                for _ in 0..len {
                    values.push(self.read_i32()?);
                }
                NbtNode::IntArray(values)
            }
            NbtType::LongArray => {
                let len = self.read_len(8)?;
                let mut values = Vec::with_capacity(len);
                for _ in 0..len {
                    values.push(self.read_i64()?);
                }
                NbtNode::LongArray(values)
            }
            NbtType::List => {
                let element_type_id = self.read_u8()?;
                let element_type = NbtType::from_u8(element_type_id)
                    .ok_or(NbtError::InvalidType(element_type_id))?;
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    self.depth -= 1;
                    return Err(NbtError::DepthExceeded);
                }
                let len = self.read_len(0)?;
                if element_type == NbtType::End && len > 0 {
                    self.depth -= 1;
                    return Err(NbtError::InvalidTag(
                        "non-empty list of End tags".to_string(),
                    ));
                }
                let mut items = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    items.push(self.read_payload(element_type)?);
                }
                self.depth -= 1;
                NbtNode::List(items)
            }
            NbtType::Compound => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    self.depth -= 1;
                    return Err(NbtError::DepthExceeded);
                }
                let mut fields = Vec::new();
                loop {
                    let tag_id = self.read_u8()?;
                    let child_tag = NbtType::from_u8(tag_id)
                        .ok_or(NbtError::InvalidType(tag_id))?;
                    if child_tag == NbtType::End {
                        break;
                    }
                    let name = self.read_string()?;
                    let value = self.read_payload(child_tag)?;
                    fields.push((name, value));
                }
                self.depth -= 1;
                NbtNode::Compound(fields)
            }
        })
    }
}

/// Parse a named root NBT tag from raw (uncompressed) bytes.
///
/// Returns the root name and the root node. Root tags are normally compounds.
pub fn parse_nbt(data: &[u8]) -> Result<(String, NbtNode), NbtError> {
    let mut reader = Reader::new(data);
    let tag_id = reader.read_u8()?;
    let tag = NbtType::from_u8(tag_id).ok_or(NbtError::InvalidType(tag_id))?;
    if tag == NbtType::End {
        return Err(NbtError::InvalidTag("empty root tag".to_string()));
    }
    let name = reader.read_string()?;
    let node = reader.read_payload(tag)?;
    Ok((name, node))
}

/// Parse a named root NBT tag, requiring a compound root.
pub fn parse_nbt_compound(data: &[u8]) -> Result<(String, Vec<(String, NbtNode)>), NbtError> {
    let (name, node) = parse_nbt(data)?;
    match node {
        NbtNode::Compound(fields) => Ok((name, fields)),
        other => Err(NbtError::InvalidTag(format!(
            "root must be a Compound, got {}",
            other.tag()
        ))),
    }
}

struct Writer {
    out: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        Self { out: Vec::new() }
    }

    fn write_u8(&mut self, value: u8) {
        self.out.push(value);
    }

    fn write_i16(&mut self, value: i16) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    fn write_i32(&mut self, value: i32) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    fn write_i64(&mut self, value: i64) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    fn write_string(&mut self, value: &str) -> Result<(), NbtError> {
        let bytes = value.as_bytes();
        if bytes.len() > u16::MAX as usize {
            return Err(NbtError::SizeExceeded {
                expected: u16::MAX as usize,
                actual: bytes.len(),
            });
        }
        self.write_i16(bytes.len() as i16);
        self.out.extend_from_slice(bytes);
        Ok(())
    }

    fn write_len(&mut self, len: usize) -> Result<(), NbtError> {
        if len > i32::MAX as usize {
            return Err(NbtError::Overflow);
        }
        self.write_i32(len as i32);
        Ok(())
    }

    fn write_payload(&mut self, node: &NbtNode) -> Result<(), NbtError> {
        match node {
            NbtNode::End => {
                return Err(NbtError::InvalidTag(
                    "End node cannot be written as a payload".to_string(),
                ))
            }
            NbtNode::Byte(v) => self.write_u8(*v as u8),
            NbtNode::Short(v) => self.write_i16(*v),
            NbtNode::Int(v) => self.write_i32(*v),
            NbtNode::Long(v) => self.write_i64(*v),
            NbtNode::Float(v) => self.out.extend_from_slice(&v.to_be_bytes()),
            NbtNode::Double(v) => self.out.extend_from_slice(&v.to_be_bytes()),
            NbtNode::String(s) => self.write_string(s)?,
            NbtNode::ByteArray(array) => {
                self.write_len(array.len())?;
                self.out.extend(array.iter().map(|&b| b as u8));
            }
            NbtNode::IntArray(array) => {
                self.write_len(array.len())?;
                for &v in array {
                    self.write_i32(v);
                }
            }
            NbtNode::LongArray(array) => {
                self.write_len(array.len())?;
                for &v in array {
                    self.write_i64(v);
                }
            }
            NbtNode::List(items) => {
                let element_type = items.first().map(|n| n.tag()).unwrap_or(NbtType::End);
                for item in items {
                    if item.tag() != element_type {
                        return Err(NbtError::InvalidTag(format!(
                            "list mixes {} and {} elements",
                            element_type,
                            item.tag()
                        )));
                    }
                }
                self.write_u8(element_type.id());
                self.write_len(items.len())?;
                for item in items {
                    self.write_payload(item)?;
                }
            }
            NbtNode::Compound(fields) => {
                for (name, value) in fields {
                    let tag = value.tag();
                    if tag == NbtType::End {
                        continue;
                    }
                    self.write_u8(tag.id());
                    self.write_string(name)?;
                    self.write_payload(value)?;
                }
                self.write_u8(NbtType::End.id());
            }
        }
        Ok(())
    }

    fn write_root(&mut self, name: &str, root: &NbtNode) -> Result<(), NbtError> {
        let tag = root.tag();
        if tag == NbtType::End {
            return Err(NbtError::InvalidTag("root cannot be End".to_string()));
        }
        self.write_u8(tag.id());
        self.write_string(name)?;
        self.write_payload(root)
    }
}

/// Serialize a named root NBT node to raw (uncompressed) bytes.
pub fn write_nbt(name: &str, root: &NbtNode) -> Result<Vec<u8>, NbtError> {
    let mut writer = Writer::new();
    writer.write_root(name, root)?;
    Ok(writer.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_all_types() {
        let root = NbtNode::compound(vec![
            ("byte", NbtNode::Byte(-12)),
            ("short", NbtNode::Short(-300)),
            ("int", NbtNode::Int(123_456)),
            ("long", NbtNode::Long(-9_000_000_000)),
            ("float", NbtNode::Float(1.5)),
            ("double", NbtNode::Double(2.25)),
            ("str", NbtNode::String("minecraft:stone".into())),
            ("bytes", NbtNode::ByteArray(vec![1, -1, 127, -128])),
            ("ints", NbtNode::IntArray(vec![1, -2, 3])),
            ("longs", NbtNode::LongArray(vec![i64::MAX, i64::MIN, 5])),
            (
                "list",
                NbtNode::List(vec![NbtNode::Int(1), NbtNode::Int(2)]),
            ),
            (
                "empty_list",
                NbtNode::List(Vec::new()),
            ),
            (
                "nested",
                NbtNode::compound(vec![("flag", NbtNode::Byte(1))]),
            ),
        ]);
        let encoded = write_nbt("root", &root).unwrap();
        let (name, decoded) = parse_nbt(&encoded).unwrap();
        assert_eq!(name, "root");
        assert_eq!(decoded, root);
    }

    #[test]
    fn rejects_truncated_and_bad_tags() {
        assert_eq!(parse_nbt(&[]).unwrap_err(), NbtError::UnexpectedEnd);
        assert_eq!(
            parse_nbt(&[13, 0, 0]).unwrap_err(),
            NbtError::InvalidType(13)
        );
        assert_eq!(
            parse_nbt(&[0, 0, 0]).unwrap_err(),
            NbtError::InvalidTag("empty root tag".into())
        );
        // Compound claiming a field name longer than the data.
        assert_eq!(
            parse_nbt(&[10, 0, 0, 1, 0, 10]).unwrap_err(),
            NbtError::UnexpectedEnd
        );
    }

    #[test]
    fn type_ids_match_java_edition() {
        assert_eq!(NbtType::End.id(), 0);
        assert_eq!(NbtType::ByteArray.id(), 7);
        assert_eq!(NbtType::String.id(), 8);
        assert_eq!(NbtType::List.id(), 9);
        assert_eq!(NbtType::Compound.id(), 10);
        assert_eq!(NbtType::IntArray.id(), 11);
        assert_eq!(NbtType::LongArray.id(), 12);
    }

    #[test]
    fn root_tag_byte_ten_is_compound() {
        let root = NbtNode::compound(vec![("x", NbtNode::Int(7))]);
        let bytes = write_nbt("", &root).unwrap();
        assert_eq!(bytes[0], 10);
        let (_, decoded) = parse_nbt_compound(&bytes).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].1, NbtNode::Int(7));
    }
}
