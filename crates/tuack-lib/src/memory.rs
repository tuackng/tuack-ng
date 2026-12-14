//! 空间限制：配置中书写的数值与单位。

use std::fmt;
use std::str::FromStr;

use bytesize::ByteSize;
pub use bytesize::Unit;
use serde::{Deserializer, Serializer, de};

use crate::prelude::*;

/// 空间限制。
///
/// 格式化输出时保留解析时的单位，数值最多显示两位小数；
/// 解析时拒绝小数位数超过两位的数值。
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryLimit {
    value: f32,
    unit: Unit,
}

impl MemoryLimit {
    /// 实际字节数，评测与导出使用该值
    pub fn bytes(&self) -> ByteSize {
        let (factor, _) = unit_parts(&self.unit).expect("构造时已校验单位");
        ByteSize((f64::from(self.value) * factor as f64) as u64)
    }

    /// 配置中书写时使用的单位；未写单位时为 [`Unit::Byte`]
    pub const fn unit(&self) -> &Unit {
        &self.unit
    }
}

/// 单位对应的字节倍率与题面写法
fn unit_parts(unit: &Unit) -> Option<(u64, &'static str)> {
    Some(match unit {
        Unit::Byte => (1, "B"),
        Unit::KiloByte => (bytesize::KB, "KB"),
        Unit::MegaByte => (bytesize::MB, "MB"),
        Unit::GigaByte => (bytesize::GB, "GB"),
        Unit::TeraByte => (bytesize::TB, "TB"),
        Unit::PetaByte => (bytesize::PB, "PB"),
        Unit::ExaByte => (bytesize::EB, "EB"),
        Unit::KibiByte => (bytesize::KIB, "KiB"),
        Unit::MebiByte => (bytesize::MIB, "MiB"),
        Unit::GibiByte => (bytesize::GIB, "GiB"),
        Unit::TebiByte => (bytesize::TIB, "TiB"),
        Unit::PebiByte => (bytesize::PIB, "PiB"),
        Unit::ExbiByte => (bytesize::EIB, "EiB"),
        _ => return None,
    })
}

/// 数字部分的小数位数
fn decimal_places(number: &str) -> usize {
    match number.split_once('.') {
        Some((_, rest)) => rest.len(),
        None => 0,
    }
}

impl From<ByteSize> for MemoryLimit {
    fn from(bytes: ByteSize) -> Self {
        Self {
            value: bytes.as_u64() as f32,
            unit: Unit::Byte,
        }
    }
}

impl FromStr for MemoryLimit {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (number, rest) = text.split_at(
            text.find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(text.len()),
        );
        if decimal_places(number) > 2 {
            return Err(format!("空间限制最多两位小数：{text}"));
        }
        let value = number
            .parse::<f32>()
            .map_err(|_| format!("无法识别的空间限制数值 {text}"))?;
        if value == f32::INFINITY {
            return Err(format!("空间限制数值过大：{text}"));
        }
        let suffix = rest.trim_start();
        let unit = if suffix.is_empty() {
            Unit::Byte
        } else {
            suffix
                .parse::<Unit>()
                .map_err(|_| format!("无法识别的空间单位 {suffix}"))?
        };
        if unit_parts(&unit).is_none() {
            return Err(format!("暂不支持的空间单位 {unit:?}"));
        }
        Ok(Self { value, unit })
    }
}

impl fmt::Display for MemoryLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (_, suffix) = unit_parts(&self.unit).expect("构造时已校验单位");
        let text = format!("{:.2}", self.value);
        let text = text.trim_end_matches('0').trim_end_matches('.');
        write!(f, "{text} {suffix}")
    }
}

impl Serialize for MemoryLimit {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for MemoryLimit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MemoryLimitVisitor;

        impl de::Visitor<'_> for MemoryLimitVisitor {
            type Value = MemoryLimit;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("形如 \"512 MiB\" 的空间限制")
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                let bytes = u64::try_from(value)
                    .map_err(|_| E::invalid_value(de::Unexpected::Signed(value), &"非负整数"))?;
                Ok(ByteSize(bytes).into())
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(ByteSize(value).into())
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                value.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_any(MemoryLimitVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> MemoryLimit {
        text.parse()
            .unwrap_or_else(|error| panic!("{text} 应可解析：{error}"))
    }

    #[test]
    fn displays_written_unit() {
        for (text, expected) in [
            ("512 MiB", "512 MiB"),
            ("1024 MiB", "1024 MiB"),
            ("1024MiB", "1024 MiB"),
            ("1 GiB", "1 GiB"),
            ("1.5KiB", "1.5 KiB"),
            ("3 MB", "3 MB"),
            ("512 mb", "512 MB"),
            ("1G", "1 GB"),
            ("268435456", "268435456 B"),
        ] {
            assert_eq!(parse(text).to_string(), expected, "{text}");
        }
    }

    #[test]
    fn keeps_two_decimals() {
        for (text, expected) in [
            ("0.5 GiB", "0.5 GiB"),
            ("0.01 MiB", "0.01 MiB"),
            ("0.1 KiB", "0.1 KiB"),
            ("512.5 MB", "512.5 MB"),
        ] {
            assert_eq!(parse(text).to_string(), expected, "{text}");
        }
    }

    #[test]
    fn rejects_more_than_two_decimals() {
        for text in ["1.234 GiB", "0.001 MiB", "1.2.3 MiB", "1.234GiB"] {
            assert!(text.parse::<MemoryLimit>().is_err(), "{text}");
        }
    }

    #[test]
    fn rejects_invalid_numbers() {
        for text in [
            "", "MiB", "nan", "NaN", "inf", "-inf", "infinity", "-1 MiB", "-0.5 GiB", "+1 MiB",
            "1e3 MiB", "1 000 B",
        ] {
            assert!(text.parse::<MemoryLimit>().is_err(), "{text}");
        }
    }

    #[test]
    fn rejects_unknown_units() {
        for text in ["1 XiB", "1 foo", "1 MiB extra"] {
            assert!(text.parse::<MemoryLimit>().is_err(), "{text}");
        }
    }

    #[test]
    fn reports_infinite_values_as_too_large() {
        let overflow = format!("{} MiB", "9".repeat(40));
        let error = overflow.parse::<MemoryLimit>().unwrap_err();
        assert!(error.contains("数值过大"), "{error}");

        let error = "-inf".parse::<MemoryLimit>().unwrap_err();
        assert!(error.contains("无法识别"), "{error}");
    }

    #[test]
    fn saturates_byte_size_for_huge_values() {
        let limit = parse("1000000000000000000000000000000 MiB");
        assert_eq!(limit.bytes().as_u64(), u64::MAX);
    }

    #[test]
    fn accepts_bare_dot_forms() {
        assert_eq!(parse(".5 MiB").to_string(), "0.5 MiB");
        assert_eq!(parse("1. MiB").to_string(), "1 MiB");
    }

    #[test]
    fn converts_to_byte_size() {
        let limit = parse("1024 MiB");
        assert_eq!(limit.unit(), &Unit::MebiByte);
        assert_eq!(limit.bytes().as_u64(), bytesize::MIB * 1024);
        assert_eq!(limit.bytes().as_mib(), 1024.0);
    }

    #[test]
    fn round_trips_text() {
        for text in [
            "512 MiB",
            "1024 MiB",
            "0.5 GiB",
            "0.01 MiB",
            "512.5 MB",
            "1.5 KiB",
            "268435456",
        ] {
            let limit = parse(text);
            let reparsed = parse(&limit.to_string());
            assert_eq!(reparsed, limit, "{text}");
            assert_eq!(reparsed.bytes(), limit.bytes(), "{text}");
        }
    }

    #[test]
    fn round_trips_through_json() {
        for text in [
            "512 MiB",
            "1024 MiB",
            "0.5 GiB",
            "0.01 MiB",
            "512.5 MB",
            "268435456",
        ] {
            let limit = parse(text);
            let json = serde_json::to_string(&limit).unwrap();
            assert_eq!(json, format!("\"{limit}\""), "{text}");

            let decoded: MemoryLimit = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, limit, "{text}");
            assert_eq!(decoded.bytes(), limit.bytes(), "{text}");
        }

        let bytes: MemoryLimit = serde_json::from_str("268435456").unwrap();
        assert_eq!(bytes.to_string(), "268435456 B");
        assert_eq!(bytes.bytes().as_u64(), 268435456);
    }
}
