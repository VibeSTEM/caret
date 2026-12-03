//! 将布局帧中的 Serde 数据直接写入 CBOR。
//!
//! Qt 与 Rust 的布局帧约定使用定长数组和映射、binary64 浮点数，以及表示非有限值的 null。
//! `ciborium` 0.2.2 始终选用能无损表示数值的最短编码，无法锁定 binary64；它还会先尝试
//! binary16 转换，而 `half` 在 AArch64 的这条转换路径使用 Miri 不支持的内联汇编。
//! `layout_float_wire_format_differs_from_ciborium` 锁定编码差异，应用层的
//! `binary_open_frames_round_trip_the_complete_layout_in_document_order` 用独立解码器校验完整帧。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use serde::Serialize;
use serde::ser::{self, Impossible};

pub(super) fn encode(value: &(impl Serialize + ?Sized)) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    value
        .serialize(Encoder(&mut bytes))
        .map_err(|error| format!("layout.serialize: {error}"))?;
    Ok(bytes)
}

#[derive(Debug)]
struct FrameError(String);

impl std::fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for FrameError {}

impl ser::Error for FrameError {
    fn custom<T: std::fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

struct Encoder<'a>(&'a mut Vec<u8>);

impl Encoder<'_> {
    fn head(&mut self, major: u8, value: u64) {
        let tag = major << 5;
        match value {
            0..=23 => self.0.push(tag | value as u8),
            24..=0xff => self.0.extend_from_slice(&[tag | 24, value as u8]),
            0x100..=0xffff => {
                self.0.push(tag | 25);
                self.0.extend_from_slice(&(value as u16).to_be_bytes());
            }
            0x1_0000..=0xffff_ffff => {
                self.0.push(tag | 26);
                self.0.extend_from_slice(&(value as u32).to_be_bytes());
            }
            _ => {
                self.0.push(tag | 27);
                self.0.extend_from_slice(&value.to_be_bytes());
            }
        }
    }

    fn collection(mut self, major: u8, len: Option<usize>) -> Result<Self, FrameError> {
        let len = len.ok_or_else(|| FrameError("missing CBOR collection length".to_owned()))?;
        self.head(major, len as u64);
        Ok(self)
    }
}

macro_rules! widened {
    ($($method:ident($ty:ty) => $wide:ident),+ $(,)?) => {
        $(
            fn $method(self, value: $ty) -> Result<(), FrameError> {
                self.$wide(value.into())
            }
        )+
    };
}

macro_rules! unsupported {
    ($($method:ident($($arg:ident: $ty:ty),*) -> $result:ty),+ $(,)?) => {
        $(
            fn $method(self, $($arg: $ty),*) -> Result<$result, FrameError> {
                Err(FrameError(concat!("unsupported layout field: ", stringify!($method)).to_owned()))
            }
        )+
    };
}

impl ser::Serializer for Encoder<'_> {
    type Ok = ();
    type Error = FrameError;
    type SerializeSeq = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeTuple = Impossible<(), FrameError>;
    type SerializeTupleStruct = Impossible<(), FrameError>;
    type SerializeTupleVariant = Impossible<(), FrameError>;
    type SerializeStructVariant = Impossible<(), FrameError>;

    fn serialize_bool(self, value: bool) -> Result<(), FrameError> {
        self.0.push(if value { 0xf5 } else { 0xf4 });
        Ok(())
    }

    widened! {
        serialize_u8(u8) => serialize_u64,
        serialize_u16(u16) => serialize_u64,
        serialize_u32(u32) => serialize_u64,
        serialize_i8(i8) => serialize_i64,
        serialize_i16(i16) => serialize_i64,
        serialize_i32(i32) => serialize_i64,
        serialize_f32(f32) => serialize_f64,
    }

    fn serialize_u64(mut self, value: u64) -> Result<(), FrameError> {
        self.head(0, value);
        Ok(())
    }

    fn serialize_i64(mut self, value: i64) -> Result<(), FrameError> {
        if value < 0 {
            self.head(1, (-1 - value) as u64);
        } else {
            self.head(0, value as u64);
        }
        Ok(())
    }

    fn serialize_f64(self, value: f64) -> Result<(), FrameError> {
        // RFC 8949 binary64 保留精度且不依赖 Miri 不支持的半精度指令。
        if !value.is_finite() {
            return self.serialize_none();
        }
        self.0.push(0xfb);
        self.0.extend_from_slice(&value.to_be_bytes());
        Ok(())
    }

    fn serialize_char(self, value: char) -> Result<(), FrameError> {
        self.serialize_str(value.encode_utf8(&mut [0; 4]))
    }

    fn serialize_str(mut self, value: &str) -> Result<(), FrameError> {
        self.head(3, value.len() as u64);
        self.0.extend_from_slice(value.as_bytes());
        Ok(())
    }

    fn serialize_none(self) -> Result<(), FrameError> {
        self.0.push(0xf6);
        Ok(())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), FrameError> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), FrameError> {
        self.serialize_none()
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), FrameError> {
        self.serialize_none()
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), FrameError> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<(), FrameError> {
        Err(FrameError("unsupported layout enum".to_owned()))
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self, FrameError> {
        self.collection(4, len)
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self, FrameError> {
        self.collection(5, len)
    }

    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<Self, FrameError> {
        self.serialize_map(Some(len))
    }

    unsupported! {
        serialize_bytes(_value: &[u8]) -> (),
        serialize_unit_variant(_name: &'static str, _index: u32, _variant: &'static str) -> (),
        serialize_tuple(_len: usize) -> Self::SerializeTuple,
        serialize_tuple_struct(_name: &'static str, _len: usize) -> Self::SerializeTupleStruct,
        serialize_tuple_variant(_name: &'static str, _index: u32, _variant: &'static str, _len: usize) -> Self::SerializeTupleVariant,
        serialize_struct_variant(_name: &'static str, _index: u32, _variant: &'static str, _len: usize) -> Self::SerializeStructVariant,
    }
}

impl ser::SerializeSeq for Encoder<'_> {
    type Ok = ();
    type Error = FrameError;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), FrameError> {
        value.serialize(Encoder(self.0))
    }

    fn end(self) -> Result<(), FrameError> {
        Ok(())
    }
}

impl ser::SerializeMap for Encoder<'_> {
    type Ok = ();
    type Error = FrameError;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), FrameError> {
        key.serialize(Encoder(self.0))
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), FrameError> {
        value.serialize(Encoder(self.0))
    }

    fn end(self) -> Result<(), FrameError> {
        Ok(())
    }
}

impl ser::SerializeStruct for Encoder<'_> {
    type Ok = ();
    type Error = FrameError;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), FrameError> {
        ser::SerializeMap::serialize_entry(self, key, value)
    }

    fn end(self) -> Result<(), FrameError> {
        Ok(())
    }
}

#[cfg(all(test, not(miri)))]
mod tests {
    #[test]
    fn layout_float_wire_format_differs_from_ciborium() -> Result<(), Box<dyn std::error::Error>> {
        let mut compact = Vec::new();
        ciborium::into_writer(&1.0_f64, &mut compact)?;
        assert_eq!(compact, [0xf9, 0x3c, 0x00]);

        let encoded = super::encode(&1.0_f64)?;
        assert_eq!(encoded[0], 0xfb);
        assert_eq!(&encoded[1..], &1.0_f64.to_be_bytes());
        assert_eq!(super::encode(&f64::INFINITY)?, [0xf6]);
        Ok(())
    }
}
