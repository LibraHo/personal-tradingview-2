//! The TLS trading gateway's local operator credentials. Broker credentials are separate.
pub mod chart_proxy;
pub mod destination;
pub mod gateway;
pub mod login_input;
#[cfg(unix)]
pub mod login_socket;
pub mod market_gateway;
pub mod order;
pub mod order_types;
pub mod scopes;
pub mod session_store;
pub mod worker_protocol;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use pbkdf2::pbkdf2_hmac;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};
use subtle::ConstantTimeEq;
use tempfile::NamedTempFile;

pub struct Credentials {
    root: PathBuf,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Decision {
    Allowed,
    AlreadyInitialized,
    SetupRequired,
    WrongCode,
    InvalidLength,
    TooLong,
    WrongPassword,
}

impl Decision {
    pub fn response(self) -> (u16, &'static str) {
        match self {
            Self::Allowed => (200, ""),
            Self::AlreadyInitialized => (409, "平台已初始化，请使用平台密码登录"),
            Self::SetupRequired => (409, "请先初始化交易平台"),
            Self::WrongCode => (403, "初始化码不正确"),
            Self::InvalidLength => (400, "平台密码须为 12 至 256 个字符；请与交易密码分开设置"),
            Self::TooLong => (400, "平台密码不正确"),
            Self::WrongPassword => (403, "平台密码不正确"),
        }
    }
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut data = [0; N];
    getrandom::fill(&mut data)
        .map_err(|_| io::Error::other("operator credential entropy unavailable"))?;
    Ok(data)
}

pub fn sha256_hex(input: &[u8]) -> String {
    hex::encode(Sha256::digest(input))
}

pub fn uuid_hex() -> io::Result<String> {
    let mut id = crate::random::<16>()?;
    id[6] = (id[6] & 0x0f) | 0x40;
    id[8] = (id[8] & 0x3f) | 0x80;
    Ok(hex::encode(id))
}

fn digest(password: &str, salt: &[u8]) -> String {
    let mut derived = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, 600_000, &mut derived);
    hex::encode(derived)
}

// Persist the entire private file before its name becomes visible. Another
// process may initialize the same directory; its successful write always wins.
fn publish(root: &Path, name: &str, bytes: &[u8]) -> io::Result<bool> {
    let mut temp = NamedTempFile::new_in(root)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    match temp.persist_noclobber(root.join(name)) {
        Ok(_) => {
            File::open(root)?.sync_all()?;
            Ok(true)
        }
        Err(e) if e.error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e.error),
    }
}

// Serialize initializers sharing a volume (including independent gateway processes).
fn lock_directory(root: &Path) -> io::Result<File> {
    let directory = File::open(root)?;
    rustix::fs::flock(&directory, rustix::fs::FlockOperation::LockExclusive)?;
    Ok(directory)
}

impl Credentials {
    pub fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let _lock = lock_directory(root)?;
        let store = Self::existing(root);
        if store.setup_required()? && !root.join("setup-code.txt").try_exists()? {
            publish(
                root,
                "setup-code.txt",
                URL_SAFE_NO_PAD.encode(random::<32>()?).as_bytes(),
            )?;
        }
        Ok(store)
    }

    pub fn existing(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
        }
    }

    pub fn setup_required(&self) -> io::Result<bool> {
        Self::setup_required_at(&self.root)
    }

    pub fn setup_required_at(root: &Path) -> io::Result<bool> {
        Ok(!root.join("auth.json").try_exists()?)
    }

    pub fn setup(&self, code: &str, password: &str) -> io::Result<Decision> {
        let _lock = lock_directory(&self.root)?;
        if !self.setup_required()? {
            return Ok(Decision::AlreadyInitialized);
        }
        let path = self.root.join("setup-code.txt");
        let expected = match fs::read_to_string(&path) {
            Ok(v) => v,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Decision::WrongCode),
            Err(e) => return Err(e),
        };
        if !bool::from(expected.trim().as_bytes().ct_eq(code.as_bytes())) {
            return Ok(Decision::WrongCode);
        }
        if !(12..=256).contains(&password.chars().count()) {
            return Ok(Decision::InvalidLength);
        }
        let salt = random::<16>()?;
        let data = serde_json::json!({"salt":hex::encode(salt),"hash":digest(password,&salt)});
        if !publish(&self.root, "auth.json", data.to_string().as_bytes())? {
            return Ok(Decision::AlreadyInitialized);
        }
        fs::remove_file(path)?;
        File::open(&self.root)?.sync_all()?;
        Ok(Decision::Allowed)
    }

    pub fn verify(&self, password: &str) -> io::Result<Decision> {
        let contents = match fs::read(self.root.join("auth.json")) {
            Ok(data) => data,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Decision::SetupRequired),
            Err(e) => return Err(e),
        };
        let data: serde_json::Value = serde_json::from_slice(&contents).map_err(|_| {
            io::Error::new(ErrorKind::InvalidData, "invalid operator credential file")
        })?;
        if password.chars().count() > 256 {
            return Ok(Decision::TooLong);
        }
        let invalid =
            || io::Error::new(ErrorKind::InvalidData, "invalid operator credential record");
        let salt_text = data["salt"].as_str().ok_or_else(invalid)?;
        // V1's bytes.fromhex accepts ASCII whitespace between octets.
        let mut salt = Vec::new();
        for part in salt_text.split_ascii_whitespace() {
            salt.extend(hex::decode(part).map_err(|_| invalid())?);
        }
        let stored = data["hash"].as_str().ok_or_else(invalid)?;
        Ok(
            if bool::from(digest(password, &salt).as_bytes().ct_eq(stored.as_bytes())) {
                Decision::Allowed
            } else {
                Decision::WrongPassword
            },
        )
    }
}

mod request_id;
pub use request_id::request_id;
