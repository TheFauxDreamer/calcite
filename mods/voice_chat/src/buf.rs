//! `FriendlyByteBuf` as the mod's packets use it: big-endian numbers, VarInt lengths, UUIDs as two longs, and strings
//! and byte arrays with their maximum lengths.

/// A packet that could not be read: Java throws, and the reader gives up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Malformed;

pub struct Reader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data, position: 0 }
    }

    /// The bytes not read yet.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.position
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], Malformed> {
        let end = self.position.checked_add(count).filter(|end| *end <= self.data.len()).ok_or(Malformed)?;
        let bytes = &self.data[self.position..end];
        self.position = end;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Malformed> {
        let mut bytes = [0; N];
        bytes.copy_from_slice(self.take(N)?);
        Ok(bytes)
    }

    pub fn byte(&mut self) -> Result<u8, Malformed> {
        Ok(self.take(1)?[0])
    }

    /// `readBoolean`: any byte but 0 is `true`.
    pub fn boolean(&mut self) -> Result<bool, Malformed> {
        Ok(self.byte()? != 0)
    }

    pub fn short(&mut self) -> Result<i16, Malformed> {
        Ok(i16::from_be_bytes(self.array()?))
    }

    pub fn int(&mut self) -> Result<i32, Malformed> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    pub fn long(&mut self) -> Result<i64, Malformed> {
        Ok(i64::from_be_bytes(self.array()?))
    }

    pub fn float(&mut self) -> Result<f32, Malformed> {
        Ok(f32::from_be_bytes(self.array()?))
    }

    pub fn double(&mut self) -> Result<f64, Malformed> {
        Ok(f64::from_be_bytes(self.array()?))
    }

    pub fn uuid(&mut self) -> Result<u128, Malformed> {
        Ok(u128::from_be_bytes(self.array()?))
    }

    pub fn bytes<const N: usize>(&mut self) -> Result<[u8; N], Malformed> {
        self.array()
    }

    /// `VarInt.read`: at most five bytes.
    pub fn varint(&mut self) -> Result<i32, Malformed> {
        let mut value: u32 = 0;
        for index in 0..5 {
            let byte = self.byte()?;
            value |= u32::from(byte & 0x7f) << (7 * index);
            if byte & 0x80 == 0 {
                return Ok(value as i32);
            }
        }
        Err(Malformed)
    }

    /// `readByteArray(max)`: a VarInt length no greater than `max`, then the bytes.
    pub fn byte_array(&mut self, max: usize) -> Result<Vec<u8>, Malformed> {
        let length = usize::try_from(self.varint()?).map_err(|_| Malformed)?;
        if length > max {
            return Err(Malformed);
        }
        Ok(self.take(length)?.to_vec())
    }

    /// `readUtf(max)`: at most `max * 3` bytes of UTF-8 that decode to at most `max` UTF-16 units, malformed bytes
    /// replaced as Netty's decoder does.
    pub fn utf(&mut self, max: usize) -> Result<String, Malformed> {
        let length = usize::try_from(self.varint()?).map_err(|_| Malformed)?;
        if length > max * 3 {
            return Err(Malformed);
        }
        let text = String::from_utf8_lossy(self.take(length)?).into_owned();
        if text.encode_utf16().count() > max {
            return Err(Malformed);
        }
        Ok(text)
    }
}

#[derive(Default)]
pub struct Writer(Vec<u8>);

impl Writer {
    pub fn new() -> Writer {
        Writer(Vec::new())
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }

    pub fn byte(&mut self, value: u8) -> &mut Writer {
        self.0.push(value);
        self
    }

    pub fn boolean(&mut self, value: bool) -> &mut Writer {
        self.byte(u8::from(value))
    }

    pub fn short(&mut self, value: i16) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn int(&mut self, value: i32) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn long(&mut self, value: i64) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn float(&mut self, value: f32) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn double(&mut self, value: f64) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn uuid(&mut self, value: u128) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn raw(&mut self, bytes: &[u8]) -> &mut Writer {
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn varint(&mut self, value: i32) -> &mut Writer {
        let mut value = value as u32;
        loop {
            if value & !0x7f == 0 {
                self.0.push(value as u8);
                return self;
            }
            self.0.push((value as u8 & 0x7f) | 0x80);
            value >>= 7;
        }
    }

    /// `writeByteArray`: a VarInt length, then the bytes.
    pub fn byte_array(&mut self, bytes: &[u8]) -> &mut Writer {
        self.varint(bytes.len() as i32).raw(bytes)
    }

    /// `writeUtf`: a VarInt length, then the UTF-8 bytes.
    pub fn utf(&mut self, text: &str) -> &mut Writer {
        self.byte_array(text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        let mut writer = Writer::new();
        writer.boolean(true).short(-2).int(300).long(-5).float(1.5).double(48.0).uuid(7).varint(300).utf("héllo").byte_array(&[1, 2]);
        let bytes = writer.finish();
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.boolean(), Ok(true));
        assert_eq!(reader.short(), Ok(-2));
        assert_eq!(reader.int(), Ok(300));
        assert_eq!(reader.long(), Ok(-5));
        assert_eq!(reader.float(), Ok(1.5));
        assert_eq!(reader.double(), Ok(48.0));
        assert_eq!(reader.uuid(), Ok(7));
        assert_eq!(reader.varint(), Ok(300));
        assert_eq!(reader.utf(16).as_deref(), Ok("héllo"));
        assert_eq!(reader.byte_array(2), Ok(vec![1, 2]));
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn limits_are_kept() {
        let mut writer = Writer::new();
        writer.utf("abcde");
        let bytes = writer.finish();
        assert_eq!(Reader::new(&bytes).utf(4), Err(Malformed));
        assert_eq!(Reader::new(&bytes).byte_array(4), Err(Malformed));
        assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xff, 0xff, 0x01]).varint(), Err(Malformed));
    }
}
