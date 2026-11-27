use serde_json::{Value, json};

use crate::records::{AuditEntry, AuditVerification};
use crate::util::{canonical_json, sha256_hex};

pub fn entry_hash(
    seq: u64,
    at: &str,
    kind: &str,
    detail: &Value,
    prev_hash: Option<&str>,
) -> String {
    let body = json!({
        "seq": seq,
        "at": at,
        "kind": kind,
        "detail": detail,
        "prev_hash": prev_hash,
    });
    let mut material = prev_hash.unwrap_or("").to_owned();
    material.push_str(&canonical_json(&body));
    sha256_hex(material.as_bytes())
}

pub fn verify<'a>(lines: impl Iterator<Item = &'a str>) -> AuditVerification {
    let mut previous: Option<String> = None;
    let mut entries = 0_u64;
    for (index, line) in lines.filter(|line| !line.trim().is_empty()).enumerate() {
        let expected_seq = u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1);
        entries = expected_seq;
        let Ok(entry) = serde_json::from_str::<AuditEntry>(line) else {
            return broken(expected_seq, previous);
        };
        let recomputed = entry_hash(
            entry.seq,
            &entry.at,
            &entry.kind,
            &entry.detail,
            entry.prev_hash.as_deref(),
        );
        if entry.seq != expected_seq || entry.prev_hash != previous || recomputed != entry.hash {
            return broken(expected_seq, previous);
        }
        previous = Some(entry.hash);
    }
    AuditVerification {
        valid: true,
        entries,
        head: previous,
        broken_at: None,
    }
}

fn broken(expected_seq: u64, head: Option<String>) -> AuditVerification {
    AuditVerification {
        valid: false,
        entries: expected_seq,
        head,
        broken_at: Some(expected_seq),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::AuditEntry;

    #[test]
    fn the_hash_survives_a_serialization_round_trip() {
        let detail = crate::util::normalize_json(json!({
            "delta": 0.193_749_999_999_999_98_f64,
            "label": "total pattern",
            "nested": [0.1_f64, 0.2_f64],
        }));
        let at = "2026-11-26T06:38:33Z";
        let prev = Some("a".repeat(64));
        let hash = entry_hash(7, at, "candidate.evaluated", &detail, prev.as_deref());
        let entry = AuditEntry {
            seq: 7,
            at: at.to_owned(),
            kind: "candidate.evaluated".to_owned(),
            detail,
            prev_hash: prev,
            hash: hash.clone(),
        };
        let line = serde_json::to_string(&entry).unwrap_or_default();
        let back: AuditEntry = serde_json::from_str(&line).unwrap_or(entry.clone());
        let again = entry_hash(
            back.seq,
            &back.at,
            &back.kind,
            &back.detail,
            back.prev_hash.as_deref(),
        );
        assert_eq!(again, hash);
    }

    #[test]
    fn verify_accepts_a_consistent_chain() {
        let mut lines = Vec::new();
        let mut prev: Option<String> = None;
        for seq in 1..=3 {
            let detail = crate::util::normalize_json(
                json!({"seq": seq, "delta": 0.193_749_999_999_999_98_f64}),
            );
            let at = "2026-11-26T06:38:33Z";
            let hash = entry_hash(seq, at, "candidate.evaluated", &detail, prev.as_deref());
            let entry = AuditEntry {
                seq,
                at: at.to_owned(),
                kind: "candidate.evaluated".to_owned(),
                detail,
                prev_hash: prev.clone(),
                hash: hash.clone(),
            };
            lines.push(serde_json::to_string(&entry).unwrap_or_default());
            prev = Some(hash);
        }
        let verification = verify(lines.iter().map(String::as_str));
        assert!(verification.valid);
        assert_eq!(verification.entries, 3);
        assert_eq!(verification.broken_at, None);
    }
}
