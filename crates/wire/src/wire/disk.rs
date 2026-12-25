//! Disk space as reported by the daemon, not as measured by this app.

pub use subc_control::disk::DiskStatus;

/// A missing measurement is unknown. A present reading carries the daemon's
/// own low-space verdict and the measurement behind it.
pub fn reading(disk: Option<&DiskStatus>) -> Option<DiskStatus> {
    disk.cloned()
}

/// A storage warning is one issue, not another unhealthy module. Only
/// Subconscious decides when free space is low and when it has recovered.
pub fn low(reading: Option<&DiskStatus>) -> Option<&DiskStatus> {
    reading.filter(|disk| disk.low)
}

pub fn warning(disk: &DiskStatus) -> String {
    let free = if disk.available_bytes >= 1_000_000_000 {
        format!("{:.1} GB", disk.available_bytes as f64 / 1e9)
    } else {
        crate::model::bytes(disk.available_bytes)
    };
    format!(
        "Only {free} free on the disk that holds {}. Chats, boards and memories may not save.",
        disk.path
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use subc_control::ClientControlResponse;

    fn from_reply(body: &[u8]) -> Option<DiskStatus> {
        // The client owns the conversion from the frame to ServerDescription,
        // which cannot be constructed outside its crate. Decode with the same
        // published control response type to get the DiskStatus it carries.
        let ClientControlResponse::ServerDescribe { disk, .. } =
            serde_json::from_slice(body).unwrap()
        else {
            panic!("expected a server.describe response");
        };
        reading(disk.as_deref())
    }

    #[test]
    fn low_disk_reading_keeps_every_field() {
        assert_eq!(
            from_reply(fixture_bytes!("server-describe-disk-v1/low.json")),
            Some(DiskStatus {
                path: "/example/cortexkit/data".into(),
                available_bytes: 1_610_612_736,
                total_bytes: 107_374_182_400,
                low: true,
                checked_at_ms: 1_800_000_000_000,
            }),
        );
    }

    #[test]
    fn healthy_disk_reading_is_known() {
        assert_eq!(
            from_reply(fixture_bytes!("server-describe-disk-v1/healthy.json")),
            Some(DiskStatus {
                path: "/example/cortexkit/data".into(),
                available_bytes: 45_097_156_608,
                total_bytes: 107_374_182_400,
                low: false,
                checked_at_ms: 1_800_000_000_000,
            }),
        );
    }

    #[test]
    fn absent_disk_reading_is_unknown_not_healthy() {
        assert_eq!(
            from_reply(fixture_bytes!("server-describe-disk-v1/legacy.json")),
            None,
            "a reply without a disk measurement is not a healthy reading",
        );
    }
}
