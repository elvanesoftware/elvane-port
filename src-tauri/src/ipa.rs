use std::{fs::File, io::Read, path::Path};

use serde::Serialize;

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IpaInfo {
    pub bundle_id: String,
    pub name: String,
    pub version: String,
}

fn invalid(reason: &str) -> AppError {
    AppError::InvalidIpa(reason.to_string())
}

/// Apple's bundle-ID charset: letters, digits, dots and hyphens only, so the ID
/// is safe as a file name and in the <id>.<team> string sent to Apple.
fn is_valid_bundle_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains("..")
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// isideload extracts the whole archive to %TEMP%, so refuse archives that
/// would fill the disk (zip bombs) before it gets that far.
const MAX_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;

fn check_archive_size(entries: usize, unpacked: u64) -> Result<(), AppError> {
    if entries > MAX_ENTRIES {
        return Err(invalid("too many files in the archive"));
    }
    if unpacked > MAX_UNPACKED_BYTES {
        return Err(invalid("the app is too large when unpacked"));
    }
    Ok(())
}

/// Reads the app's bundle ID, name and version from the single
/// `Payload/*.app/Info.plist` inside an `.ipa`. Anything that is not a valid
/// `.ipa` (a plain zip, a renamed file, a folder) is rejected with
/// `AppError::InvalidIpa`.
pub fn read_ipa_info(path: &Path) -> Result<IpaInfo, AppError> {
    if !path.is_file() {
        return Err(invalid("not a file"));
    }
    let file = File::open(path).map_err(|e| invalid(&format!("cannot open: {e}")))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|_| invalid("not a zip archive"))?;

    // Declared (uncompressed) sizes come from the zip directory; summing them
    // reads no file data.
    check_archive_size(zip.len(), 0)?;
    let mut unpacked: u64 = 0;
    for i in 0..zip.len() {
        let size = zip.by_index_raw(i).map(|f| f.size()).unwrap_or(0);
        unpacked = unpacked.saturating_add(size);
        check_archive_size(zip.len(), unpacked)?;
    }

    let mut plist_names = Vec::new();
    for name in zip.file_names() {
        let Ok(name) = name else { continue };
        let parts: Vec<&str> = name.split('/').collect();
        if parts.len() == 3
            && parts[0] == "Payload"
            && parts[1].ends_with(".app")
            && parts[2] == "Info.plist"
        {
            plist_names.push(name.to_string());
        }
    }
    if plist_names.len() != 1 {
        return Err(invalid("expected exactly one Payload/*.app/Info.plist"));
    }

    let mut bytes = Vec::new();
    zip.by_name(&plist_names[0])
        .map_err(|_| invalid("cannot read Info.plist"))?
        .take(5_000_000)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid("cannot read Info.plist"))?;

    let value = plist::Value::from_reader(std::io::Cursor::new(bytes))
        .map_err(|_| invalid("Info.plist is not valid"))?;
    let dict = value
        .as_dictionary()
        .ok_or_else(|| invalid("Info.plist is not a dictionary"))?;
    let get = |key: &str| {
        dict.get(key)
            .and_then(|v| v.as_string())
            .map(|s| s.to_string())
    };

    let bundle_id = get("CFBundleIdentifier").ok_or_else(|| invalid("no bundle identifier"))?;
    if !is_valid_bundle_id(&bundle_id) {
        return Err(invalid("bundle identifier has unexpected characters"));
    }
    let name = get("CFBundleDisplayName")
        .or_else(|| get("CFBundleName"))
        .unwrap_or_else(|| bundle_id.clone());
    let version = get("CFBundleShortVersionString")
        .or_else(|| get("CFBundleVersion"))
        .unwrap_or_default();

    Ok(IpaInfo {
        bundle_id,
        name,
        version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn read_ipa_info_reads_tiny() {
        let info = read_ipa_info(&fixture("tiny.ipa")).unwrap();
        assert_eq!(info.bundle_id, "com.example.tiny");
        assert_eq!(info.name, "Tiny");
        assert_eq!(info.version, "1.0");
    }

    #[test]
    fn read_ipa_info_rejects_non_ipa() {
        let zip_err = read_ipa_info(&fixture("not-an-ipa.zip")).unwrap_err();
        assert!(matches!(zip_err, AppError::InvalidIpa(_)));
        assert_eq!(zip_err.as_ref(), "invalid_ipa");

        let txt = std::env::temp_dir().join("elvane-port-test-not-an-ipa.txt");
        std::fs::write(&txt, "hello").unwrap();
        let txt_err = read_ipa_info(&txt).unwrap_err();
        std::fs::remove_file(&txt).ok();
        assert!(matches!(txt_err, AppError::InvalidIpa(_)));

        // A folder is rejected too.
        let dir_err = read_ipa_info(&fixture("")).unwrap_err();
        assert!(matches!(dir_err, AppError::InvalidIpa(_)));
    }

    fn zip_with_bundle_id(id: &str, name: &str) -> PathBuf {
        use std::io::Write;
        let mut dict = plist::Dictionary::new();
        dict.insert("CFBundleIdentifier".into(), plist::Value::String(id.into()));
        let mut buf = Vec::new();
        plist::Value::Dictionary(dict).to_writer_xml(&mut buf).unwrap();
        let path = std::env::temp_dir().join(name);
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        z.start_file("Payload/Evil.app/Info.plist", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&buf).unwrap();
        z.finish().unwrap();
        path
    }

    #[test]
    fn read_ipa_info_rejects_bad_bundle_id() {
        for (i, id) in ["../evil", "C:\\x", "\\\\host\\share\\x", "a..b", ".a", "a.", ""].iter().enumerate() {
            let p = zip_with_bundle_id(id, &format!("elvane-port-bad-id-{i}.ipa"));
            let r = read_ipa_info(&p);
            std::fs::remove_file(&p).ok();
            assert!(matches!(r, Err(AppError::InvalidIpa(_))), "accepted {id:?}");
        }
    }

    #[test]
    fn archive_size_caps() {
        assert!(check_archive_size(100_000, MAX_UNPACKED_BYTES).is_ok());
        assert!(matches!(
            check_archive_size(100_001, 0),
            Err(AppError::InvalidIpa(_))
        ));
        assert!(matches!(
            check_archive_size(1, MAX_UNPACKED_BYTES + 1),
            Err(AppError::InvalidIpa(_))
        ));
    }

    #[test]
    fn read_ipa_info_rejects_too_many_entries() {
        let path = std::env::temp_dir().join("elvane-port-many-entries.ipa");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..=MAX_ENTRIES {
            z.start_file(format!("Payload/X.app/f{i}"), opts).unwrap();
        }
        z.finish().unwrap();
        let r = read_ipa_info(&path);
        std::fs::remove_file(&path).ok();
        assert!(matches!(r, Err(AppError::InvalidIpa(m)) if m.contains("too many")));
    }

    #[test]
    fn fixture_ipa_reads() {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.ipa");
        let info = read_ipa_info(&p).unwrap();
        println!("{info:?}");
        assert!(!info.bundle_id.is_empty());
    }
}
