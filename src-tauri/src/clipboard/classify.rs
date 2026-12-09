//! Pure classification helpers (no I/O): what kind of text was copied, which
//! files are images/videos, friendly app names and accent-folded search keys.

use once_cell::sync::Lazy;
use regex::Regex;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    Plain,
    Link,
    Color,
    Code,
}

impl TextKind {
    /// Sub-kind stored with `text` items (`None` for links, which are their own kind).
    pub fn tag(self) -> Option<&'static str> {
        match self {
            TextKind::Plain => Some("plain"),
            TextKind::Color => Some("color"),
            TextKind::Code => Some("code"),
            TextKind::Link => None,
        }
    }
}

pub fn classify_text(s: &str) -> TextKind {
    let t = s.trim();
    if t.is_empty() {
        return TextKind::Plain;
    }
    if is_link(t) {
        TextKind::Link
    } else if is_color(t) {
        TextKind::Color
    } else if looks_like_code(s) {
        TextKind::Code
    } else {
        TextKind::Plain
    }
}

/// A single URL (http/https/ftp/mailto/file) or a bare `www.` address.
pub fn is_link(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 4096 || t.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("www.") {
        let rest = &t[4..];
        return rest.contains('.') && !rest.starts_with('.') && !rest.ends_with('.');
    }
    if lower.starts_with("mailto:") {
        return t[7..].contains('@');
    }
    if !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("file:///"))
    {
        return false;
    }
    match url::Url::parse(t) {
        Ok(u) => u.scheme() == "file" || u.host_str().map(|h| !h.is_empty()).unwrap_or(false),
        Err(_) => false,
    }
}

static HEX_COLOR: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$").unwrap()
});
static FN_COLOR: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(?:rgba?|hsla?)\(\s*-?[\d.]+(?:deg|%)?\s*[,\s]\s*[\d.]+%?\s*[,\s]\s*[\d.]+%?\s*(?:[,/]\s*[\d.]+%?\s*)?\)$").unwrap()
});

/// CSS colors: `#fff`, `#7a3cff`, `#7a3cff80`, `rgb(…)`, `rgba(…)`, `hsl(…)`.
/// Short all-digit hex (`#123`) reads as an issue/ticket number, not a color.
pub fn is_color(s: &str) -> bool {
    let t = s.trim();
    if HEX_COLOR.is_match(t) {
        let digits = &t[1..];
        return !(digits.len() <= 4 && digits.chars().all(|c| c.is_ascii_digit()));
    }
    FN_COLOR.is_match(t)
}

static CODE_KEYWORD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"^\s*(?:fn|pub|impl|struct|enum|use|mod|let|const|var|function|class|def|import|export|from|return|async|await|interface|type|package|func|public|private|protected|static|using|namespace|#include|#define|if|elif|else|for|while|switch|case|try|catch|SELECT|INSERT|UPDATE|DELETE|CREATE|WITH|<\?php|<!DOCTYPE|<html|<div|echo|sudo|npm|cargo|git)\b",
    )
    .unwrap()
});

/// Heuristic: source code, JSON, markup or shell commands.
pub fn looks_like_code(s: &str) -> bool {
    let t = s.trim();
    if t.len() < 4 {
        return false;
    }
    if (t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']')) {
        if serde_json::from_str::<serde_json::Value>(t).is_ok() && t.contains(':') {
            return true;
        }
    }
    let lines: Vec<&str> = t.lines().take(200).collect();
    let mut score = 0;
    if lines.iter().any(|l| CODE_KEYWORD.is_match(l)) {
        score += 2;
    }
    if t.contains('{') && t.contains('}') {
        score += 1;
    }
    let semis = lines.iter().filter(|l| l.trim_end().ends_with(';')).count();
    if semis >= 1 {
        score += 1;
    }
    if lines.len() >= 2 && semis >= 2 {
        score += 1;
    }
    if lines.len() >= 2
        && lines
            .iter()
            .skip(1)
            .any(|l| l.starts_with("    ") || l.starts_with('\t'))
    {
        score += 1;
    }
    if ["=>", "->", "::", "!=", "===", "&&", "||", "();", "</"]
        .iter()
        .any(|op| t.contains(op))
    {
        score += 1;
    }
    score >= 3
}

const VIDEO_EXT: [&str; 9] = [
    "mp4", "mkv", "mov", "webm", "avi", "m4v", "wmv", "flv", "mpg",
];
const IMAGE_EXT: [&str; 11] = [
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "ico", "avif", "heic",
];

fn ext_of(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_video_path(p: &Path) -> bool {
    VIDEO_EXT.contains(&ext_of(p).as_str())
}

pub fn is_image_path(p: &Path) -> bool {
    IMAGE_EXT.contains(&ext_of(p).as_str())
}

/// Executable name as compared by the exclusion list: file name only,
/// lowercase, no `.exe` suffix.
fn exe_key(exe: &str) -> String {
    let name = exe.trim().rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).trim().to_string()
}

/// Is any of the apps behind this copy on the user's exclusion list?
/// Entries match by executable name, with or without `.exe` and any case.
pub fn is_excluded_app(apps: &[&str], excluded: &[String]) -> bool {
    apps.iter().map(|a| exe_key(a)).any(|key| {
        !key.is_empty() && excluded.iter().any(|e| exe_key(e) == key)
    })
}

/// `chrome.exe` → `Chrome`, `WINWORD.EXE` → `Word`.
pub fn friendly_app_name(exe: &str) -> String {
    let base = exe.trim();
    let base = if base.len() > 4 && base[base.len() - 4..].eq_ignore_ascii_case(".exe") {
        &base[..base.len() - 4]
    } else {
        base
    };
    let known = match base.to_ascii_lowercase().as_str() {
        "msedge" => Some("Edge"),
        "chrome" => Some("Chrome"),
        "firefox" => Some("Firefox"),
        "brave" => Some("Brave"),
        "opera" => Some("Opera"),
        "winword" => Some("Word"),
        "excel" => Some("Excel"),
        "powerpnt" => Some("PowerPoint"),
        "outlook" | "olk" => Some("Outlook"),
        "code" => Some("VS Code"),
        "explorer" => Some("Explorador"),
        "notepad" => Some("Bloc de notas"),
        "windowsterminal" => Some("Terminal"),
        "whatsapp" | "whatsapp.root" => Some("WhatsApp"),
        "telegram" => Some("Telegram"),
        "discord" => Some("Discord"),
        "slack" => Some("Slack"),
        "teams" | "ms-teams" => Some("Teams"),
        "acrobat" | "acrord32" => Some("Acrobat"),
        "captiontool" | "lightsper" => Some("Lightsper"),
        _ => None,
    };
    if let Some(k) = known {
        return k.to_string();
    }
    let lower_rest = base.chars().all(|c| !c.is_lowercase());
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => {
            let rest: String = chars.collect();
            let rest = if lower_rest {
                rest.to_lowercase()
            } else {
                rest
            };
            first.to_uppercase().collect::<String>() + &rest
        }
        None => String::new(),
    }
}

/// Lowercase and strip Spanish/Portuguese accents so "cancion" finds "Canción".
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert!(is_link("https://example.com/a?b=1"));
        assert!(is_link("  http://localhost:1420/  "));
        assert!(is_link("www.google.com"));
        assert!(is_link("mailto:ana@example.com"));
        assert!(!is_link("https://"));
        assert!(!is_link("mirá https://example.com"));
        assert!(!is_link("www."));
        assert!(!is_link("example.com"));
        assert_eq!(classify_text("https://github.com/x/y"), TextKind::Link);
    }

    #[test]
    fn colors() {
        for c in [
            "#fff",
            "#7A3CFF",
            "#7a3cff80",
            "#abcd",
            "rgb(10, 20, 30)",
            "rgba(10,20,30,0.5)",
            "hsl(270 80% 60%)",
            "HSLA(270, 80%, 60%, .4)",
            "rgb(10 20 30 / 50%)",
        ] {
            assert!(is_color(c), "{c}");
            assert_eq!(classify_text(c), TextKind::Color, "{c}");
        }
        for c in [
            "#123",
            "#12345",
            "#ggg",
            "rgb(1,2)",
            "color: red",
            "#7a3cff hola",
        ] {
            assert!(!is_color(c), "{c}");
        }
    }

    #[test]
    fn code() {
        assert!(looks_like_code("const x = foo();"));
        assert!(looks_like_code("fn main() {\n    println!(\"hi\");\n}"));
        assert!(looks_like_code("{\"a\": 1, \"b\": [1, 2]}"));
        assert!(looks_like_code("SELECT id, name FROM users WHERE id = 1;"));
        assert!(looks_like_code("def f(x):\n    return x * 2\n"));
        assert!(!looks_like_code("Hola, ¿cómo estás? Nos vemos mañana."));
        assert!(!looks_like_code("if you want; call me"));
        assert!(!looks_like_code("Lista:\n- pan\n- leche"));
        assert_eq!(
            classify_text("let a = [1, 2];\nlet b = a.len();"),
            TextKind::Code
        );
        assert_eq!(classify_text("Comprar pan"), TextKind::Plain);
    }

    #[test]
    fn media_paths() {
        assert!(is_video_path(Path::new("C:/v/Clip 1.MP4")));
        assert!(is_video_path(Path::new("a.webm")));
        assert!(!is_video_path(Path::new("a.png")));
        assert!(is_image_path(Path::new("C:/x/foto.JPG")));
        assert!(!is_image_path(Path::new("C:/x/doc.pdf")));
        assert!(!is_image_path(Path::new("C:/x/noext")));
    }

    #[test]
    fn excluded_apps_match_by_executable_name() {
        let list: Vec<String> = ["1password.exe", "KeePassXC", "Proton Pass.exe"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(is_excluded_app(&["1Password.EXE"], &list));
        assert!(is_excluded_app(&["keepassxc.exe"], &list), "entry without .exe");
        assert!(is_excluded_app(&["C:\\Apps\\Proton Pass.exe"], &list), "full path");
        assert!(is_excluded_app(&["chrome.exe", "1password.exe"], &list), "any candidate");
        assert!(!is_excluded_app(&["chrome.exe"], &list));
        assert!(!is_excluded_app(&["1password2.exe"], &list), "no substring match");
        assert!(!is_excluded_app(&[""], &["".to_string()]), "empty never matches");
        assert!(!is_excluded_app(&["chrome.exe"], &[]));
    }

    #[test]
    fn app_names() {
        assert_eq!(friendly_app_name("chrome.exe"), "Chrome");
        assert_eq!(friendly_app_name("WINWORD.EXE"), "Word");
        assert_eq!(friendly_app_name("MYTOOL.EXE"), "Mytool");
        assert_eq!(friendly_app_name("obsidian.exe"), "Obsidian");
        assert_eq!(friendly_app_name("SnippingTool.exe"), "SnippingTool");
        assert_eq!(friendly_app_name(""), "");
    }

    #[test]
    fn folding() {
        assert_eq!(fold("Canción ÑANDÚ"), "cancion nandu");
        assert_eq!(fold("Árbol"), "arbol");
    }
}
