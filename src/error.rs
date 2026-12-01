use std::{error, fmt};

#[derive(Debug)]
pub enum Error {
    /// a VLQ string was malformed and data was left over
    VlqLeftover,
    /// a VLQ string was empty and no values could be decoded.
    VlqNoValues,
    /// The input encoded a number that didn't fit into 32 bits.
    VlqOverflow,
    /// a VLQ string contained a byte that is not a base64 digit
    VlqInvalidBase64(u8),
    /// `serde_json` parsing failure
    BadJson(serde_json::Error),
    /// a mapping segment had an unsupported size
    BadSegmentSize(u32),
    /// a reference to a non existing source was encountered
    BadSourceReference(u32),
    /// a reference to a non existing name was encountered
    BadNameReference(u32),
    /// the `scopes` or `ranges` information is malformed or inconsistent
    InvalidScopes(&'static str),
    /// the sections of an index map are malformed
    InvalidIndexMap(&'static str),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::VlqLeftover => write!(f, "VLQ string was malformed and data was left over"),
            Error::VlqNoValues => write!(f, "VLQ string was empty and no values could be decoded"),
            Error::VlqOverflow => {
                write!(f, "The input encoded a number that didn't fit into 32 bits")
            }
            Error::VlqInvalidBase64(byte) => {
                write!(f, "VLQ string contained the invalid base64 byte {byte:#04x}")
            }
            Error::BadJson(err) => write!(f, "JSON parsing error: {err}"),
            Error::BadSegmentSize(size) => {
                write!(f, "Mapping segment had an unsupported size of {size}")
            }
            Error::BadSourceReference(idx) => {
                write!(f, "Reference to non-existing source at position {idx}")
            }
            Error::BadNameReference(idx) => {
                write!(f, "Reference to non-existing name at position {idx}")
            }
            Error::InvalidScopes(reason) => write!(f, "Invalid scopes or ranges: {reason}"),
            Error::InvalidIndexMap(reason) => write!(f, "Invalid index map: {reason}"),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        if let Self::BadJson(err) = self { Some(err) } else { None }
    }
}

/// The result of decoding.
pub type Result<T> = std::result::Result<T, Error>;

impl From<serde_json::Error> for Error {
    fn from(err: serde_json::Error) -> Error {
        Error::BadJson(err)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use super::*;

    fn bad_json_error() -> serde_json::Error {
        serde_json::from_str::<u32>("not a number").unwrap_err()
    }

    #[test]
    fn display_messages() {
        assert_eq!(
            Error::VlqLeftover.to_string(),
            "VLQ string was malformed and data was left over"
        );
        assert_eq!(
            Error::VlqNoValues.to_string(),
            "VLQ string was empty and no values could be decoded"
        );
        assert_eq!(
            Error::VlqOverflow.to_string(),
            "The input encoded a number that didn't fit into 32 bits"
        );
        assert_eq!(
            Error::VlqInvalidBase64(b'!').to_string(),
            "VLQ string contained the invalid base64 byte 0x21"
        );
        assert!(Error::BadJson(bad_json_error()).to_string().starts_with("JSON parsing error:"));
        assert_eq!(
            Error::BadSegmentSize(7).to_string(),
            "Mapping segment had an unsupported size of 7"
        );
        assert_eq!(
            Error::BadSourceReference(3).to_string(),
            "Reference to non-existing source at position 3"
        );
        assert_eq!(
            Error::BadNameReference(9).to_string(),
            "Reference to non-existing name at position 9"
        );
        assert_eq!(
            Error::InvalidScopes("empty item").to_string(),
            "Invalid scopes or ranges: empty item"
        );
        assert_eq!(Error::InvalidIndexMap("unsorted").to_string(), "Invalid index map: unsorted");
    }

    #[test]
    fn error_source() {
        // Only `BadJson` wraps an underlying error.
        assert!(Error::BadJson(bad_json_error()).source().is_some());
        assert!(Error::VlqLeftover.source().is_none());
        assert!(Error::BadSegmentSize(1).source().is_none());
    }

    #[test]
    fn from_serde_json_error() {
        let err: Error = bad_json_error().into();
        assert!(matches!(err, Error::BadJson(_)));
    }
}
