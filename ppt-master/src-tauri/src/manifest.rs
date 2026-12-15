//! Pinned versions, download addresses and checksums of everything PPT Master installs.
//! Every download is verified against these SHA-256 values before it is used.

/// `uv` installs Python and the libraries without touching the user's own Python.
pub const UV_VERSION: &str = "0.13.14";
pub const PYTHON_VERSION: &str = "3.12";

/// The official PPT Master skill package (MIT, Hugo He) — https://github.com/hugohe3/ppt-master
pub const SKILL_VERSION: &str = "6.11.0";
pub const SKILL_URL: &str =
    "https://github.com/hugohe3/ppt-master/releases/download/v6.11.0/ppt-master-skill-v6.11.0.zip";
pub const SKILL_SHA256: &str = "485e9e38767c2bf9040390843dfa8c4a887af2ea731db1f3739b5efe1ecbccd8";
/// Folder of the skill inside the release zip; everything else in the zip is ignored.
pub const SKILL_ZIP_PREFIX: &str = "ppt-master/skills/ppt-master/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    TarGz,
    Zip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UvAsset {
    pub file: &'static str,
    pub sha256: &'static str,
    pub kind: ArchiveKind,
    /// Name of the executable inside the archive.
    pub exe: &'static str,
}

impl UvAsset {
    pub fn url(&self) -> String {
        format!("https://github.com/astral-sh/uv/releases/download/{UV_VERSION}/{}", self.file)
    }
}

/// The uv build for an operating system and CPU (names as in `std::env::consts`).
pub fn uv_asset(os: &str, arch: &str) -> Option<UvAsset> {
    match (os, arch) {
        ("macos", "aarch64") => Some(UvAsset {
            file: "uv-aarch64-apple-darwin.tar.gz",
            sha256: "698daab0890891db80485b6f400c1952b322c651f0a2a0213ce933da91e6a368",
            kind: ArchiveKind::TarGz,
            exe: "uv",
        }),
        ("macos", "x86_64") => Some(UvAsset {
            file: "uv-x86_64-apple-darwin.tar.gz",
            sha256: "6d070845aa31c6733cc1e6e1900ffbbbfbaad6069a5a52a6ce5f745f179c9c3b",
            kind: ArchiveKind::TarGz,
            exe: "uv",
        }),
        ("windows", "x86_64") => Some(UvAsset {
            file: "uv-x86_64-pc-windows-msvc.zip",
            sha256: "6590eab7ee7abf178b34ac8213e3b9ecff61c79c04a4f84cc381481cd0269113",
            kind: ArchiveKind::Zip,
            exe: "uv.exe",
        }),
        _ => None,
    }
}

/// The uv build for the computer this app is running on.
pub fn current_uv_asset() -> Option<UvAsset> {
    uv_asset(std::env::consts::OS, std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_uv_build_for_each_supported_computer() {
        assert_eq!(uv_asset("macos", "aarch64").unwrap().file, "uv-aarch64-apple-darwin.tar.gz");
        assert_eq!(uv_asset("macos", "x86_64").unwrap().file, "uv-x86_64-apple-darwin.tar.gz");
        let win = uv_asset("windows", "x86_64").unwrap();
        assert_eq!((win.kind, win.exe), (ArchiveKind::Zip, "uv.exe"));
    }

    #[test]
    fn rejects_computers_without_a_uv_build() {
        assert!(uv_asset("linux", "x86_64").is_none());
        assert!(uv_asset("windows", "aarch64").is_none());
    }

    #[test]
    fn builds_the_download_address_from_the_pinned_version() {
        let url = uv_asset("macos", "aarch64").unwrap().url();
        assert_eq!(
            url,
            "https://github.com/astral-sh/uv/releases/download/0.13.14/uv-aarch64-apple-darwin.tar.gz"
        );
    }

    #[test]
    fn every_checksum_is_a_64_character_hex_string() {
        for (os, arch) in [("macos", "aarch64"), ("macos", "x86_64"), ("windows", "x86_64")] {
            let sum = uv_asset(os, arch).unwrap().sha256;
            assert!(sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit()), "{os}/{arch}");
        }
        assert!(SKILL_SHA256.len() == 64 && SKILL_SHA256.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn skill_url_matches_the_pinned_version() {
        assert!(SKILL_URL.contains(&format!("v{SKILL_VERSION}/ppt-master-skill-v{SKILL_VERSION}.zip")));
    }
}
