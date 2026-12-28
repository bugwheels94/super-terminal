//! Reading request fields. A missing or malformed required field is an error that is
//! answered to the client, never a silent default like `0` (which would e.g. delete
//! terminal 0 or broadcast to project group "0").

use anyhow::{anyhow, bail, Result};
use serde_json::Value;

/// Required integer field, e.g. `{"projectId": 3}`.
pub fn req_i64(data: &Value, field: &str) -> Result<i64> {
    data.get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| anyhow!("Missing or invalid {field}"))
}

/// The request data itself is the id, e.g. `get:project` with data `3`.
pub fn req_id(data: &Value) -> Result<i64> {
    data.as_i64().ok_or_else(|| anyhow!("Missing or invalid id"))
}

/// A terminal size from `{"cols": .., "rows": ..}`: both 1..=65535.
pub fn req_size(meta: &Value) -> Result<(u16, u16)> {
    let dim = |field: &str| -> Result<u16> {
        let v = meta.get(field).and_then(Value::as_u64).ok_or_else(|| anyhow!("Missing or invalid {field}"))?;
        match u16::try_from(v) {
            Ok(n) if n > 0 => Ok(n),
            _ => bail!("{field} must be between 1 and 65535"),
        }
    };
    Ok((dim("cols")?, dim("rows")?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn required_fields() {
        assert_eq!(req_i64(&json!({"id": 4}), "id").unwrap(), 4);
        assert!(req_i64(&json!({}), "id").is_err());
        assert!(req_i64(&json!({"id": "4"}), "id").is_err());
        assert_eq!(req_id(&json!(7)).unwrap(), 7);
        assert!(req_id(&json!(null)).is_err());
    }

    #[test]
    fn sizes() {
        assert_eq!(req_size(&json!({"cols": 80, "rows": 24})).unwrap(), (80, 24));
        assert!(req_size(&json!({"cols": 65536, "rows": 24})).is_err(), "no truncation to 0");
        assert!(req_size(&json!({"cols": 0, "rows": 24})).is_err());
        assert!(req_size(&json!({"rows": 24})).is_err());
    }
}
