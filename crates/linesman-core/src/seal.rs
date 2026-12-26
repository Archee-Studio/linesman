use std::path::Path;

use rand::RngCore;

use crate::error::{Error, Result};

const LEN: usize = 32;

#[derive(Clone)]
pub struct Seal([u8; LEN]);

impl std::fmt::Debug for Seal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Seal(..)")
    }
}

impl Seal {
    pub fn from_bytes(bytes: [u8; LEN]) -> Self {
        Self(bytes)
    }

    pub fn open(path: &Path) -> Result<Self> {
        let hex = std::fs::read_to_string(path)?;
        let hex = hex.trim();
        let mut bytes = [0u8; LEN];
        if hex.len() != 2 * LEN || !hex.is_ascii() {
            return Err(Error::InvalidGeometry("the key file does not hold 64 hexadecimal digits".into()));
        }
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
                .map_err(|_| Error::InvalidGeometry("the key file does not hold 64 hexadecimal digits".into()))?;
        }
        Ok(Self(bytes))
    }

    pub fn open_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            return Self::open(path);
        }
        let mut bytes = [0u8; LEN];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::io::Write::write_all(&mut options.open(path)?, hex.as_bytes())?;
        Ok(Self(bytes))
    }

    fn mac(&self, purpose: &str, label: &str) -> blake3::Hash {
        blake3::keyed_hash(&self.0, format!("{purpose}\0{label}").as_bytes())
    }

    pub fn seed(&self, label: &str) -> u64 {
        let mut first = [0u8; 8];
        first.copy_from_slice(&self.mac("seed", label).as_bytes()[..8]);
        u64::from_le_bytes(first)
    }

    pub fn id(&self, label: &str) -> String {
        self.mac("id", label).to_hex()[..10].to_string()
    }
}
