//! Test helpers: a tiny local web server and fake uv / Python / skill files, so the whole
//! installation can be tested without the internet. Unix only (the fakes are shell scripts).

use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::download::sha256_hex;
use crate::installer::Sources;
use crate::manifest::ArchiveKind;

pub type Hits = Arc<Mutex<HashMap<String, usize>>>;

/// Serves `routes` (path -> body) forever on a free local port; returns the base URL and hit counts.
pub async fn serve(routes: HashMap<String, Vec<u8>>) -> (String, Hits) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits: Hits = Arc::new(Mutex::new(HashMap::new()));
    let counted = hits.clone();
    let routes = Arc::new(routes);
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { break };
            let routes = routes.clone();
            let counted = counted.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                *counted.lock().unwrap().entry(path.clone()).or_insert(0) += 1;
                let (status, body) = match routes.get(&path) {
                    Some(body) => ("200 OK", body.clone()),
                    None => ("404 Not Found", b"missing".to_vec()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), hits)
}

pub fn hit_count(hits: &Hits, path: &str) -> usize {
    hits.lock().unwrap().get(path).copied().unwrap_or(0)
}

pub fn tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(encoder);
    for (name, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, name, *data).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

pub fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, data) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A fake `uv`: `uv venv … <dir>` creates `<dir>/bin/python` (a fake Python), `uv pip …` does nothing.
pub const FAKE_UV: &[u8] = br#"#!/bin/sh
if [ "$1" = "venv" ]; then
  for last; do :; done
  mkdir -p "$last/bin"
  cp "$FAKE_PYTHON_SRC" "$last/bin/python" 2>/dev/null || cat > "$last/bin/python" <<'PY'
#!/bin/sh
script="$1"
case "$script" in
  *attribution_guard.py)
    if [ -f "$(dirname "$script")/../GUARD_FAILS" ]; then echo "integrity check failed" >&2; exit 1; fi
    echo "guard ok"; exit 0;;
  *svg_quality_checker.py)
    if [ -f "$(dirname "$script")/../CHECK_FAILS" ]; then echo "[ERROR] page 3 breaks a rule" >&2; exit 2; fi
    echo "checked"; exit 0;;
  *svg_to_pptx.py)
    out=""; prev=""
    for a in "$@"; do if [ "$prev" = "-o" ]; then out="$a"; fi; prev="$a"; done
    mkdir -p "$(dirname "$out")"; echo "pptx" > "$out"; echo "[Done] Saved: $out"; exit 0;;
  *) echo "ran $script"; exit 0;;
esac
PY
  chmod +x "$last/bin/python"
  echo "Using CPython 3.12 (fake)"
  exit 0
fi
if [ "$1" = "pip" ] && [ -f "$(dirname "$0")/PIP_FAILS" ]; then echo "pip: network down" >&2; exit 1; fi
echo "uv $*"
exit 0
"#;

/// A fake skill zip with the layout of the real release.
pub fn fake_skill_zip(guard_fails: bool) -> Vec<u8> {
    let extra: &[(&str, &[u8])] = if guard_fails { &[("GUARD_FAILS", b"1")] } else { &[] };
    fake_skill_zip_with(extra)
}

/// Same, plus extra files inside the skill folder (e.g. `CHECK_FAILS` makes the quality check fail).
pub fn fake_skill_zip_with(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let base: [(&str, &[u8]); 7] = [
        ("ppt-master/README.md", b"ignored"),
        ("ppt-master/skills/ppt-master/SKILL.md", b"skill"),
        ("ppt-master/skills/ppt-master/requirements.txt", b"PyYAML>=6.0\n"),
        ("ppt-master/skills/ppt-master/scripts/attribution_guard.py", b"# guard"),
        ("ppt-master/skills/ppt-master/scripts/finalize_svg.py", b"# finalize"),
        ("ppt-master/skills/ppt-master/scripts/svg_quality_checker.py", b"# checker"),
        ("ppt-master/skills/ppt-master/scripts/svg_to_pptx.py", b"# export"),
    ];
    let mut entries: Vec<(String, &[u8])> = base.iter().map(|(n, d)| (n.to_string(), *d)).collect();
    for (name, data) in extra {
        entries.push((format!("ppt-master/skills/ppt-master/{name}"), *data));
    }
    let borrowed: Vec<(&str, &[u8])> = entries.iter().map(|(n, d)| (n.as_str(), *d)).collect();
    zip_bytes(&borrowed)
}

/// Sources pointing at a local server that serves a fake uv and the given skill zip.
pub struct Fixture {
    pub sources: Sources,
    pub hits: Hits,
}

pub async fn fixture(skill_zip: Vec<u8>, skill_version: &str) -> Fixture {
    let uv_archive = tar_gz(&[("uv-fake/uv", FAKE_UV), ("uv-fake/uvx", b"x")]);
    let mut routes = HashMap::new();
    routes.insert("/uv.tar.gz".to_string(), uv_archive.clone());
    routes.insert(format!("/skill-{skill_version}.zip"), skill_zip.clone());
    let (base, hits) = serve(routes).await;
    let sources = Sources {
        uv_version: "9.9.9".into(),
        uv_url: format!("{base}/uv.tar.gz"),
        uv_sha256: sha256_hex(&uv_archive),
        uv_kind: ArchiveKind::TarGz,
        uv_exe: "uv".into(),
        skill_version: skill_version.into(),
        skill_url: format!("{base}/skill-{skill_version}.zip"),
        skill_sha256: sha256_hex(&skill_zip),
        skill_prefix: "ppt-master/skills/ppt-master/".into(),
    };
    Fixture { sources, hits }
}
