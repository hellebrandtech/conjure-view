//! Turns what was asked for (a link or a file) into a URL the window can load.

use std::path::{Component, Path, Prefix};

use url::Url;

/// `pages` is where a small wrapper page is written for files that need one.
pub fn resolve(what: &str, cwd: &Path, pages: &Path, id: &str) -> Result<String, String> {
    if what.starts_with("http://") || what.starts_with("https://") {
        return Ok(Url::parse(what).map_err(|e| e.to_string())?.into());
    }
    let path = std::path::absolute(cwd.join(what)).map_err(|e| e.to_string())?;
    // Even looking at \\server\share sends that server the user's Windows sign-in.
    if let Some(Component::Prefix(p)) = path.components().next()
        && !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    {
        return Err("that is on another computer; copy it to this one first".into());
    }
    if !path.is_file() {
        // "example.com/page" without the https://
        let host = what.split('/').next().unwrap_or_default();
        let is_host = host.contains('.') && !what.contains(['\\', ':', ' ']) && !host.starts_with('.');
        return match Url::parse(&format!("https://{what}")) {
            Ok(url) if is_host => Ok(url.into()),
            _ => Err(format!("no such file: {}", path.display())),
        };
    }

    let file = Url::from_file_path(&path).map_err(|_| "cannot make a link to that file")?;
    let src = escape(file.as_str());
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let body = match ext.as_str() {
        "html" | "htm" => return Ok(file.into()),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif" | "ico" => {
            format!("<img src=\"{src}\">")
        }
        "mp4" | "webm" | "mov" | "m4v" | "mkv" => {
            format!("<video src=\"{src}\" autoplay loop controls></video>")
        }
        "mp3" | "wav" | "ogg" | "m4a" | "flac" => {
            format!("<audio src=\"{src}\" autoplay controls></audio>")
        }
        "pdf" => format!("<iframe src=\"{src}\"></iframe>"),
        _ => {
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let text = String::from_utf8(bytes)
                .ok()
                .filter(|t| !t.contains('\0'))
                .ok_or_else(|| format!("cannot show .{ext} files; convert it to PDF first"))?;
            format!("<pre>{}</pre>", escape(&text))
        }
    };
    let page = pages.join(format!("{id}.html"));
    std::fs::write(&page, include_str!("page.html").replace("{{body}}", &body))
        .map_err(|e| e.to_string())?;
    Ok(Url::from_file_path(&page).map_err(|_| "bad page path")?.into())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(what: &str) -> Result<String, String> {
        let dir = std::env::temp_dir();
        resolve(what, &dir, &dir, "conjure-test")
    }

    #[test]
    fn links() {
        assert_eq!(go("https://example.com/a").unwrap(), "https://example.com/a");
        assert_eq!(go("example.com/a").unwrap(), "https://example.com/a");
        assert!(go("missing file.pdf").is_err());
        assert!(go(r"C:\nope\x.png").is_err());
        for share in [r"\\host\share\x.png", "//host/share/x.png", r"\\?\UNC\host\share\x.png"] {
            assert!(go(share).unwrap_err().contains("another computer"), "{share}");
        }
    }

    #[test]
    fn text_files_cannot_inject_markup() {
        let dir = std::env::temp_dir();
        let file = dir.join("conjure-test-input.txt");
        std::fs::write(&file, "<script>alert(1)</script>").unwrap();
        let url = go(file.to_str().unwrap()).unwrap();
        let page = std::fs::read_to_string(Url::parse(&url).unwrap().to_file_path().unwrap()).unwrap();
        assert!(page.contains("&lt;script&gt;alert(1)"));
        assert!(!page.contains("<script>alert"));
    }
}
