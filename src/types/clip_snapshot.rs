// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Aatish Bagal

//! Clipboard snapshots exchanged between SynaptClip, Synapt and trusted peers.
//!
//! A snapshot is a bounded, text-only view of recent clips. The caps below apply
//! on every hop (SynaptClip's local API, the peer protocol and Synapt's local
//! API), so no side has to trust the other to have trimmed the payload.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Clips returned when the caller does not ask for a specific number.
pub const CLIP_SNAPSHOT_DEFAULT_LIMIT: usize = 20;

/// Most clips a single snapshot may carry.
pub const CLIP_SNAPSHOT_MAX_LIMIT: usize = 50;

/// Most characters of one clip's content carried in a snapshot.
pub const CLIP_MAX_CHARS: usize = 10_000;

/// Largest serialized snapshot, in bytes of JSON.
pub const CLIP_SNAPSHOT_MAX_BYTES: usize = 512 * 1024;

/// Longest search query accepted for a snapshot, in characters.
pub const CLIP_QUERY_MAX_CHARS: usize = 200;

/// One text clip in a snapshot. Field names follow [`crate::Clip`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipSummary {
    /// SynaptClip's id for the clip, valid only on the device that owns it.
    pub id: i64,
    /// Clip text, cut to [`CLIP_MAX_CHARS`] characters.
    pub content: String,
    /// When the clip was captured.
    pub created_at: DateTime<Utc>,
    /// Where the clip came from, such as an app name or a sending device.
    #[serde(default)]
    pub source_label: Option<String>,
    /// Whether the user pinned the clip.
    #[serde(default)]
    pub pinned: bool,
    /// Whether `content` was cut to fit the caps.
    #[serde(default)]
    pub content_truncated: bool,
}

/// A bounded list of recent clips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipSnapshot {
    /// Clips, newest or best match first, as the producer ordered them.
    pub clips: Vec<ClipSummary>,
    /// Whether clips were left out to respect the limit or the size cap.
    #[serde(default)]
    pub truncated: bool,
    /// When the snapshot was taken.
    pub fetched_at: DateTime<Utc>,
}

/// Turn a requested clip count into one inside `1..=CLIP_SNAPSHOT_MAX_LIMIT`.
/// A missing or zero request means the default.
pub fn clamp_clip_limit(requested: Option<usize>) -> usize {
    match requested {
        None | Some(0) => CLIP_SNAPSHOT_DEFAULT_LIMIT,
        Some(n) => n.min(CLIP_SNAPSHOT_MAX_LIMIT),
    }
}

/// Cut text to at most `max_chars` characters on a character boundary.
/// Returns the text and whether anything was removed.
pub fn truncate_chars(text: &str, max_chars: usize) -> (String, bool) {
    match text.char_indices().nth(max_chars) {
        Some((byte_index, _)) => (text[..byte_index].to_string(), true),
        None => (text.to_string(), false),
    }
}

impl ClipSnapshot {
    /// Apply every cap: keep at most `limit` clips (clamped), cut each clip to
    /// [`CLIP_MAX_CHARS`], then drop clips from the end until the JSON fits in
    /// [`CLIP_SNAPSHOT_MAX_BYTES`]. Sets `truncated` when clips are dropped.
    pub fn enforce_caps(&mut self, limit: usize) {
        let limit = clamp_clip_limit(Some(limit));
        if self.clips.len() > limit {
            self.clips.truncate(limit);
            self.truncated = true;
        }
        for clip in &mut self.clips {
            let (content, cut) = truncate_chars(&clip.content, CLIP_MAX_CHARS);
            if cut {
                clip.content = content;
                clip.content_truncated = true;
            }
        }

        let overhead = serde_json::to_vec(&ClipSnapshot {
            clips: Vec::new(),
            truncated: true,
            fetched_at: self.fetched_at,
        })
        .map(|v| v.len())
        .unwrap_or(0);
        let mut total = overhead;
        let mut keep = 0;
        for clip in &self.clips {
            // Each clip adds its own JSON plus a separating comma.
            let size = serde_json::to_vec(clip).map(|v| v.len()).unwrap_or(usize::MAX) + 1;
            if total.saturating_add(size) > CLIP_SNAPSHOT_MAX_BYTES {
                break;
            }
            total += size;
            keep += 1;
        }
        if keep < self.clips.len() {
            self.clips.truncate(keep);
            self.truncated = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: i64, content: &str) -> ClipSummary {
        ClipSummary {
            id,
            content: content.to_string(),
            created_at: DateTime::from_timestamp(1_760_000_000, 0).unwrap_or_default(),
            source_label: Some("Terminal".to_string()),
            pinned: id % 2 == 0,
            content_truncated: false,
        }
    }

    fn snapshot(clips: Vec<ClipSummary>) -> ClipSnapshot {
        ClipSnapshot {
            clips,
            truncated: false,
            fetched_at: DateTime::from_timestamp(1_760_000_100, 0).unwrap_or_default(),
        }
    }

    #[test]
    fn summary_and_snapshot_serde_round_trip() {
        let original = snapshot(vec![clip(1, "hello"), clip(2, "naive cafe")]);
        let json = serde_json::to_string(&original).expect("serialize");
        let back: ClipSnapshot = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, original);
        assert!(json.contains("\"created_at\":\"2025-"));
    }

    #[test]
    fn optional_fields_default_when_missing() {
        let json = r#"{"id":7,"content":"x","created_at":"2026-01-01T00:00:00Z"}"#;
        let parsed: ClipSummary = serde_json::from_str(json).expect("parse");
        assert_eq!(parsed.source_label, None);
        assert!(!parsed.pinned);
        assert!(!parsed.content_truncated);
    }

    #[test]
    fn limit_is_clamped() {
        assert_eq!(clamp_clip_limit(None), CLIP_SNAPSHOT_DEFAULT_LIMIT);
        assert_eq!(clamp_clip_limit(Some(0)), CLIP_SNAPSHOT_DEFAULT_LIMIT);
        assert_eq!(clamp_clip_limit(Some(5)), 5);
        assert_eq!(clamp_clip_limit(Some(10_000)), CLIP_SNAPSHOT_MAX_LIMIT);
    }

    #[test]
    fn truncate_respects_char_boundaries() {
        assert_eq!(truncate_chars("abc", 5), ("abc".to_string(), false));
        assert_eq!(truncate_chars("abcdef", 3), ("abc".to_string(), true));
        // Multi-byte characters are counted as characters, never split.
        assert_eq!(truncate_chars("\u{e9}\u{e9}\u{e9}", 2), ("\u{e9}\u{e9}".to_string(), true));
    }

    #[test]
    fn enforce_caps_limits_count_and_marks_truncated() {
        let mut snap = snapshot((0..30).map(|i| clip(i, "x")).collect());
        snap.enforce_caps(10);
        assert_eq!(snap.clips.len(), 10);
        assert!(snap.truncated);
    }

    #[test]
    fn enforce_caps_cuts_long_clips() {
        let long = "a".repeat(CLIP_MAX_CHARS + 50);
        let mut snap = snapshot(vec![clip(1, &long), clip(2, "short")]);
        snap.enforce_caps(10);
        assert_eq!(snap.clips[0].content.chars().count(), CLIP_MAX_CHARS);
        assert!(snap.clips[0].content_truncated);
        assert!(!snap.clips[1].content_truncated);
        assert!(!snap.truncated);
    }

    #[test]
    fn enforce_caps_keeps_payload_under_byte_cap() {
        // 50 clips of 10,000 four-byte characters is far over the byte cap.
        let heavy = "\u{1F600}".repeat(CLIP_MAX_CHARS);
        let mut snap = snapshot((0..50).map(|i| clip(i, &heavy)).collect());
        snap.enforce_caps(CLIP_SNAPSHOT_MAX_LIMIT);
        let size = serde_json::to_vec(&snap).expect("serialize").len();
        assert!(size <= CLIP_SNAPSHOT_MAX_BYTES, "{size} bytes");
        assert!(snap.truncated);
        assert!(!snap.clips.is_empty());
    }
}
