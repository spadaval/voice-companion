//! What the user chose on the settings page, in one small JSON file. A call
//! reads it when it starts, so a change applies to the next call.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use url::Url;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The computer that runs T3 Code and LoR, as an address such as
    /// `https://home.example.net`.
    pub server: Option<String>,
    /// Exact device names. Without one, the system default is used.
    pub microphone: Option<String>,
    pub speaker: Option<String>,
    pub browser: bool,
    // Set in the file only: the defaults suit nearly everyone.
    pub browser_port: u16,
    pub lor: Option<String>,
    pub codex: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: None,
            microphone: None,
            speaker: None,
            browser: false,
            browser_port: 9222,
            lor: None,
            codex: None,
        }
    }
}

impl Settings {
    pub fn path() -> Result<PathBuf> {
        let folder = if cfg!(windows) {
            env::var_os("APPDATA").map(PathBuf::from)
        } else if cfg!(target_os = "macos") {
            home().map(|home| home.join("Library/Application Support"))
        } else {
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| home().map(|home| home.join(".config")))
        };
        Ok(folder
            .context("No settings folder")?
            .join("LoRA")
            .join("settings.json"))
    }

    pub fn load() -> Result<Self> {
        Self::read(&Self::path()?)
    }

    fn read(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).context("Check settings file"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).context("Check settings file"),
        }
    }

    pub fn save(&self) -> Result<()> {
        self.write(&Self::path()?)
    }

    fn write(&self, path: &Path) -> Result<()> {
        let folder = path.parent().context("No settings folder")?;
        fs::create_dir_all(folder)?;
        // Replace the file whole, so a crash cannot leave half of one.
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.persist(path)?;
        Ok(())
    }

    /// The address of T3 Code's tools for other programs.
    pub fn t3_url(&self) -> Option<String> {
        let server = self.server.as_deref()?.trim_end_matches('/');
        Some(format!("{server}/mcp"))
    }

    /// LoR runs beside T3 Code, on its usual port, unless the file says otherwise.
    pub fn lor_url(&self) -> Option<String> {
        if let Some(address) = &self.lor {
            return Some(address.trim_end_matches('/').to_owned());
        }
        let server = Url::parse(self.server.as_deref()?).ok()?;
        Some(format!("http://{}:3847", server.host_str()?))
    }

    /// The Codex CLI. An app opened from Finder or Explorer has a short PATH, so
    /// the usual install folders are searched too.
    pub fn codex_path(&self) -> Option<PathBuf> {
        if let Some(path) = &self.codex {
            return Some(path.clone());
        }
        let name = if cfg!(windows) { "codex.exe" } else { "codex" };
        let mut folders: Vec<PathBuf> = env::var_os("PATH")
            .map(|path| env::split_paths(&path).collect())
            .unwrap_or_default();
        folders.extend(install_folders());
        folders
            .into_iter()
            .map(|folder| folder.join(name))
            .find(|path| path.is_file())
            .or_else(npm_codex)
    }
}

fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn install_folders() -> Vec<PathBuf> {
    let mut folders = vec![];
    if cfg!(windows) {
        if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            folders.push(local.join(r"Programs\OpenAI\Codex\bin"));
        }
    } else {
        folders.push("/opt/homebrew/bin".into());
        folders.push("/usr/local/bin".into());
        folders.extend(home().map(|home| home.join(".local/bin")));
    }
    folders
}

/// npm puts a `codex.cmd` script on PATH, which cannot carry our input and
/// output. The real program is inside the package.
fn npm_codex() -> Option<PathBuf> {
    fn find(folder: &Path, depth: u8) -> Option<PathBuf> {
        let entries: Vec<_> = fs::read_dir(folder).ok()?.flatten().collect();
        entries
            .iter()
            .map(|entry| entry.path())
            .find(|path| path.is_file() && path.ends_with("codex.exe"))
            .or_else(|| {
                (depth > 0).then(|| {
                    entries
                        .iter()
                        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                        .find_map(|entry| find(&entry.path(), depth - 1))
                })?
            })
    }
    let npm = PathBuf::from(env::var_os("APPDATA")?).join(r"npm\node_modules\@openai");
    cfg!(windows).then(|| find(&npm, 7))?
}

/// The origin of a pasted address. A bare name such as `home.example.net` gets https.
pub fn server_address(text: &str) -> Result<String> {
    let text = text.trim();
    ensure!(
        !text.is_empty() && !text.contains(char::is_whitespace),
        "Not an address"
    );
    let url = if text.contains("://") {
        Url::parse(text)?
    } else {
        Url::parse(&format!("https://{text}"))?
    };
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url
                .host_str()
                .is_some_and(|host| host == "localhost" || host.contains(['.', ':']))
            && url.username().is_empty()
            && url.password().is_none(),
        "Not an address"
    );
    Ok(url.origin().ascii_serialization())
}

#[test]
fn a_pasted_address_gives_both_services() {
    for pasted in [
        "https://home.example.net/mcp",
        " home.example.net \n",
        "https://home.example.net/settings?tab=sharing",
    ] {
        let settings = Settings {
            server: Some(server_address(pasted).unwrap()),
            ..Settings::default()
        };
        assert_eq!(
            settings.t3_url().unwrap(),
            "https://home.example.net/mcp",
            "{pasted}"
        );
        assert_eq!(settings.lor_url().unwrap(), "http://home.example.net:3847");
    }
    assert_eq!(
        server_address("http://127.0.0.1:3773/").unwrap(),
        "http://127.0.0.1:3773"
    );
    for bad in [
        "",
        "two words",
        "word",
        "file:///etc",
        "https://me:pw@example.net",
    ] {
        assert!(server_address(bad).is_err(), "{bad}");
    }
    let moved = Settings {
        lor: Some("https://lor.example.net/".into()),
        ..Settings::default()
    };
    assert_eq!(moved.lor_url().unwrap(), "https://lor.example.net");
    assert!(moved.t3_url().is_none());
}

#[test]
fn settings_survive_a_restart_and_a_broken_file_is_not_replaced_by_defaults() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("LoRA/settings.json");
    assert_eq!(Settings::read(&path).unwrap(), Settings::default());
    let chosen = Settings {
        speaker: Some("Desk speakers".into()),
        browser: true,
        ..Settings::default()
    };
    chosen.write(&path).unwrap();
    chosen.write(&path).unwrap();
    assert_eq!(Settings::read(&path).unwrap(), chosen);
    fs::write(&path, r#"{"browser":true}"#).unwrap();
    assert_eq!(Settings::read(&path).unwrap().browser_port, 9222);
    fs::write(&path, "{").unwrap();
    let error = Settings::read(&path).unwrap_err().to_string();
    assert_eq!(error, "Check settings file");
}
