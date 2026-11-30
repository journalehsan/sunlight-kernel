//! The single boot mount configuration, shared by the legacy VFS and storagectl.
pub const MAX_FSTAB_ENTRIES: usize = 8;
#[cfg(not(any(feature = "vfs-c2c-fixture", feature = "vfs-c2j1b-fixture", feature = "vfs-user-data-fixture")))]
pub const FSTAB_TEXT: &str = include_str!("../etc/fstab");
#[cfg(all(feature = "vfs-c2c-fixture", not(any(feature = "vfs-c2j1b-fixture", feature = "vfs-user-data-fixture"))))]
pub const FSTAB_TEXT: &str = include_str!("../etc/fstab.vfs-c2c");
#[cfg(all(feature = "vfs-c2j1b-fixture", not(feature = "vfs-user-data-fixture")))]
pub const FSTAB_TEXT: &str = include_str!("../etc/fstab.vfs-c2j1b");
#[cfg(feature = "vfs-user-data-fixture")]
pub const FSTAB_TEXT: &str = include_str!("../etc/fstab.vfs-user-data");
pub const MAX_FSTAB_BYTES: usize = 4096;

pub fn parse_boot_fstab(
    length: usize,
    buffer: &mut [u8; MAX_FSTAB_BYTES],
    read: impl FnOnce(&mut [u8]) -> Option<usize>,
) -> Result<FstabTable<'_>, FstabError> {
    if length > buffer.len() {
        return Err(FstabError { line: 1, reason: "configuration exceeds 4096 bytes" });
    }
    if read(&mut buffer[..length]) != Some(length) {
        return Err(FstabError { line: 0, reason: "incomplete boot fstab read" });
    }
    let text = core::str::from_utf8(&buffer[..length])
        .map_err(|_| FstabError { line: 0, reason: "invalid boot fstab UTF-8" })?;
    parse_fstab(text)
}

#[derive(Debug, Clone, Copy)]
pub struct FstabEntry<'a> {
    pub device: &'a str,
    pub mountpoint: &'a str,
    pub fs_type: &'a str,
    pub options: &'a str,
}
pub type FstabTable<'a> = [Option<FstabEntry<'a>>; MAX_FSTAB_ENTRIES];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FstabError {
    pub line: usize,
    pub reason: &'static str,
}

/// Parse the canonical GPT GUID spelling into on-disk byte order.
pub fn parse_partuuid(source: &str) -> Option<[u8; 16]> {
    let s = source.strip_prefix("PARTUUID=")?.as_bytes();
    if s.len() != 36 || [8, 13, 18, 23].iter().any(|&i| s[i] != b'-') {
        return None;
    }
    let mut bytes = [0u8; 16];
    let mut digits = 0;
    for (i, &c) in s.iter().enumerate() {
        if [8, 13, 18, 23].contains(&i) {
            continue;
        }
        let n = (c as char).to_digit(16)? as u8;
        bytes[digits / 2] = (bytes[digits / 2] << 4) | n;
        digits += 1;
    }
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    (bytes != [0; 16]).then_some(bytes)
}

pub fn optional(entry: &FstabEntry<'_>) -> bool {
    entry.options.split(',').any(|s| s == "nofail")
}

pub fn user_data_uid(entry: &FstabEntry<'_>) -> Option<u32> {
    entry.options.split(',').find_map(|option| {
        let uid = option.strip_prefix("user-data=")?;
        if uid.is_empty() || (uid.len() > 1 && uid.starts_with('0'))
            || !uid.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        uid.parse().ok()
    })
}

pub fn parse_fstab(text: &str) -> Result<FstabTable<'_>, FstabError> {
    if text.len() > MAX_FSTAB_BYTES {
        return Err(FstabError {
            line: 1,
            reason: "configuration exceeds 4096 bytes",
        });
    }
    let mut table: FstabTable<'_> = [None; MAX_FSTAB_ENTRIES];
    let mut count = 0;
    for (index, line) in text.lines().enumerate() {
        let fail = |reason| FstabError {
            line: index + 1,
            reason,
        };
        let mut fields = line.split('#').next().unwrap_or("").split_whitespace();
        let Some(device) = fields.next() else {
            continue;
        };
        let mountpoint = fields.next().ok_or(fail("expected exactly four fields"))?;
        let fs_type = fields.next().ok_or(fail("expected exactly four fields"))?;
        let options = fields.next().ok_or(fail("expected exactly four fields"))?;
        if fields.next().is_some() {
            return Err(fail("expected exactly four fields"));
        }
        if count == MAX_FSTAB_ENTRIES {
            return Err(fail("too many entries"));
        }
        if !mountpoint.starts_with('/')
            || mountpoint.len() >= 128
            || (mountpoint != "/"
                && mountpoint[1..].split('/').any(|s| {
                    s.is_empty()
                        || s == "."
                        || s == ".."
                        || !s
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                }))
        {
            return Err(fail("invalid absolute target"));
        }
        match fs_type {
            "ramfs" | "tmpfs"
                if device == "/dev/ram0" && mountpoint == "/" && options == "defaults" => {}
            "bootfs" if device == "/dev/sda1" && mountpoint == "/boot" && options == "defaults" => {
            }
            "fat32" => {
                if parse_partuuid(device).is_none() {
                    return Err(fail("fat32 source requires a nonzero GPT PARTUUID"));
                }
                if mountpoint != "/mnt" && !mountpoint.starts_with("/mnt/") {
                    return Err(fail(
                        "ordinary FAT mounts are restricted to /mnt; no /state trust",
                    ));
                }
                let mut mode = false;
                let mut nofail = false;
                let mut private = false;
                for option in options.split(',') {
                    match option {
                        "defaults" | "rw" if !mode => mode = true,
                        "nofail" if !nofail => nofail = true,
                        option if !private && option.starts_with("user-data=") => private = true,
                        _ => {
                            return Err(fail(
                                "unsupported or duplicate FAT option",
                            ))
                        }
                    }
                }
                if !mode {
                    return Err(fail("explicit defaults or rw required"));
                }
                if private && (!mountpoint.starts_with("/mnt/")
                    || !options.split(',').any(|option| option == "rw")
                    || user_data_uid(&FstabEntry { device, mountpoint, fs_type, options }).is_none())
                {
                    return Err(fail("user-data requires an explicit rw grant, numeric UID and /mnt child"));
                }
            }
            _ => return Err(fail("unsupported filesystem or legacy entry")),
        }
        for old in table.iter().flatten() {
            if old.mountpoint == mountpoint {
                return Err(fail("duplicate target"));
            }
            if old.device == device
                || (fs_type == "fat32" && parse_partuuid(old.device) == parse_partuuid(device))
            {
                return Err(fail("duplicate source"));
            }
        }
        table[count] = Some(FstabEntry {
            device,
            mountpoint,
            fs_type,
            options,
        });
        count += 1;
    }
    Ok(table)
}

/// A configured GPT source belongs to storagectl. On invalid configuration,
/// fail closed for GPT boot automount rather than silently applying boot defaults
/// to an entry whose options could not be validated. Legacy raw media is unchanged.
pub fn defer_uuid_to_runtime(text: &str, uuid: &[u8; 16]) -> bool {
    defer_uuid_from_table(parse_fstab(text), uuid)
}

pub fn defer_uuid_from_table(
    table: Result<FstabTable<'_>, FstabError>,
    uuid: &[u8; 16],
) -> bool {
    if *uuid == [0; 16] {
        return false;
    }
    match table {
        Ok(entries) => entries
            .iter()
            .flatten()
            .any(|e| parse_partuuid(e.device).as_ref() == Some(uuid)),
        Err(_) => true,
    }
}

#[cfg(test)]
mod boot_policy_tests {
    use super::*;

    #[test]
    fn boot_inventory_controls_gpt_deferral() {
        let uuid = parse_partuuid("PARTUUID=12345678-1234-5678-1234-567812345678").unwrap();
        let seed = b"/dev/ram0 / tmpfs defaults\nPARTUUID=12345678-1234-5678-1234-567812345678 /mnt/data fat32 rw\n";
        let mut buffer = [0; MAX_FSTAB_BYTES];
        let table = parse_boot_fstab(seed.len(), &mut buffer, |buffer| {
            buffer.copy_from_slice(seed);
            Some(seed.len())
        }).unwrap();
        assert_eq!(table[1].unwrap().mountpoint, "/mnt/data");
        assert!(defer_uuid_from_table(Ok(table), &uuid));
        assert!(!defer_uuid_from_table(Ok(table), &[1; 16]));

        for (length, bytes) in [(0, None), (1, Some(b'\xff')), (MAX_FSTAB_BYTES + 1, None)] {
            let result = parse_boot_fstab(length, &mut buffer, |buffer| {
                buffer[0] = bytes?;
                Some(1)
            });
            assert!(result.is_err());
            assert!(defer_uuid_from_table(result, &uuid));
            assert!(!defer_uuid_from_table(result, &[0; 16]));
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResolveError {
    Missing,
    Ambiguous,
}
/// Resolve across the complete registry. Cloned GUIDs must fail closed.
pub fn resolve_uuid(
    uuid: [u8; 16],
    devices: impl IntoIterator<Item = (u64, [u8; 16])>,
) -> Result<u64, ResolveError> {
    let mut found = None;
    for (id, candidate) in devices {
        if uuid == candidate && uuid != [0; 16] {
            if found.is_some() {
                return Err(ResolveError::Ambiguous);
            }
            found = Some(id);
        }
    }
    found.ok_or(ResolveError::Missing)
}

/// nofail tolerates absence only; ambiguous identities always fail.
pub fn resolve_entry(
    entry: &FstabEntry<'_>,
    devices: impl IntoIterator<Item = (u64, [u8; 16])>,
) -> Result<Option<u64>, ResolveError> {
    let uuid = parse_partuuid(entry.device).ok_or(ResolveError::Missing)?;
    match resolve_uuid(uuid, devices) {
        Ok(id) => Ok(Some(id)),
        Err(ResolveError::Missing) if optional(entry) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "PARTUUID=12345678-1234-5678-9abc-123456789abc";

    #[test]
    fn private_grant_requires_explicit_rights_and_canonical_uid() {
        let text = std::format!("{ID} /mnt/work fat32 rw,user-data=1001");
        let table = parse_fstab(&text).unwrap();
        assert_eq!(user_data_uid(&table[0].unwrap()), Some(1001));
        for (target, opts) in [
            ("/mnt", "rw,user-data=0"),
            ("/state/work", "rw,user-data=0"),
            ("/mnt/work", "defaults,user-data=0"),
            ("/mnt/work", "rw,user-data=01"),
            ("/mnt/work", "rw,user-data=4294967296"),
            ("/mnt/work", "rw,user-data=1,user-data=2"),
        ] {
            assert!(parse_fstab(&std::format!("{ID} {target} fat32 {opts}")).is_err());
        }
    }
    #[cfg(feature = "vfs-c2c-fixture")]
    #[test]
    fn c2c_resolves_only_the_gpt_partition() {
        let table = parse_fstab(FSTAB_TEXT).unwrap();
        let entry = table[2].unwrap();
        let partition = [
            0x32, 0x52, 0x43, 0x7e, 0xd5, 0x1f, 0x04, 0x47, 0xa0, 0xbf, 0x21, 0xde, 0x06,
            0xea, 0x23, 0x2c,
        ];
        assert_eq!(entry.mountpoint, "/mnt");
        assert_eq!(resolve_entry(&entry, [(1, [0; 16]), (2, partition)]), Ok(Some(2)));
        assert_eq!(resolve_entry(&entry, [(1, [0; 16])]), Err(ResolveError::Missing));
        assert!(defer_uuid_to_runtime(FSTAB_TEXT, &partition));
    }
    #[test]
    fn legacy_and_comments() {
        let table = parse_fstab(FSTAB_TEXT).unwrap();
        assert_eq!(table[0].unwrap().fs_type, "bootfs");
        assert_eq!(table[1].unwrap().mountpoint, "/");
        assert_eq!(table[1].unwrap().fs_type, "tmpfs");
        assert!(parse_fstab("/dev/ram0 / ramfs defaults").is_ok());
        assert!(parse_fstab(" # blank\n").unwrap()[0].is_none());
    }
    #[test]
    fn strict_fields_options_and_state_boundary() {
        assert!(parse_fstab(&"#".repeat(MAX_FSTAB_BYTES + 1)).is_err());
        for line in [
            "a",
            "/dev/ram0 / ramfs defaults 0 0",
            "1 /mnt fat32 rw",
            "LABEL=SUNSTATE /state fat32 rw",
            "PARTUUID=00000000-0000-0000-0000-000000000000 /mnt fat32 rw",
        ] {
            assert!(parse_fstab(line).is_err(), "{line}");
        }
        for option in [
            "ro",
            "rw,ro",
            "rw,exec",
            "rw,rw",
            "defaults,rw",
            "nofail",
            "rw,",
            "rw,nofail,nofail",
        ] {
            assert!(parse_fstab(&std::format!("{ID} /mnt fat32 {option}")).is_err());
        }
        for target in [
            "/state",
            "/state/users",
            "/boot",
            "/",
            "/mnt/../state",
            "/mnt//x",
        ] {
            assert!(parse_fstab(&std::format!("{ID} {target} fat32 rw,nofail")).is_err());
        }
    }
    #[test]
    fn duplicate_sources_and_targets_and_capacity() {
        for line in [
            std::format!("{ID} /mnt/a fat32 rw\n{ID} /mnt/b fat32 rw"),
            std::format!(
                "{ID} /mnt fat32 rw\nPARTUUID=22345678-1234-5678-9abc-123456789abc /mnt fat32 rw"
            ),
            std::format!(
                "{ID} /mnt/a fat32 rw\n{} /mnt/b fat32 rw",
                ID.to_ascii_uppercase()
            ),
        ] {
            assert!(parse_fstab(&line).is_err());
        }
        let text = (1..=9)
            .map(|i| {
                std::format!("PARTUUID={i:08x}-1234-5678-9abc-123456789abc /mnt/{i} fat32 rw\n")
            })
            .collect::<std::string::String>();
        assert_eq!(parse_fstab(&text).unwrap_err().reason, "too many entries");
    }
    #[test]
    fn stable_resolution_and_missing_optional_policy() {
        let uuid = parse_partuuid(ID).unwrap();
        assert_eq!(&uuid[..4], &[0x78, 0x56, 0x34, 0x12]);
        assert_eq!(resolve_uuid(uuid, [(99, uuid)]), Ok(99));
        assert_eq!(resolve_uuid(uuid, [(2, uuid)]), Ok(2));
        assert_eq!(resolve_uuid(uuid, []), Err(ResolveError::Missing));
        assert_eq!(
            resolve_uuid(uuid, [(1, uuid), (2, uuid)]),
            Err(ResolveError::Ambiguous)
        );
        for (options, expected) in [("rw", false), ("rw,nofail", true)] {
            let text = std::format!("{ID} /mnt fat32 {options}");
            let entry = parse_fstab(&text).unwrap()[0].unwrap();
            assert_eq!(optional(&entry), expected);
            assert_eq!(
                resolve_entry(&entry, []),
                if expected {
                    Ok(None)
                } else {
                    Err(ResolveError::Missing)
                }
            );
            assert_eq!(resolve_entry(&entry, [(88, uuid)]), Ok(Some(88)));
            assert_eq!(
                resolve_entry(&entry, [(1, uuid), (2, uuid)]),
                Err(ResolveError::Ambiguous)
            );
            assert!(defer_uuid_to_runtime(&text, &uuid));
            assert!(defer_uuid_to_runtime("malformed", &uuid));
            assert!(!defer_uuid_to_runtime(FSTAB_TEXT, &[0; 16]));
        }
    }
}
