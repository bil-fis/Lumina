//! Binary serialization of a LIR `Program` into the `.lumina` section format.
//!
//! Layout: 16-byte header (`LUMI` magic, format version, flags, reserved),
//! bincode payload, then a 4-byte CRC32 covering header and payload.

use crate::Program;

/// Magic bytes at the start of every `.lumina` blob.
pub const MAGIC: [u8; 4] = *b"LUMI";
/// Current `.lumina` format version.
/// Version 2 added per-type static initialization chunks.
/// Version 3 added `extern_functions` for dynamic `extern fn` calls.
/// Version 4 added `clr_methods` for .NET CLR calls.
/// Version 5 added `Chunk::safepoints` for GC coordination (JIT-3).
/// Version 6 added `clr_object_types` / `clr_properties` for CLR instances.
pub const CURRENT_FORMAT_VERSION: u32 = 6;

const HEADER_LEN: usize = 16;
const TRAILER_LEN: usize = 4;

/// Errors produced while serializing or deserializing a program blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SerializeError {
    /// The blob does not start with the expected magic bytes.
    InvalidMagic {
        /// Magic bytes actually found.
        got: [u8; 4],
    },
    /// The blob uses a newer, unsupported format version.
    UnsupportedVersion {
        /// Version found in the blob.
        got: u32,
        /// Highest version supported by this build.
        max: u32,
    },
    /// The stored checksum does not match the computed one.
    ChecksumMismatch {
        /// Checksum stored in the blob.
        expected: u32,
        /// Checksum computed from the blob contents.
        got: u32,
    },
    /// The blob is shorter than the minimum header + trailer size.
    TooShort,
    /// The payload could not be encoded.
    Encode(String),
    /// The payload could not be decoded.
    Decode(String),
}

impl std::fmt::Display for SerializeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMagic { got } => write!(f, "invalid .lumina magic: {got:?}"),
            Self::UnsupportedVersion { got, max } => {
                write!(f, "unsupported .lumina version {got} (max {max})")
            }
            Self::ChecksumMismatch { expected, got } => {
                write!(
                    f,
                    "checksum mismatch: expected {expected:08x}, got {got:08x}"
                )
            }
            Self::TooShort => write!(f, ".lumina blob too short"),
            Self::Encode(message) => write!(f, "encode error: {message}"),
            Self::Decode(message) => write!(f, "decode error: {message}"),
        }
    }
}

impl std::error::Error for SerializeError {}

/// Serializes a program into a versioned, checksummed `.lumina` blob.
pub fn serialize_program(program: &Program) -> Result<Vec<u8>, SerializeError> {
    let payload = bincode::serde::encode_to_vec(program, bincode::config::standard())
        .map_err(|error| SerializeError::Encode(error.to_string()))?;

    let mut blob = Vec::with_capacity(HEADER_LEN + payload.len() + TRAILER_LEN);
    blob.extend_from_slice(&MAGIC);
    blob.extend_from_slice(&CURRENT_FORMAT_VERSION.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes()); // flags
    blob.extend_from_slice(&0u32.to_le_bytes()); // reserved
    blob.extend_from_slice(&payload);

    let checksum = crc32fast::hash(&blob);
    blob.extend_from_slice(&checksum.to_le_bytes());
    Ok(blob)
}

/// Deserializes a `.lumina` blob, validating magic, version and checksum.
pub fn deserialize_program(bytes: &[u8]) -> Result<Program, SerializeError> {
    if bytes.len() < HEADER_LEN + TRAILER_LEN {
        return Err(SerializeError::TooShort);
    }

    let mut magic = [0u8; 4];
    magic.copy_from_slice(&bytes[0..4]);
    if magic != MAGIC {
        return Err(SerializeError::InvalidMagic { got: magic });
    }

    let version = u32::from_le_bytes(bytes[4..8].try_into().expect("slice length checked"));
    // Format changes are not backward compatible (alpha has no compatibility
    // promise), so reject every version except the current one.
    if version != CURRENT_FORMAT_VERSION {
        return Err(SerializeError::UnsupportedVersion {
            got: version,
            max: CURRENT_FORMAT_VERSION,
        });
    }

    let split = bytes.len() - TRAILER_LEN;
    let expected = u32::from_le_bytes(bytes[split..].try_into().expect("slice length checked"));
    let got = crc32fast::hash(&bytes[..split]);
    if expected != got {
        return Err(SerializeError::ChecksumMismatch { expected, got });
    }

    let (program, _) = bincode::serde::decode_from_slice::<Program, _>(
        &bytes[HEADER_LEN..split],
        bincode::config::standard(),
    )
    .map_err(|error| SerializeError::Decode(error.to_string()))?;
    Ok(program)
}
